//! Read-only quota integration with the running Antigravity app's local language server.
// Short in-memory `server`/`TRANSCRIPT_CACHE` locks on background polling thread.
#![allow(clippy::disallowed_methods)]
//! Its CSRF token stays in this process and is never published to the UI.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use chrono::{Local, TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::Manager;

use super::{Provider, now_ms};
use crate::hub::Hub;
use crate::settings::Settings;

/// Poll interval while the quota can be read.
const CONNECTED_POLL: Duration = Duration::from_secs(30);
/// Poll interval while waiting for the app (cheap: PowerShell only runs once its server is up).
const DISCONNECTED_POLL: Duration = Duration::from_secs(15);
/// Antigravity's exe, `null` for the default install. Set from the settings window
/// (`AntigravitySettings`) through the `setExe` action.
const EXE_KEY: &str = "agents.antigravityExe";
const ENABLED_KEY: &str = "agents.antigravity.enabled";
/// Folder and executable names Antigravity has shipped under (new IDE first).
const APP_NAMES: [&str; 2] = ["Antigravity IDE", "Antigravity"];
/// Agent data folders under `~/.gemini/` (new IDE first).
const GEMINI_DATA_DIRS: [&str; 2] = ["antigravity-ide", "antigravity"];

#[derive(Clone, Deserialize)]
struct LocalServer {
    port: u16,
    csrf: String,
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let var = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(windows))]
    let var = std::env::var_os("HOME");
    var.map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

#[cfg(windows)]
fn candidate_executables() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut push = |base: PathBuf, name: &str| {
        paths.push(base.join(name).join(format!("{name}.exe")));
    };
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        for name in APP_NAMES {
            push(local.join("Programs"), name);
            push(local.join("Programs").join("Google"), name);
            push(local.clone(), name);
        }
    }
    if let Some(profile) = home_dir() {
        for name in APP_NAMES {
            push(profile.clone(), name);
        }
    }
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(env_key) {
            let base = PathBuf::from(base);
            for name in APP_NAMES {
                push(base.clone(), name);
                push(base.join("Google"), name);
            }
        }
    }
    paths
}

#[cfg(target_os = "macos")]
fn candidate_executables() -> Vec<PathBuf> {
    const MAC_EXECUTABLES: [(&str, &str); 4] = [
        ("Antigravity IDE.app", "Antigravity IDE"),
        ("Antigravity IDE.app", "Antigravity"),
        ("Antigravity.app", "Antigravity"),
        ("Antigravity.app", "Antigravity IDE"),
    ];
    let mut bases = vec![PathBuf::from("/Applications")];
    if let Some(home) = home_dir() {
        bases.push(home.join("Applications"));
    }
    let mut paths = Vec::new();
    for base in bases {
        for (app, exe) in MAC_EXECUTABLES {
            paths.push(base.join(app).join("Contents").join("MacOS").join(exe));
        }
    }
    paths
}

#[cfg(not(any(windows, target_os = "macos")))]
fn candidate_executables() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
fn registry_executable() -> Option<PathBuf> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey,
        RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    };
    use windows::core::{HSTRING, PWSTR};

    fn read_str(hkey: HKEY, name: &str) -> Option<String> {
        let name = HSTRING::from(name);
        let mut size = 0u32;
        unsafe { RegGetValueW(hkey, None, &name, RRF_RT_REG_SZ, None, None, Some(&mut size)) }
            .ok()
            .ok()?;
        if size < 2 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        unsafe {
            RegGetValueW(
                hkey,
                None,
                &name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size),
            )
        }
        .ok()
        .ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]).trim().to_string())
    }

    fn clean_icon_path(raw: &str) -> PathBuf {
        let s = raw.trim().trim_matches('"');
        let s = s.split(',').next().unwrap_or(s).trim().trim_matches('"');
        PathBuf::from(s)
    }

    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for name in APP_NAMES {
            let subkey = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}.exe");
            let mut app_key = HKEY::default();
            if unsafe { RegOpenKeyExW(root, &HSTRING::from(subkey), None, KEY_READ, &mut app_key) }
                .is_ok()
            {
                let found = read_str(app_key, "")
                    .map(PathBuf::from)
                    .filter(|p| p.is_file());
                unsafe {
                    let _ = RegCloseKey(app_key);
                }
                if found.is_some() {
                    return found;
                }
            }
        }

        let mut uninstall = HKEY::default();
        if unsafe {
            RegOpenKeyExW(
                root,
                &HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
                None,
                KEY_READ,
                &mut uninstall,
            )
        }
        .is_err()
        {
            continue;
        }
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let res = unsafe {
                RegEnumKeyExW(
                    uninstall,
                    idx,
                    Some(PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if res.is_err() {
                break;
            }
            idx += 1;
            let sub = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let mut sub_key = HKEY::default();
            if unsafe {
                RegOpenKeyExW(uninstall, &HSTRING::from(sub), None, KEY_READ, &mut sub_key)
            }
            .is_ok()
            {
                let name = read_str(sub_key, "DisplayName").unwrap_or_default();
                let found = if name.to_lowercase().contains("antigravity") {
                    read_str(sub_key, "InstallLocation")
                        .map(|d| PathBuf::from(d.trim().trim_matches('"')))
                        .and_then(|dir| {
                            APP_NAMES
                                .iter()
                                .map(|name| dir.join(format!("{name}.exe")))
                                .find(|p| p.is_file())
                        })
                        .or_else(|| {
                            read_str(sub_key, "DisplayIcon")
                                .map(|s| clean_icon_path(&s))
                                .filter(|p| p.is_file())
                        })
                } else {
                    None
                };
                unsafe {
                    let _ = RegCloseKey(sub_key);
                }
                if found.is_some() {
                    unsafe {
                        let _ = RegCloseKey(uninstall);
                    }
                    return found;
                }
            }
        }
        unsafe {
            let _ = RegCloseKey(uninstall);
        }
    }
    None
}

