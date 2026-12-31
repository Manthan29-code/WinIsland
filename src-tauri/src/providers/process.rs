//! Which app is behind a window or a process id, by the name people know it
// Short in-memory `NAMES`/`ICONS` cache locks on background provider threads.
#![allow(clippy::disallowed_methods)]
//! by: the exe's "File description" (`Google Chrome`, `Visual Studio Code`),
//! or its file name when it has none. Also its icon.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use base64::Engine;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, MAX_PATH};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::SHDefExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumWindows, GetIconInfo, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, HICON, ICONINFO, IsIconic, IsWindowVisible, SW_RESTORE,
    SetForegroundWindow, ShowWindow,
};
use windows::core::{BOOL, HSTRING, PWSTR};

use super::clipboard::image::{Picture, encode_png};

static NAMES: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Mutex::default);
static ICONS: LazyLock<Mutex<HashMap<PathBuf, Option<String>>>> = LazyLock::new(Mutex::default);
/// Side of the icons handed to the UI: sharp in a 46 px badge at 200 %.
const ICON_SIZE: u32 = 96;

pub fn window_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

pub fn exe_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; MAX_PATH as usize * 2];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        ok.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(
            &buf[..len as usize],
        )))
    }
}

/// Lowercase file name without `.exe` (`snippingtool`).
pub fn exe_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Display name of an exe (cached: it never changes for a given file).
pub fn app_name(path: &Path) -> String {
    if let Some(name) = NAMES.lock().unwrap().get(path) {
        return name.clone();
    }
    let name = file_description(path)
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        });
    NAMES
        .lock()
        .unwrap()
        .insert(path.to_path_buf(), name.clone());
    name
}

fn file_description(path: &Path) -> Option<String> {
    unsafe {
        let file = HSTRING::from(path.as_os_str());
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr() as *mut _).ok()?;

        // First language/codepage pair, falling back to US English / Unicode.
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        let lang = if VerQueryValueW(
            data.as_ptr() as *const _,
            &HSTRING::from("\\VarFileInfo\\Translation"),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            && len >= 4
        {
            let pair = std::slice::from_raw_parts(ptr as *const u16, 2);
            format!("{:04x}{:04x}", pair[0], pair[1])
        } else {
            "040904b0".to_string()
        };

        let key = HSTRING::from(format!("\\StringFileInfo\\{lang}\\FileDescription"));
        if !VerQueryValueW(data.as_ptr() as *const _, &key, &mut ptr, &mut len).as_bool()
            || len == 0
        {
            return None;
        }
        let chars = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
        Some(String::from_utf16_lossy(&chars[..end]).trim().to_string())
    }
}

/// The exe of a running process by its lowercase stem (`spotify`), if any.
pub fn find_exe(stem: &str) -> Option<PathBuf> {
    find_processes(stem, true, false)
        .into_iter()
        .next()
        .map(|(_, path)| path)
}

/// An open IDE window's project folder name and raw HWND.
#[derive(Clone, Debug)]
pub struct IdeWindow {
    pub hwnd: isize,
    pub project: String,
    pub title: String,
}

fn is_ignored_title_part(s: &str) -> bool {
    let low = s.trim().to_lowercase();
    low.is_empty()
        || low == "welcome"
        || low == "get started"
        || low == "antigravity"
        || low == "antigravity ide"
        || low == "visual studio code"
        || low == "vscode"
        || low.starts_with("visual studio code ")
        || low.starts_with("antigravity ")
}

fn extract_ide_project(title: &str, kind: &str, matched_exe: bool) -> Option<String> {
    let normalized = title.replace(" — ", " - ").replace(" – ", " - ");
    let parts: Vec<&str> = normalized.split(" - ").map(str::trim).collect();
    if parts.len() >= 2 {
        let last = parts.last()?.to_lowercase();
        let has_ide_suffix = match kind {
            "antigravity" => last.contains("antigravity"),
            "code" => last.contains("visual studio code"),
            _ => false,
        };
        if has_ide_suffix {
            let candidate = parts[parts.len() - 2]
                .trim_start_matches("● ")
                .trim_end_matches(" (Workspace)")
                .trim();
            if !is_ignored_title_part(candidate) {
                return Some(candidate.to_string());
            }
        }
        if matched_exe {
            // Handle `<IDE> - <project>` or `<file> - <project>` without suffix.
            for part in parts.iter().rev() {
                let candidate = part
                    .trim_start_matches("● ")
                    .trim_end_matches(" (Workspace)")
                    .trim();
                if !is_ignored_title_part(candidate) {
                    return Some(candidate.to_string());
                }
            }
        }
        return None;
    }

    if matched_exe {
        let candidate = title
            .trim_start_matches("● ")
            .trim_end_matches(" (Workspace)")
            .trim();
        if !is_ignored_title_part(candidate) {
            return Some(candidate.to_string());
        }
    }
    None
}

