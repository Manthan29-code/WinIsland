//! Browser downloads watcher (Chrome, Edge, Brave) with local history persistence
// Short in-memory `items`/`browser_logos` locks on background downloads watcher thread.
#![allow(clippy::disallowed_methods)]
//! in `%APPDATA%/.../downloads/history.json`, auto-delete retention (1d / 2d / 4d / 30d),
//! and reveal-in-Explorer support.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::Manager;

use super::{Provider, now_ms, process};
use crate::hub::Hub;
use crate::settings::Settings;

mod browser;

pub const ID: &str = "downloads";
const ENABLED_KEY: &str = "module.downloads.enabled";
const RETENTION_KEY: &str = "downloads.retention";
const HISTORY_FILE: &str = "history.json";
const MAX_ITEMS: usize = 40;
const POLL: Duration = Duration::from_millis(1500);
const PRUNE_TICKS: u32 = 4;
const BROWSER_POLL_TICKS: u32 = 4;

fn retention_ms(code: Option<&str>) -> u64 {
    const DAY_MS: u64 = 24 * 60 * 60 * 1000;
    match code {
        Some("2d") => 2 * DAY_MS,
        Some("4d") => 4 * DAY_MS,
        Some("30d") => 30 * DAY_MS,
        _ => DAY_MS,
    }
}

fn is_expired(downloaded_at: u64, now: u64, max_age_ms: u64) -> bool {
    now.saturating_sub(downloaded_at) >= max_age_ms
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Category {
    Exe,
    Docs,
    Media,
    Other,
}

fn classify(path: &Path) -> Category {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "exe" | "msi" | "msix" | "msixbundle" | "appx" | "bat" | "cmd" => Category::Exe,
        "pdf" | "doc" | "docx" | "ppt" | "pptx" | "xls" | "xlsx" | "csv" | "txt" | "rtf"
        | "odt" | "ods" | "odp" => Category::Docs,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "ico" | "mp4" | "mkv"
        | "mov" | "avi" | "webm" | "mp3" | "wav" | "flac" | "m4a" => Category::Media,
        _ => Category::Other,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadItem {
    id: u64,
    name: String,
    path: String,
    size: u64,
    category: Category,
    browser: Option<String>,
    browser_logo: Option<String>,
    downloaded_at: u64,
    #[serde(default)]
    pinned: bool,
    quiet: bool,
}

fn path_key(path: &str) -> String {
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpsertOutcome {
    Added,
    Updated,
    Unchanged,
}

fn truncate_items(items: &mut Vec<DownloadItem>) {
    while items.len() > MAX_ITEMS {
        let Some(index) = items.iter().rposition(|i| !i.pinned) else {
            break;
        };
        items.remove(index);
    }
}

fn merge_item(
    items: &mut Vec<DownloadItem>,
    next_id: &AtomicU64,
    item: DownloadItem,
    flash: bool,
) -> UpsertOutcome {
    let key = path_key(&item.path);
    if let Some(index) = items.iter().position(|i| path_key(&i.path) == key) {
        if item.downloaded_at <= items[index].downloaded_at {
            return UpsertOutcome::Unchanged;
        }
        let existing = items.remove(index);
        items.insert(
            0,
            DownloadItem {
                id: existing.id,
                pinned: existing.pinned,
                quiet: !flash,
                ..item
            },
        );
        truncate_items(items);
        UpsertOutcome::Updated
    } else {
        let id = next_id.fetch_add(1, Ordering::Relaxed);
        items.insert(
            0,
            DownloadItem {
                id,
                quiet: !flash,
                ..item
            },
        );
        truncate_items(items);
        UpsertOutcome::Added
    }
}

#[derive(Deserialize)]
struct SavedHistory {
    next_id: u64,
    items: Vec<DownloadItem>,
}

#[derive(Serialize)]
struct SavedHistoryRef<'a> {
    next_id: u64,
    items: Vec<&'a DownloadItem>,
}

#[derive(Default)]
pub struct DownloadsProvider {
    hub: OnceLock<Arc<Hub>>,
    dir: OnceLock<PathBuf>,
    items: Mutex<Vec<DownloadItem>>,
    next_id: AtomicU64,
    browser_logos: Mutex<HashMap<&'static str, Option<String>>>,
}

#[cfg(windows)]
fn downloads_folder() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let out = path.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(path.0 as *const _));
        out
    }
}

#[cfg(not(windows))]
fn downloads_folder() -> Option<PathBuf> {
    None
}