#[cfg(not(windows))]
fn registry_executable() -> Option<PathBuf> {
    None
}

/// Pid and executable path of running processes whose lowercase executable
/// name equals `needle` (`exact`) or contains it.
fn find_processes(needle: &str, exact: bool) -> Vec<(u32, PathBuf)> {
    #[cfg(windows)]
    {
        if exact {
            super::process::processes_named(needle)
        } else {
            super::process::processes_containing(needle)
        }
    }
    #[cfg(target_os = "macos")]
    {
        mac::processes(needle, exact)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (needle, exact);
        Vec::new()
    }
}

fn running_exe() -> Option<PathBuf> {
    ["antigravity ide", "antigravity"]
        .into_iter()
        .find_map(|stem| find_processes(stem, true).into_iter().next())
        .map(|(_, path)| path)
}

fn exe_from_language_server() -> Option<PathBuf> {
    let exe_names: &[&str] = if cfg!(windows) {
        &["Antigravity IDE.exe", "Antigravity.exe"]
    } else {
        &["Antigravity IDE", "Antigravity"]
    };
    for (_, path) in find_processes("language_server", false) {
        if !path
            .to_string_lossy()
            .to_lowercase()
            .contains("antigravity")
        {
            continue;
        }
        for dir in path.ancestors() {
            for exe in exe_names {
                let candidate = dir.join(exe);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Auto-detects Antigravity's install location (common install dirs, Registry, or running process).
fn default_executable() -> PathBuf {
    static DETECTED: OnceLock<PathBuf> = OnceLock::new();
    if let Some(p) = DETECTED.get()
        && p.is_file()
    {
        return p.clone();
    }
    let candidates = candidate_executables();
    let found = candidates
        .iter()
        .find(|p| p.is_file())
        .cloned()
        .or_else(registry_executable)
        .or_else(running_exe)
        .or_else(exe_from_language_server);
    if let Some(p) = found {
        let _ = DETECTED.set(p.clone());
        return p;
    }
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("Antigravity"))
}

/// The exe set in the settings, else the auto-detected install.
fn executable(hub: &Hub) -> PathBuf {
    hub.app()
        .state::<Settings>()
        .get(EXE_KEY)
        .and_then(|v| {
            v.as_str()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(default_executable)
}

fn enabled(hub: &Hub) -> bool {
    hub.app()
        .state::<Settings>()
        .get(ENABLED_KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

/// Language servers running from Antigravity's install folder, found by name in
/// the process list: no other process is inspected.
fn language_servers(exe: &Path) -> Vec<u32> {
    let dir = exe.parent().map(|d| d.to_string_lossy().to_lowercase());
    find_processes("language_server", false)
        .into_iter()
        .filter(|(_, path)| {
            let low = path.to_string_lossy().to_lowercase();
            dir.as_ref().is_some_and(|d| low.starts_with(d)) || low.contains("antigravity")
        })
        .map(|(pid, _)| pid)
        .take(8)
        .collect()
}

/// Ports and CSRF tokens of these language servers (read from their command lines).
#[cfg(windows)]
fn discover(pids: &[u32]) -> Vec<LocalServer> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TIMEOUT: Duration = Duration::from_secs(8);
    if pids.is_empty() {
        return vec![];
    }
    let pids = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let script = format!(
        r#"$ErrorActionPreference='Stop'; $items=@(); foreach($id in @({pids})) {{ $p=Get-CimInstance Win32_Process -Filter "ProcessId=$id"; if($p) {{ $csrf=[regex]::Match([string]$p.CommandLine,'--csrf_token[=\s]+([^\s"]+)').Groups[1].Value; if($csrf) {{ Get-NetTCPConnection -State Listen -OwningProcess $id -ErrorAction SilentlyContinue | Where-Object {{$_.LocalAddress -eq '127.0.0.1'}} | ForEach-Object {{ $items += @{{port=$_.LocalPort;csrf=$csrf}} }} }} }} }}; ConvertTo-Json -InputObject @($items) -Compress"#
    );
    let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let Ok(mut child) = Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    else {
        return vec![];
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if started.elapsed() < TIMEOUT => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Ok(Some(_)) => return vec![],
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return vec![];
            }
        }
    }
    let mut output = String::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(16 * 1024).read_to_string(&mut output);
    }
    serde_json::from_str::<Vec<LocalServer>>(output.trim_start_matches('\u{feff}').trim())
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.port > 0 && !s.csrf.is_empty())
        .take(8)
        .collect()
}

#[cfg(target_os = "macos")]
fn discover(pids: &[u32]) -> Vec<LocalServer> {
    use std::process::Command;

    if pids.is_empty() {
        return vec![];
    }
    let Ok(ps) = Command::new("ps").args(["-axo", "pid=,command="]).output() else {
        return vec![];
    };
    if !ps.status.success() {
        return vec![];
    }
    let table = String::from_utf8_lossy(&ps.stdout);
    let mut servers = Vec::new();
    for pid in pids {
        let Some(line) = table.lines().find(|line| {
            line.trim_start()
                .split_whitespace()
                .next()
                .and_then(|p| p.parse::<u32>().ok())
                == Some(*pid)
        }) else {
            continue;
        };
        let Some(csrf) = mac::flag_value(line, "--csrf_token") else {
            continue;
        };
        let Ok(lsof) = Command::new("lsof")
            .args([
                "-nP",
                "-a",
                "-p",
                &pid.to_string(),
                "-iTCP",
                "-sTCP:LISTEN",
                "-Fn",
            ])
            .output()
        else {
            continue;
        };
        if !lsof.status.success() {
            continue;
        }
        for entry in String::from_utf8_lossy(&lsof.stdout).lines() {
            let Some(addr) = entry.strip_prefix('n') else {
                continue;
            };
            let Some((host, port)) = addr.rsplit_once(':') else {
                continue;
            };
            if host != "127.0.0.1" {
                continue;
            }
            let Ok(port) = port.parse::<u16>() else {
                continue;
            };
            servers.push(LocalServer {
                port,
                csrf: csrf.to_string(),
            });
        }
    }
    servers
        .into_iter()
        .filter(|s| s.port > 0 && !s.csrf.is_empty())
        .take(8)
        .collect()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn discover(_pids: &[u32]) -> Vec<LocalServer> {
    vec![]
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::PathBuf;
    use std::process::Command;

    /// Running processes whose lowercase executable name equals `needle`
    /// (`exact`) or contains it, from `ps -axo pid=,comm=`.
    pub fn processes(needle: &str, exact: bool) -> Vec<(u32, PathBuf)> {
        let Ok(output) = Command::new("ps").args(["-axo", "pid=,comm="]).output() else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let line = line.trim();
            let Some(split) = line.find(char::is_whitespace) else {
                continue;
            };
            let (pid, path) = line.split_at(split);
            let Ok(pid) = pid.parse::<u32>() else {
                continue;
            };
            let path = PathBuf::from(path.trim());
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let matched = if exact {
                stem == needle
            } else {
                stem.contains(needle)
            };
            if matched {
                found.push((pid, path));
            }
        }
        found
    }

    /// Value following `flag` (`--flag=value` or `--flag value`) on a command line.
    pub fn flag_value<'a>(cmdline: &'a str, flag: &str) -> Option<&'a str> {
        for (idx, _) in cmdline.match_indices(flag) {
            let after = &cmdline[idx + flag.len()..];
            let Some(rest) = after
                .strip_prefix('=')
                .or_else(|| after.strip_prefix(' '))
                .or_else(|| after.strip_prefix('\t'))
            else {
                continue;
            };
            let rest = rest.trim_start_matches(['=', ' ', '\t', '"']);
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '"')
                .unwrap_or(rest.len());
            if end > 0 {
                return Some(&rest[..end]);
            }
        }
        None
    }
}