/// Lists visible IDE windows matching `kind` (`"antigravity"` or `"code"`).
pub fn open_ide_windows(kind: &str) -> Vec<IdeWindow> {
    struct Ctx<'a> {
        kind: &'a str,
        out: Vec<IdeWindow>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut Ctx<'_>) };
        if unsafe { !IsWindowVisible(hwnd).as_bool() } {
            return BOOL(1);
        }
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len > 0 {
            let mut buf = vec![0u16; (len + 1) as usize];
            let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
            if n > 0 {
                let title = String::from_utf16_lossy(&buf[..n as usize]);
                let stem = window_pid(hwnd).and_then(exe_path).map(|p| exe_stem(&p));
                let is_browser = stem.as_deref().is_some_and(|s| {
                    matches!(s, "chrome" | "msedge" | "brave" | "firefox" | "opera")
                });
                if is_browser {
                    return BOOL(1);
                }
                let matched_exe = match stem.as_deref() {
                    Some(s) if ctx.kind == "antigravity" => {
                        matches!(s, "antigravity" | "antigravity ide")
                    }
                    Some(s) => s == ctx.kind,
                    None => false,
                };
                if let Some(project) = extract_ide_project(&title, ctx.kind, matched_exe) {
                    ctx.out.push(IdeWindow {
                        hwnd: hwnd.0 as isize,
                        project,
                        title,
                    });
                }
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        kind,
        out: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&raw mut ctx as isize));
    }
    ctx.out
}

/// Brings an open IDE window to the foreground.
pub fn focus_window(hwnd_raw: isize) -> bool {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd).as_bool()
    }
}

/// Pid and exe of every running process whose lowercase stem equals `stem`.
pub fn processes_named(stem: &str) -> Vec<(u32, PathBuf)> {
    find_processes(stem, false, false)
}

/// Pid and exe of every running process whose lowercase stem contains `needle`.
pub fn processes_containing(needle: &str) -> Vec<(u32, PathBuf)> {
    find_processes(needle, false, true)
}

/// Matches by name in the process snapshot, only opening the matching ones.
fn find_processes(stem: &str, first_only: bool, substring: bool) -> Vec<(u32, PathBuf)> {
    let mut found = vec![];
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more && !(first_only && !found.is_empty()) {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let entry_stem = exe_stem(Path::new(&name));
            let matched = if substring {
                entry_stem.contains(stem)
            } else {
                entry_stem == stem
            };
            if matched && let Some(path) = exe_path(entry.th32ProcessID) {
                found.push((entry.th32ProcessID, path));
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    found
}

/// An exe's icon as a PNG data URL (cached: it never changes for a given file).
pub fn app_icon(path: &Path) -> Option<String> {
    if let Some(icon) = ICONS.lock().unwrap().get(path) {
        return icon.clone();
    }
    let icon = extract_icon(path)
        .and_then(|picture| encode_png(&picture).ok())
        .map(|png| {
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            )
        });
    ICONS
        .lock()
        .unwrap()
        .insert(path.to_path_buf(), icon.clone());
    icon
}

fn extract_icon(path: &Path) -> Option<Picture> {
    unsafe {
        let mut icon = HICON::default();
        SHDefExtractIconW(
            &HSTRING::from(path.as_os_str()),
            0,
            0,
            Some(&mut icon),
            None,
            ICON_SIZE,
        )
        .ok()
        .ok()?;
        if icon.is_invalid() {
            return None;
        }
        let picture = icon_picture(icon);
        let _ = DestroyIcon(icon);
        picture
    }
}

/// The icon's colors as RGBA. Icons from before alpha channels take their
/// transparency from the mask.
unsafe fn icon_picture(icon: HICON) -> Option<Picture> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let color = unsafe { bitmap_bgra(info.hbmColor) };
    let mask = unsafe { bitmap_bgra(info.hbmMask) };
    unsafe {
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
    }
    let (width, height, mut pixels) = color?;
    if pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
        let mask = mask.filter(|(w, h, _)| *w == width && *h >= height);
        for (i, px) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            // A set mask bit is a transparent pixel.
            let transparent = mask.as_ref().is_some_and(|(_, _, m)| m[i * 4] != 0);
            px[3] = if transparent { 0 } else { 255 };
        }
    }
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Some(Picture {
        width,
        height,
        rgba: pixels,
    })
}

/// A bitmap's pixels as top-down 32-bit BGRA rows.
unsafe fn bitmap_bgra(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if bitmap.is_invalid() {
        return None;
    }
    let mut bm = BITMAP::default();
    if unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some(&raw mut bm as *mut c_void),
        )
    } == 0
    {
        return None;
    }
    let (width, height) = (bm.bmWidth.unsigned_abs(), bm.bmHeight.unsigned_abs());
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        (lines == height as i32).then_some((width, height, pixels))
    }
}