fn is_partial_or_ignored(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    if name.is_empty() || name == "desktop.ini" || name.starts_with('.') {
        return true;
    }
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase)
            .as_deref(),
        Some("crdownload" | "tmp" | "part" | "partial" | "download")
    )
}

fn browser_executable(stem: &str) -> Option<PathBuf> {
    if let Some(running) = process::find_exe(stem) {
        return Some(running);
    }
    let mut candidates = Vec::new();
    for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        let Some(base) = std::env::var_os(env_key) else {
            continue;
        };
        let b = PathBuf::from(base);
        match stem {
            "chrome" => candidates.push(b.join(r"Google\Chrome\Application\chrome.exe")),
            "msedge" => candidates.push(b.join(r"Microsoft\Edge\Application\msedge.exe")),
            "brave" => candidates.push(b.join(r"BraveSoftware\Brave-Browser\Application\brave.exe")),
            _ => {}
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn detect_browser(path: &Path) -> Option<(&'static str, &'static str)> {
    // Prefer a currently running browser if it is one of Chrome / Edge / Brave.
    let zone = std::fs::read_to_string(format!("{}:Zone.Identifier", path.display())).ok();
    let has_web_zone = zone.as_deref().is_some_and(|z| z.contains("ZoneId=3"));
    if let Some(z) = zone.as_deref() {
        let low = z.to_lowercase();
        if low.contains("edge") || low.contains("bing.com") {
            return Some(("msedge", "Microsoft Edge"));
        }
        if low.contains("brave") {
            return Some(("brave", "Brave"));
        }
    }
    for (stem, name) in [
        ("brave", "Brave"),
        ("msedge", "Microsoft Edge"),
        ("chrome", "Google Chrome"),
    ] {
        if process::find_exe(stem).is_some() {
            return Some((stem, name));
        }
    }
    if has_web_zone {
        return Some(("chrome", "Browser"));
    }
    None
}

impl DownloadsProvider {
    fn enabled(&self, hub: &Hub) -> bool {
        hub.app()
            .state::<Settings>()
            .get(ENABLED_KEY)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    }

    fn retention(&self, hub: &Hub) -> u64 {
        let setting = hub.app().state::<Settings>().get(RETENTION_KEY);
        retention_ms(setting.as_ref().and_then(|v| v.as_str()))
    }

    fn logo_for(&self, stem: &'static str) -> Option<String> {
        let mut logos = self.browser_logos.lock().unwrap();
        if let Some(cached) = logos.get(stem) {
            return cached.clone();
        }
        let icon = browser_executable(stem).and_then(|exe| process::app_icon(&exe));
        logos.insert(stem, icon.clone());
        icon
    }

    fn save(&self) {
        let Some(dir) = self.dir.get() else {
            return;
        };
        let items = self.items.lock().unwrap();
        let pinned: Vec<&DownloadItem> = items.iter().filter(|i| i.pinned).collect();
        if pinned.is_empty() {
            let _ = std::fs::remove_file(dir.join(HISTORY_FILE));
            return;
        }
        if let Ok(bytes) = serde_json::to_vec(&SavedHistoryRef {
            next_id: self.next_id.load(Ordering::Relaxed),
            items: pinned,
        }) {
            let tmp = dir.join("history.json.tmp");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join(HISTORY_FILE));
            }
        }
    }

    fn publish(&self, hub: &Hub) {
        let items = self.items.lock().unwrap().clone();
        hub.publish(ID, serde_json::json!({ "items": items }));
    }

    fn prune_expired(&self, hub: &Hub, now: u64) -> bool {
        let max_age = self.retention(hub);
        let changed = {
            let mut items = self.items.lock().unwrap();
            let before = items.len();
            items.retain(|i| i.pinned || !is_expired(i.downloaded_at, now, max_age));
            items.len() != before
        };
        if changed {
            self.save();
        }
        changed
    }

    fn upsert_item(&self, hub: &Hub, item: DownloadItem, flash: bool) -> bool {
        let outcome = {
            let mut items = self.items.lock().unwrap();
            merge_item(&mut items, &self.next_id, item, flash)
        };
        if outcome == UpsertOutcome::Unchanged {
            return false;
        }
        self.save();
        self.publish(hub);
        true
    }

    fn add_file(&self, hub: &Hub, path: &Path, quiet: bool) {
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        if !meta.is_file() {
            return;
        }
        let path_str = path.to_string_lossy().to_string();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path_str.clone());
        let (browser, browser_logo) = match detect_browser(path) {
            Some((stem, label)) => (Some(label.to_string()), self.logo_for(stem)),
            None => (None, None),
        };
        let downloaded_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or_else(now_ms);
        let item = DownloadItem {
            id: 0,
            name,
            path: path_str,
            size: meta.len(),
            category: classify(path),
            browser,
            browser_logo,
            downloaded_at: if quiet { downloaded_at } else { now_ms() },
            pinned: false,
            quiet: false,
        };
        self.upsert_item(hub, item, !quiet);
    }

    fn item_from_browser(&self, row: browser::BrowserDownload) -> Option<DownloadItem> {
        if !row.path.is_file() {
            return None;
        }
        let size = std::fs::metadata(&row.path)
            .map(|m| m.len())
            .unwrap_or(row.received_bytes);
        let path_str = row.path.to_string_lossy().to_string();
        let name = row
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path_str.clone());
        Some(DownloadItem {
            id: 0,
            name,
            path: path_str,
            size,
            category: classify(&row.path),
            browser: Some(row.browser_name.to_string()),
            browser_logo: self.logo_for(row.browser_key),
            downloaded_at: row.downloaded_at,
            pinned: false,
            quiet: false,
        })
    }
}