fn parse_limits(payload: &Value) -> Vec<Value> {
    let Some(groups) = payload
        .pointer("/response/groups")
        .and_then(Value::as_array)
    else {
        return vec![];
    };
    let mut limits = vec![];
    for (i, group) in groups.iter().take(8).enumerate() {
        let label = group["displayName"].as_str().unwrap_or("Antigravity");
        let Some(buckets) = group["buckets"].as_array() else {
            continue;
        };
        for bucket in buckets.iter().take(8) {
            let Some(remaining) = bucket["remainingFraction"]
                .as_f64()
                .filter(|r| (0.0..=1.0).contains(r))
            else {
                continue;
            };
            let window = bucket["window"].as_str().unwrap_or("quota");
            let resets_at = bucket["resetTime"]
                .as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp_millis());
            limits.push(json!({
                "id": format!("antigravity-{i}-{window}"),
                "label": label,
                "window": window,
                "usedPct": (1.0 - remaining) * 100.0,
                "resetsAt": resets_at,
            }));
        }
    }
    limits
}

/// The server's quota limits; `None` when it can't be read or has none.
fn quota(server: &LocalServer) -> Option<Vec<Value>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(3)))
        .build()
        .into();
    let url = format!(
        "http://127.0.0.1:{}/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary",
        server.port
    );
    let mut response = agent
        .post(&url)
        .header("x-codeium-csrf-token", &server.csrf)
        .header("Connect-Protocol-Version", "1")
        .header("Content-Type", "application/json")
        .send(b"{}")
        .ok()?;
    let body = response
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_string()
        .ok()?;
    let limits = parse_limits(&serde_json::from_str(&body).ok()?);
    (!limits.is_empty()).then_some(limits)
}

