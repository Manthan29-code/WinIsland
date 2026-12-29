//! Read-only Zed IDE / Editor integration.
//! Auto-detects Zed's executable and local metadata (`%LOCALAPPDATA%\Zed\db\*\db.sqlite`,
//! `threads/`, `conversations/`) and reads open windows + workspace/thread metadata.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use chrono::{Local, TimeZone};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::Manager;

#[cfg(windows)]
use super::process;
use super::{Provider, agent_history, now_ms};
use crate::hub::Hub;
use crate::settings::Settings;

pub const ID: &str = "zed";
const ENABLED_KEY: &str = "agents.zed.enabled";
const POLL: Duration = Duration::from_secs(5);
const RECENT_WINDOW_MS: u64 = 30 * 60_000;
const SEVEN_DAYS_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const FIVE_HOURS_MS: u64 = 5 * 60 * 60 * 1000;

static COPY_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZedSession {
    id: String,
    project: String,
    cwd: Option<String>,
    hwnd: Option<isize>,
    status: &'static str,
    turn_started_at: Option<u64>,
    finished_at: Option<u64>,
    last_event_at: u64,
    model: Option<String>,
    summary: Option<String>,
    prompt: Option<String>,
}

#[derive(Default)]
pub struct ZedProvider {
    hub: OnceLock<Arc<Hub>>,
    last_db_mtime: Mutex<Option<u64>>,
    cached_workspaces: Mutex<Vec<(String, u64)>>,
}

fn enabled(hub: &Hub) -> bool {
    hub.app()
        .state::<Settings>()
        .get(ENABLED_KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let var = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(windows))]
    let var = std::env::var_os("HOME");
    var.map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

#[cfg(windows)]
fn zed_local_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Zed"))
}

#[cfg(target_os = "macos")]
fn zed_local_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join("Library").join("Application Support").join("Zed"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn zed_local_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".local").join("share").join("zed"))
}

#[cfg(windows)]
fn zed_roaming_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Zed"))
}

#[cfg(not(windows))]
fn zed_roaming_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".config").join("zed"))
}

#[cfg(windows)]
fn candidate_executables() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        paths.push(local.join("Programs").join("Zed").join("Zed.exe"));
        paths.push(local.join("Zed").join("Zed.exe"));
    }
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(env_key) {
            paths.push(PathBuf::from(base).join("Zed").join("Zed.exe"));
        }
    }
    paths
}

#[cfg(windows)]
fn detect_exe() -> Option<PathBuf> {
    if let Some(p) = process::find_exe("zed") {
        return Some(p);
    }
    candidate_executables().into_iter().find(|p| p.is_file())
}

#[cfg(not(windows))]
fn detect_exe() -> Option<PathBuf> {
    std::process::Command::new("which")
        .arg("zed")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .filter(|p| p.is_file())
}