fn load_history(dir: &Path) -> (Vec<DownloadItem>, u64) {
    let saved = std::fs::read(dir.join(HISTORY_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SavedHistory>(&bytes).ok());
    let Some(saved) = saved else {
        return (Vec::new(), 1);
    };
    let mut max_id = 0u64;
    let mut kept = Vec::new();
    for mut item in saved.items {
        if !item.pinned {
            continue;
        }
        item.quiet = true;
        max_id = max_id.max(item.id);
        kept.push(item);
    }
    let next_id = saved.next_id.max(max_id.saturating_add(1)).max(1);
    (kept, next_id)
}

impl Provider for DownloadsProvider {
    fn id(&self) -> &'static str {
        ID
    }

    fn start(self: Arc<Self>, hub: Arc<Hub>) {
        let dir = hub
            .app()
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("downloads");
        let _ = std::fs::create_dir_all(&dir);
        let (loaded, next_id) = load_history(&dir);
        let _ = self.dir.set(dir);
        *self.items.lock().unwrap() = loaded;
        self.next_id.store(next_id, Ordering::Relaxed);
        let _ = self.hub.set(hub.clone());

        let startup_ms = now_ms();
        let mut browser_watcher = browser::Watcher::default();
        // Mark existing browser history as already seen: only downloads that
        // complete from now on should appear.
        let _ = browser_watcher.poll(0, true);
        self.save();
        self.publish(&hub);

        std::thread::spawn(move || {
            let mut seen: Option<HashSet<PathBuf>> = None;
            let mut ticks = 0u32;
            let mut browser_ticks = 0u32;
            let mut last_retention: Option<u64> = None;

            loop {
                std::thread::sleep(POLL);
                if crate::window::is_paused(hub.app()) || !self.enabled(&hub) {
                    continue;
                }
                ticks += 1;
                let cur_ret = self.retention(&hub);
                if last_retention != Some(cur_ret) || ticks >= PRUNE_TICKS {
                    ticks = 0;
                    last_retention = Some(cur_ret);
                    if self.prune_expired(&hub, now_ms()) {
                        self.publish(&hub);
                    }
                }
                if let Some(folder) = downloads_folder()
                    && let Ok(entries) = std::fs::read_dir(&folder)
                {
                    let mut current = HashSet::new();
                    let mut new_files = Vec::new();
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if is_partial_or_ignored(&path) {
                            continue;
                        }
                        current.insert(path.clone());
                        if let Some(prev) = &seen
                            && !prev.contains(&path)
                        {
                            new_files.push(path);
                        }
                    }
                    if seen.is_some() {
                        for path in new_files {
                            self.add_file(&hub, &path, false);
                        }
                    }
                    seen = Some(current);
                }

                browser_ticks += 1;
                let force = browser_ticks >= BROWSER_POLL_TICKS;
                if force {
                    browser_ticks = 0;
                }
                let now = now_ms();
                let max_age = self.retention(&hub);
                let since = now.saturating_sub(max_age);
                let mut rows = browser_watcher.poll(since, force);
                if !rows.is_empty() {
                    rows.sort_by_key(|row| row.downloaded_at);
                    for row in rows {
                        if is_expired(row.downloaded_at, now, max_age) {
                            continue;
                        }
                        let flash = row.downloaded_at > startup_ms;
                        let Some(item) = self.item_from_browser(row) else {
                            continue;
                        };
                        self.upsert_item(&hub, item, flash);
                    }
                }
            }
        });
    }

    fn action(&self, action: &str, payload: Value) -> Result<Value, String> {
        let hub = self.hub.get().ok_or("downloads: not started")?;
        let id = || {
            payload
                .as_u64()
                .ok_or_else(|| "missing download id".to_string())
        };
        let path_for = |target_id: u64| -> Result<String, String> {
            self.items
                .lock()
                .unwrap()
                .iter()
                .find(|i| i.id == target_id)
                .map(|i| i.path.clone())
                .ok_or_else(|| "download not found".to_string())
        };
        match action {
            "open" => {
                let p = path_for(id()?)?;
                crate::settings::open_url(&p);
            }
            "reveal" => {
                let p = path_for(id()?)?;
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(format!("/select,{p}"))
                        .spawn();
                }
            }
            "pin" => {
                let target = id()?;
                let mut items = self.items.lock().unwrap();
                let mut changed = false;
                if let Some(item) = items.iter_mut().find(|i| i.id == target) {
                    item.pinned = !item.pinned;
                    changed = true;
                }
                drop(items);
                if changed {
                    self.save();
                    self.publish(hub);
                }
            }
            "remove" => {
                let target = id()?;
                let mut items = self.items.lock().unwrap();
                let before = items.len();
                items.retain(|i| i.id != target);
                let changed = items.len() != before;
                drop(items);
                if changed {
                    self.save();
                    self.publish(hub);
                }
            }
            "clear" => {
                let mut items = self.items.lock().unwrap();
                let had = !items.is_empty();
                items.clear();
                drop(items);
                if had {
                    self.save();
                    self.publish(hub);
                }
            }
            _ => return Err(format!("{ID}: unknown action '{action}'")),
        }
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, downloaded_at: u64, browser: Option<&str>) -> DownloadItem {
        DownloadItem {
            id: 0,
            name: Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string()),
            path: path.to_string(),
            size: 10,
            category: classify(Path::new(path)),
            browser: browser.map(str::to_string),
            browser_logo: None,
            downloaded_at,
            pinned: false,
            quiet: false,
        }
    }

    #[test]
    fn deduplicates_folder_scan_and_browser_history_paths() {
        let mut items = Vec::new();
        let next_id = AtomicU64::new(1);
        let path = r"C:\Users\MANTHAN\Pictures\image.webp";

        assert_eq!(
            merge_item(&mut items, &next_id, item(path, 2_000, None), false),
            UpsertOutcome::Added
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 1);
        items[0].pinned = true;

        let browser_path = if cfg!(windows) {
            r"c:\users\manthan\pictures\IMAGE.WEBP"
        } else {
            path
        };
        assert_eq!(
            merge_item(
                &mut items,
                &next_id,
                item(browser_path, 1_000, Some("Microsoft Edge")),
                false
            ),
            UpsertOutcome::Unchanged
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].downloaded_at, 2_000);

        assert_eq!(
            merge_item(
                &mut items,
                &next_id,
                item(browser_path, 3_000, Some("Microsoft Edge")),
                true
            ),
            UpsertOutcome::Updated
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 1);
        assert_eq!(items[0].downloaded_at, 3_000);
        assert_eq!(items[0].browser.as_deref(), Some("Microsoft Edge"));
        assert!(items[0].pinned);
        assert!(!items[0].quiet);
    }

    #[test]
    fn saves_and_loads_only_pinned_items() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "winisland-downloads-persist-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let store = root.join("downloads");
        std::fs::create_dir_all(&store).unwrap();

        let provider = DownloadsProvider::default();
        let _ = provider.dir.set(store.clone());
        provider.next_id.store(7, Ordering::Relaxed);
        {
            let mut items = provider.items.lock().unwrap();
            let mut pinned = item(r"C:\Users\MANTHAN\Pictures\kept.webp", 2_000, None);
            pinned.id = 3;
            pinned.pinned = true;
            let mut temporary = item(r"C:\Users\MANTHAN\Downloads\temp.bin", 1_000, None);
            temporary.id = 4;
            items.push(pinned);
            items.push(temporary);
        }
        provider.save();

        let (loaded, next_id) = load_history(&store);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].path, r"C:\Users\MANTHAN\Pictures\kept.webp");
        assert!(loaded[0].pinned);
        assert!(loaded[0].quiet);
        assert_eq!(next_id, 7);

        let _ = std::fs::remove_dir_all(root);
    }
}