#[derive(Default)]
pub struct AntigravityProvider {
    hub: OnceLock<Arc<Hub>>,
    /// The last server that answered, tried before discovering again.
    server: Mutex<Option<LocalServer>>,
}

#[cfg(windows)]
fn app_data_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(name))
}

#[cfg(target_os = "macos")]
fn app_data_dir(name: &str) -> Option<PathBuf> {
    home_dir().map(|h| h.join("Library").join("Application Support").join(name))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn app_data_dir(name: &str) -> Option<PathBuf> {
    home_dir().map(|h| h.join(".config").join(name))
}

/// Existing `<user data>/User` folders (Antigravity IDE first, legacy Antigravity second).
fn user_data_dirs() -> Vec<PathBuf> {
    APP_NAMES
        .iter()
        .filter_map(|name| app_data_dir(name))
        .map(|dir| dir.join("User"))
        .filter(|dir| dir.is_dir())
        .collect()
}

fn recent_workspace() -> Option<(String, String)> {
    let mut best: Option<(u64, String, String)> = None;
    for user_dir in user_data_dirs() {
        let ws_root = user_dir.join("workspaceStorage");
        let Ok(dirs) = std::fs::read_dir(ws_root) else {
            continue;
        };
        for entry in dirs.flatten() {
            let dir = entry.path();
            let ws_file = dir.join("workspace.json");
            let mtime = ["state.vscdb-wal", "state.vscdb", "workspace.json"]
                .iter()
                .filter_map(|f| std::fs::metadata(dir.join(f)).ok())
                .filter_map(|m| m.modified().ok())
                .filter_map(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .max()
                .unwrap_or(0);
            if mtime == 0 {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&ws_file) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(uri) = val.get("folder").and_then(Value::as_str) else {
                continue;
            };
            let Ok(parsed) = url::Url::parse(uri) else {
                continue;
            };
            if parsed.scheme() == "file"
                && let Ok(path) = parsed.to_file_path()
                && path.is_dir()
            {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| path.to_string_lossy().to_string());
                let cwd = path.to_string_lossy().to_string();
                if best.as_ref().is_none_or(|(t, _, _)| mtime > *t) {
                    best = Some((mtime, name, cwd));
                }
            }
        }
    }
    best.map(|(_, name, cwd)| (name, cwd))
}

fn workspace_map() -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for user_dir in user_data_dirs() {
        let ws_root = user_dir.join("workspaceStorage");
        let Ok(dirs) = std::fs::read_dir(ws_root) else {
            continue;
        };
        for entry in dirs.flatten() {
            let ws_file = entry.path().join("workspace.json");
            let Ok(text) = std::fs::read_to_string(&ws_file) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(uri) = val.get("folder").and_then(Value::as_str) else {
                continue;
            };
            let Ok(parsed) = url::Url::parse(uri) else {
                continue;
            };
            if parsed.scheme() == "file"
                && let Ok(path) = parsed.to_file_path()
                && path.is_dir()
                && let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string())
            {
                map.entry(name.to_lowercase())
                    .or_insert_with(|| path.to_string_lossy().to_string());
            }
        }
    }
    map
}