/// Auto-detects Zed's SQLite metadata database (`db/0-stable/db.sqlite`, etc.).
fn detect_db_path() -> Option<PathBuf> {
    let local = zed_local_dir()?;
    let db_root = local.join("db");
    for channel in ["0-stable", "0-preview", "0-nightly"] {
        let candidate = db_root.join(channel).join("db.sqlite");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let Ok(entries) = std::fs::read_dir(&db_root) else {
        return None;
    };
    entries
        .flatten()
        .map(|e| e.path().join("db.sqlite"))
        .find(|p| p.is_file())
}

/// Auto-detects any Zed metadata path (DB first, then threads/conversations/config).
fn detect_metadata_path() -> Option<PathBuf> {
    if let Some(db) = detect_db_path() {
        return Some(db);
    }
    if let Some(local) = zed_local_dir() {
        for sub in ["threads", "conversations"] {
            let p = local.join(sub);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    if let Some(roaming) = zed_roaming_dir() {
        for sub in ["conversations", "settings.json"] {
            let p = roaming.join(sub);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

fn modified_ms(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

fn copy_to_temp(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let name = path.file_name()?;
    let dir = std::env::temp_dir().join(format!(
        "winisland-zed-{}-{}",
        std::process::id(),
        COPY_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }
    let dst = dir.join(name);
    if std::fs::copy(path, &dst).is_err() {
        let _ = std::fs::remove_dir_all(&dir);
        return None;
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut src_name = name.to_os_string();
        src_name.push(suffix);
        let src = path.with_file_name(src_name);
        if src.is_file() {
            let mut dst_name = name.to_os_string();
            dst_name.push(suffix);
            let _ = std::fs::copy(&src, dir.join(dst_name));
        }
    }
    Some((dir, dst))
}

fn read_workspaces_from_db(db_path: &Path) -> Vec<(String, u64)> {
    let Some((dir, copy)) = copy_to_temp(db_path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Ok(conn) = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT paths, timestamp FROM workspaces WHERE paths IS NOT NULL AND paths != '' ORDER BY timestamp DESC LIMIT 40",
        ) {
            if let Ok(rows) = stmt.query_map([], |row| {
                let paths: String = row.get(0)?;
                let ts: String = row.get(1).unwrap_or_default();
                Ok((paths, ts))
            }) {
                for row in rows.flatten() {
                    let first_path = row.0.lines().next().unwrap_or("").trim().to_string();
                    if first_path.is_empty() {
                        continue;
                    }
                    let ts_ms = chrono::DateTime::parse_from_rfc3339(&row.1)
                        .map(|dt| dt.timestamp_millis().max(0) as u64)
                        .unwrap_or(0);
                    out.push((first_path, ts_ms));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn folder_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| path.to_string())
}

fn parse_zed_window_title(title: &str) -> Option<String> {
    let t = title.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("Zed") {
        return None;
    }
    let stripped = t
        .strip_suffix(" — Zed")
        .or_else(|| t.strip_suffix(" - Zed"))
        .unwrap_or(t)
        .trim();
    if stripped.is_empty() {
        return None;
    }
    // Zed titles are typically "<file> — <project>" or "<project>".
    let project = stripped
        .rsplit(" — ")
        .next()
        .unwrap_or(stripped)
        .trim();
    (!project.is_empty()).then(|| project.to_string())
}

#[cfg(windows)]
fn live_zed_windows(workspaces: &[(String, u64)]) -> Vec<ZedSession> {
    let now = now_ms();
    let mut sessions = Vec::new();
    let mut seen = HashMap::<String, usize>::new();
    for win in process::open_ide_windows("zed") {
        let project = parse_zed_window_title(&win.title).unwrap_or(win.project);
        let cwd = workspaces
            .iter()
            .find(|(p, _)| folder_name(p).eq_ignore_ascii_case(&project))
            .map(|(p, _)| p.clone());
        let key = cwd
            .as_deref()
            .map(|p| p.to_lowercase())
            .unwrap_or_else(|| project.to_lowercase());
        if seen.contains_key(&key) {
            continue;
        }
        seen.insert(key, sessions.len());
        sessions.push(ZedSession {
            id: format!("zed-win-{}", win.hwnd),
            project,
            cwd,
            hwnd: Some(win.hwnd),
            status: "idle",
            turn_started_at: None,
            finished_at: None,
            last_event_at: now,
            model: None,
            summary: Some(win.title),
            prompt: None,
        });
    }
    sessions
}

#[cfg(not(windows))]
fn live_zed_windows(_workspaces: &[(String, u64)]) -> Vec<ZedSession> {
    Vec::new()
}

fn scan_thread_files(now: u64) -> Vec<u64> {
    let mut dirs = Vec::new();
    if let Some(local) = zed_local_dir() {
        dirs.push(local.join("threads"));
        dirs.push(local.join("conversations"));
    }
    if let Some(roaming) = zed_roaming_dir() {
        dirs.push(roaming.join("conversations"));
    }
    let cutoff = now.saturating_sub(SEVEN_DAYS_MS);
    let mut timestamps = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Some(mtime) = modified_ms(&path)
                && mtime >= cutoff
            {
                timestamps.push(mtime);
            }
        }
    }
    timestamps
}

fn day_key(ms: u64) -> String {
    Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

fn collect_snapshot(provider: &ZedProvider) -> Value {
    let now = now_ms();
    let exe_path = detect_exe();
    let db_path = detect_db_path();
    let metadata_path = detect_metadata_path();
    let zed_found = exe_path.is_some();
    let storage_found = metadata_path.is_some();
    let available = zed_found || storage_found;

    let workspaces = if let Some(ref db) = db_path {
        let mtime = modified_ms(db);
        let mut last_mtime = provider.last_db_mtime.lock().unwrap();
        let mut cached = provider.cached_workspaces.lock().unwrap();
        if *last_mtime != mtime || cached.is_empty() {
            *cached = read_workspaces_from_db(db);
            *last_mtime = mtime;
        }
        cached.clone()
    } else {
        Vec::new()
    };

    let mut sessions = live_zed_windows(&workspaces);
    if sessions.is_empty() {
        for (idx, (path, ts)) in workspaces.iter().take(4).enumerate() {
            if now.saturating_sub(*ts) <= RECENT_WINDOW_MS {
                sessions.push(ZedSession {
                    id: format!("zed-ws-{idx}"),
                    project: folder_name(path),
                    cwd: Some(path.clone()),
                    hwnd: None,
                    status: "idle",
                    turn_started_at: None,
                    finished_at: None,
                    last_event_at: *ts,
                    model: None,
                    summary: None,
                    prompt: None,
                });
            }
        }
    }

    let thread_times = scan_thread_files(now);
    let mut daily_counts: HashMap<String, u64> = HashMap::new();
    let mut last_5h = 0u64;
    let cutoff_5h = now.saturating_sub(FIVE_HOURS_MS);
    for ts in &thread_times {
        let k = day_key(*ts);
        if !k.is_empty() {
            *daily_counts.entry(k).or_default() += 1;
        }
        if *ts >= cutoff_5h {
            last_5h += 1;
        }
    }
    let today = day_key(now);
    let today_count = daily_counts.get(&today).copied().unwrap_or(0);
    let scanned: Vec<(String, agent_history::DailyCount)> = daily_counts
        .into_iter()
        .map(|(date, responses)| {
            (
                date,
                agent_history::DailyCount {
                    tokens: 0,
                    responses: responses as usize,
                },
            )
        })
        .collect();
    let history = if let Some(hub) = provider.hub.get() {
        agent_history::merge_daily(hub.app(), ID, &scanned)
    } else {
        Vec::new()
    };

    json!({
        "available": available,
        "zedFound": zed_found,
        "storageFound": storage_found,
        "exePath": exe_path.map(|p| p.to_string_lossy().to_string()),
        "metadataPath": metadata_path.map(|p| p.to_string_lossy().to_string()),
        "sessions": sessions,
        "limits": [],
        "model": Value::Null,
        "responsesToday": today_count,
        "usage": {
            "daily": history,
            "last5hTokens": last_5h,
        },
    })
}

fn spawn_poll(provider: Arc<ZedProvider>, hub: Arc<Hub>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(POLL);
            if crate::window::is_paused(hub.app()) {
                continue;
            }
            if !enabled(&hub) {
                hub.publish(ID, json!({ "available": false }));
                continue;
            }
            hub.publish(ID, collect_snapshot(&provider));
        }
    });
}

impl Provider for ZedProvider {
    fn id(&self) -> &'static str {
        ID
    }

    fn start(self: Arc<Self>, hub: Arc<Hub>) {
        let _ = self.hub.set(hub.clone());
        let initial = if enabled(&hub) {
            collect_snapshot(&self)
        } else {
            json!({ "available": false })
        };
        hub.publish(ID, initial);
        spawn_poll(self, hub);
    }

    fn action(&self, action: &str, payload: Value) -> Result<Value, String> {
        match action {
            "focusWindow" => {
                #[cfg(windows)]
                if let Some(hwnd) = payload.as_i64() {
                    process::focus_window(hwnd as isize);
                }
                Ok(Value::Null)
            }
            "openProject" => {
                if let Some(path) = payload.as_str()
                    && !path.is_empty()
                {
                    if let Some(exe) = detect_exe() {
                        let _ = std::process::Command::new(exe).arg(path).spawn();
                    } else {
                        crate::settings::open_url(path);
                    }
                }
                Ok(Value::Null)
            }
            _ => Err(format!("{ID}: unknown action '{action}'")),
        }
    }
}