fn push_uri(uris: &mut Vec<String>, v: Option<&Value>) {
    let Some(v) = v else { return };
    if let Some(s) = v.as_str() {
        if !uris.iter().any(|u| u == s) {
            uris.push(s.to_string());
        }
    } else if let Some(fs_path) = v.get("fsPath").or_else(|| v.get("path")).and_then(Value::as_str) {
        let trimmed = fs_path.trim();
        if !trimmed.is_empty() && !uris.iter().any(|u| u == trimmed) {
            uris.push(trimmed.to_string());
        }
    }
}

fn folders_from_storage(storage: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(storage) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let mut uris: Vec<String> = Vec::new();
    push_uri(&mut uris, val.pointer("/windowsState/lastActiveWindow/folder"));
    push_uri(&mut uris, val.pointer("/windowsState/lastActiveWindow/folderUri"));
    if let Some(arr) = val
        .pointer("/windowsState/openedWindows")
        .and_then(Value::as_array)
    {
        for item in arr {
            push_uri(&mut uris, item.get("folder"));
            push_uri(&mut uris, item.get("folderUri"));
        }
    }
    let mut out = Vec::new();
    for raw in uris {
        let path = if raw.starts_with("file://") {
            url::Url::parse(&raw)
                .ok()
                .and_then(|u| u.to_file_path().ok())
        } else {
            Some(PathBuf::from(raw.trim_start_matches('/')))
        };
        if let Some(path) = path
            && path.is_dir()
        {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| path.to_string_lossy().to_string());
            let cwd = path.to_string_lossy().to_string();
            if !out.iter().any(|(_, existing)| existing == &cwd) {
                out.push((name, cwd));
            }
        }
    }
    out
}

/// Folders from the most recently updated `storage.json` of either app variant.
fn opened_antigravity_folders() -> Vec<(String, String)> {
    let mut storages: Vec<(u64, PathBuf)> = user_data_dirs()
        .into_iter()
        .map(|dir| dir.join("globalStorage").join("storage.json"))
        .filter_map(|path| {
            let mtime = std::fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)?;
            Some((mtime, path))
        })
        .collect();
    storages.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, storage) in storages {
        let folders = folders_from_storage(&storage);
        if !folders.is_empty() {
            return folders;
        }
    }
    Vec::new()
}

fn task_title_from_brain(brain_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(brain_dir.join("task.md")).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(in_prog) = trimmed.strip_prefix("- [/]") {
            let s = in_prog.trim();
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(heading) = trimmed.strip_prefix("# ") {
            let s = heading.trim();
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn parse_rfc3339_ms(raw: &str) -> Option<u64> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.timestamp_millis().max(0) as u64)
}

/// Timestamps (Unix ms) of finished replies in an Antigravity transcript.
/// A finished reply is a completed `PLANNER_RESPONSE` with text and no tool calls;
/// tool-calling steps, canceled entries and empty outputs are not replies.
fn finished_reply_times(text: &str) -> Vec<u64> {
    let mut out = Vec::new();
    for line in text.lines() {
        if !line.contains("PLANNER_RESPONSE") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v.get("type").and_then(Value::as_str) != Some("PLANNER_RESPONSE")
            || v.get("status").and_then(Value::as_str) != Some("DONE")
        {
            continue;
        }
        if v.get("tool_calls")
            .and_then(Value::as_array)
            .is_some_and(|calls| !calls.is_empty())
        {
            continue;
        }
        if !v
            .get("content")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
        {
            continue;
        }
        if let Some(ts) = v
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339_ms)
        {
            out.push(ts);
        }
    }
    out
}

type TranscriptCache = HashMap<PathBuf, (u64, u64, Vec<u64>)>;

static TRANSCRIPT_CACHE: LazyLock<Mutex<TranscriptCache>> = LazyLock::new(Mutex::default);

fn cached_transcript_replies(path: &Path, mtime_ms: u64, len: u64) -> Vec<u64> {
    if let Some((m, l, times)) = TRANSCRIPT_CACHE.lock().unwrap().get(path)
        && *m == mtime_ms
        && *l == len
    {
        return times.clone();
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let times = finished_reply_times(&text);
    TRANSCRIPT_CACHE
        .lock()
        .unwrap()
        .insert(path.to_path_buf(), (mtime_ms, len, times.clone()));
    times
}

struct OpenWindow {
    hwnd: isize,
    project: String,
    title: String,
}

fn open_antigravity_windows() -> Vec<OpenWindow> {
    #[cfg(windows)]
    {
        super::process::open_ide_windows("antigravity")
            .into_iter()
            .map(|w| OpenWindow {
                hwnd: w.hwnd,
                project: w.project,
                title: w.title,
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn collect_activity(app: &tauri::AppHandle, running: bool) -> (Vec<Value>, Value, usize) {
    let now = now_ms();
    let cutoff = now.saturating_sub(7 * 24 * 60 * 60 * 1000);
    let five_h_cutoff = now.saturating_sub(5 * 60 * 60 * 1000);
    let today = Local::now().date_naive();
    let mut daily_counts = [0usize; 7];
    let mut last5h = 0usize;
    let mut brain_sessions: Vec<(u64, String, Option<String>)> = Vec::new();

    if let Some(home) = home_dir() {
        let gemini = home.join(".gemini");
        let mut seen_ids: std::collections::HashMap<String, (u64, Vec<u64>, Option<String>)> =
            std::collections::HashMap::new();

        for dir_name in GEMINI_DATA_DIRS {
            let base = gemini.join(dir_name);

            let conv_dir = base.join("conversations");
            if let Ok(files) = std::fs::read_dir(conv_dir) {
                for f in files.flatten() {
                    let p = f.path();
                    if p.extension().is_some_and(|e| e == "pb")
                        && let Ok(meta) = f.metadata()
                        && let Some(id) = p.file_stem().map(|s| s.to_string_lossy().to_string())
                    {
                        let mtime = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        seen_ids
                            .entry(id)
                            .and_modify(|(t, _, _)| *t = (*t).max(mtime))
                            .or_insert((mtime, Vec::new(), None));
                    }
                }
            }

            let brain_dir = base.join("brain");
            if let Ok(dirs) = std::fs::read_dir(brain_dir) {
                for d in dirs.flatten() {
                    let p = d.path();
                    if !p.is_dir() {
                        continue;
                    }
                    let id = d.file_name().to_string_lossy().to_string();
                    if id.eq_ignore_ascii_case("tempmediaStorage") || id.starts_with('.') {
                        continue;
                    }
                    let mut mtime = d
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|dur| dur.as_millis() as u64)
                        .unwrap_or(0);
                    let mut replies = Vec::new();
                    let transcript = p
                        .join(".system_generated")
                        .join("logs")
                        .join("transcript.jsonl");
                    if let Ok(meta) = std::fs::metadata(&transcript)
                        && let Ok(tm) = meta.modified()
                        && let Ok(dur) = tm.duration_since(UNIX_EPOCH)
                    {
                        let tm_ms = dur.as_millis() as u64;
                        mtime = mtime.max(tm_ms);
                        replies = cached_transcript_replies(&transcript, tm_ms, meta.len());
                    }
                    let task_title = task_title_from_brain(&p);
                    seen_ids
                        .entry(id)
                        .and_modify(|(t, times, title)| {
                            *t = (*t).max(mtime);
                            let newest = |rs: &[u64]| rs.iter().copied().max().unwrap_or(0);
                            if newest(&replies) > newest(times) {
                                *times = replies.clone();
                            }
                            if title.is_none() {
                                *title = task_title.clone();
                            }
                        })
                        .or_insert((mtime, replies, task_title));
                }
            }
        }

        for (id, (mtime, times, task_title)) in seen_ids {
            if mtime < cutoff {
                continue;
            }
            for ts in &times {
                if *ts >= five_h_cutoff {
                    last5h += 1;
                }
                if let Some(dt) = Local.timestamp_millis_opt(*ts as i64).single() {
                    let days_ago = today.signed_duration_since(dt.date_naive()).num_days();
                    if (0..7).contains(&days_ago) {
                        daily_counts[6 - days_ago as usize] += 1;
                    }
                }
            }
            brain_sessions.push((mtime, id, task_title));
        }
    }

    brain_sessions.sort_by_key(|a| std::cmp::Reverse(a.0));
    let latest_ts = brain_sessions.first().map(|(t, _, _)| *t).unwrap_or(now);
    let latest_task = brain_sessions.first().and_then(|(_, _, t)| t.clone());

    let open_windows = open_antigravity_windows();
    let ws_paths = workspace_map();

    let sessions: Vec<Value> = if !open_windows.is_empty() {
        open_windows
            .into_iter()
            .enumerate()
            .map(|(i, w)| {
                let cwd = ws_paths.get(&w.project.to_lowercase()).cloned();
                let status = if i == 0 && now.saturating_sub(latest_ts) < 90_000 {
                    "working"
                } else {
                    "done"
                };
                json!({
                    "id": format!("win-{}", w.hwnd),
                    "project": w.project,
                    "cwd": cwd,
                    "hwnd": w.hwnd,
                    "status": status,
                    "turnStartedAt": (status == "working").then_some(latest_ts),
                    "finishedAt": Value::Null,
                    "lastEventAt": latest_ts,
                    "summary": (i == 0).then(|| latest_task.clone()).flatten().or(Some(w.title)),
                })
            })
            .collect()
    } else {
        let storage_folders = opened_antigravity_folders();
        if !storage_folders.is_empty() {
            storage_folders
                .into_iter()
                .enumerate()
                .map(|(i, (name, cwd))| {
                    let status = if i == 0 && now.saturating_sub(latest_ts) < 90_000 {
                        "working"
                    } else {
                        "done"
                    };
                    json!({
                        "id": format!("ws-{name}"),
                        "project": name,
                        "cwd": cwd,
                        "hwnd": Value::Null,
                        "status": status,
                        "turnStartedAt": (status == "working").then_some(latest_ts),
                        "finishedAt": Value::Null,
                        "lastEventAt": latest_ts,
                        "summary": (i == 0).then(|| latest_task.clone()).flatten(),
                    })
                })
                .collect()
        } else {
            let (ws_name, ws_cwd) = recent_workspace()
                .map(|(n, c)| (n, Some(c)))
                .unwrap_or_else(|| ("Antigravity".to_string(), None));
            brain_sessions
                .into_iter()
                .take(6)
                .map(|(ts, id, task_title)| {
                    let status = if running && now.saturating_sub(ts) < 90_000 {
                        "working"
                    } else if now.saturating_sub(ts) < 30 * 60_000 {
                        "done"
                    } else {
                        "idle"
                    };
                    json!({
                        "id": id,
                        "project": ws_name,
                        "cwd": ws_cwd,
                        "status": status,
                        "turnStartedAt": (status == "working").then_some(ts),
                        "finishedAt": Value::Null,
                        "lastEventAt": ts,
                        "summary": task_title,
                    })
                })
                .collect()
        }
    };

    let scanned: Vec<(String, super::agent_history::DailyCount)> = (0..7)
        .map(|i| {
            let date = (today - chrono::Duration::days(6 - i as i64))
                .format("%Y-%m-%d")
                .to_string();
            (
                date,
                super::agent_history::DailyCount {
                    tokens: 0,
                    responses: daily_counts[i],
                },
            )
        })
        .collect();
    let daily = super::agent_history::merge_daily(app, "antigravity", &scanned);

    (
        sessions,
        json!({ "daily": daily, "last5hTokens": last5h }),
        daily_counts[6],
    )
}

impl AntigravityProvider {
    /// Publishes the current state; `true` when the quota could be read.
    fn refresh(&self, hub: &Hub) -> bool {
        let exe = executable(hub);
        if !enabled(hub) {
            *self.server.lock().unwrap() = None;
            hub.publish(
                self.id(),
                json!({
                    "available": false,
                    "exe": exe,
                    "defaultExe": default_executable(),
                    "connected": false,
                    "limits": [],
                    "sessions": [],
                    "usage": { "daily": [], "last5hTokens": 0 },
                    "sessionsToday": 0,
                    "error": Value::Null,
                }),
            );
            return false;
        }
        let cached = self.server.lock().unwrap().clone();
        let mut pids = None;
        let found = cached
            .and_then(|s| quota(&s).map(|limits| (s, limits)))
            .or_else(|| {
                discover(pids.insert(language_servers(&exe)))
                    .into_iter()
                    .find_map(|s| quota(&s).map(|limits| (s, limits)))
            });
        let connected = found.is_some();
        let running = connected || pids.is_some_and(|p| !p.is_empty()) || running_exe().is_some();
        let (server, limits) = found.unzip();
        *self.server.lock().unwrap() = server;
        let cached_limits =
            super::agent_history::sync_quota(hub.app(), "antigravity", limits.unwrap_or_default());
        let (sessions, usage, sessions_today) = collect_activity(hub.app(), running);
        hub.publish(
            self.id(),
            json!({
                "available": running || exe.is_file(),
                "exe": exe,
                "defaultExe": default_executable(),
                "connected": connected,
                "limits": cached_limits,
                "sessions": sessions,
                "usage": usage,
                "sessionsToday": sessions_today,
                "error": (!connected).then_some(if running { "service-unavailable" } else { "not-running" }),
            }),
        );
        connected
    }
}

impl Provider for AntigravityProvider {
    fn id(&self) -> &'static str {
        "antigravity"
    }

    fn start(self: Arc<Self>, hub: Arc<Hub>) {
        let _ = self.hub.set(hub.clone());
        std::thread::spawn(move || {
            loop {
                let connected = if crate::window::is_paused(hub.app()) {
                    false
                } else {
                    self.refresh(&hub)
                };
                std::thread::sleep(if connected {
                    CONNECTED_POLL
                } else {
                    DISCONNECTED_POLL
                });
            }
        });
    }

    fn action(&self, action: &str, payload: Value) -> Result<Value, String> {
        let hub = self.hub.get().ok_or("antigravity: not started")?;
        match action {
            "pickExe" => {
                Ok(crate::dialog::pick_file("Antigravity", "*.exe")
                    .map_or(Value::Null, Value::String))
            }
            // A new exe path (`null` or empty: the default install).
            "setExe" => {
                let exe = payload.as_str().map(str::trim).filter(|s| !s.is_empty());
                crate::settings::set(
                    hub.app(),
                    EXE_KEY,
                    exe.map_or(Value::Null, |s| Value::String(s.into())),
                );
                *self.server.lock().unwrap() = None;
                self.refresh(hub);
                Ok(Value::Null)
            }
            "focusWindow" => {
                #[cfg(windows)]
                if let Some(hwnd) = payload.as_i64() {
                    super::process::focus_window(hwnd as isize);
                }
                #[cfg(not(windows))]
                let _ = payload;
                Ok(Value::Null)
            }
            "launch" => {
                let exe = executable(hub);
                if !exe.is_file() {
                    return Err(format!("Antigravity not found at {}", exe.display()));
                }
                let mut cmd = std::process::Command::new(exe);
                if let Some(cwd) = payload.as_str().filter(|s| !s.trim().is_empty()) {
                    cmd.arg(cwd);
                } else if let Some((_, cwd)) = recent_workspace() {
                    cmd.arg(cwd);
                }
                cmd.spawn()
                    .map_err(|e| format!("couldn't start Antigravity: {e}"))?;
                Ok(Value::Null)
            }
            _ => Err(format!("antigravity: unsupported action '{action}'")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_remaining_fractions_and_reset_dates() {
        let data = json!({"response":{"groups":[{"displayName":"Gemini Models","buckets":[{"window":"5h","remainingFraction":0.75,"resetTime":"2026-11-03T08:22:05Z"},{"window":"weekly","remainingFraction":0.4}]}]}});
        let limits = parse_limits(&data);
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0]["usedPct"], 25.0);
        assert_eq!(limits[0]["label"], "Gemini Models");
        assert!(limits[0]["resetsAt"].as_i64().unwrap() > 0);
        assert_eq!(limits[1]["resetsAt"], Value::Null);
    }

    #[test]
    fn skips_out_of_range_and_missing_fractions() {
        let data = json!({"response":{"groups":[{"buckets":[{"remainingFraction":2.0},{"window":"5h"}]}]}});
        assert!(parse_limits(&data).is_empty());
        assert!(parse_limits(&json!({})).is_empty());
    }

    #[test]
    fn counts_only_finished_replies() {
        let transcript = [
            r#"{"type":"USER_INPUT","status":"DONE","created_at":"2026-12-14T10:00:00Z","content":"hi"}"#,
            r#"{"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-14T10:00:01Z","content":"Let me check.","tool_calls":[{"name":"read_file"}]}"#,
            r#"{"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-14T10:00:05Z","content":"Done."}"#,
            r#"{"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-14T10:00:06Z","content":"   "}"#,
            r#"{"type":"PLANNER_RESPONSE","status":"CANCELED","created_at":"2026-12-14T10:00:07Z","content":"Stopped."}"#,
            r#"{"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-14T10:01:00Z","tool_calls":[],"content":"Second answer."}"#,
            r#"{"type":"GENERIC","created_at":"2026-12-14T10:01:01Z","content":"ignored"}"#,
        ]
        .join("\n");
        let times = finished_reply_times(&transcript);
        let expected: Vec<u64> = [
            "2026-12-14T10:00:05Z",
            "2026-12-14T10:01:00Z",
        ]
        .iter()
        .map(|s| parse_rfc3339_ms(s).unwrap())
        .collect();
        assert_eq!(times, expected);
    }
}
