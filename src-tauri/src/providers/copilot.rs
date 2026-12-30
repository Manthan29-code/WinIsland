//! Read-only VS Code (GitHub Copilot Chat) integration.
//! Reads local chat sessions from `%APPDATA%\Code\User\workspaceStorage\*\chatSessions\*.json`
//! and optionally fetches Copilot plan quota from GitHub if signed in.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use chrono::{Local, TimeZone};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::Manager;

#[cfg(windows)]
use super::process;
use super::{Provider, credentials, now_ms};
use crate::hub::Hub;
use crate::settings::Settings;

pub const ID: &str = "copilot";
const ENABLED_KEY: &str = "agents.copilot.enabled";
const TOKEN_TARGET: &str = "dynamic-island:github";
const POLL: Duration = Duration::from_secs(5);
const LIMITS_TTL_MS: u64 = 120_000;
const WORKING_WINDOW_MS: u64 = 90_000;
const RECENT_WINDOW_MS: u64 = 30 * 60_000;
const SEVEN_DAYS_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const FIVE_HOURS_MS: u64 = 5 * 60 * 60 * 1000;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CopilotSession {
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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CopilotLimit {
    id: String,
    label: String,
    used_pct: f64,
    resets_at: Option<u64>,
}

#[derive(Clone)]
struct CachedFile {
    mtime_ms: u64,
    len: u64,
    session: Option<CopilotSession>,
    response_times: Vec<u64>,
}

struct LimitsCache {
    fetched_at: u64,
    has_auth: bool,
    limits: Vec<CopilotLimit>,
}

#[derive(Default)]
pub struct CopilotProvider {
    hub: OnceLock<Arc<Hub>>,
    cache: Mutex<HashMap<PathBuf, CachedFile>>,
    limits: Mutex<Option<LimitsCache>>,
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
fn vscode_user_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Code").join("User"))
}

#[cfg(target_os = "macos")]
fn vscode_user_dir() -> Option<PathBuf> {
    home_dir().map(|h| {
        h.join("Library")
            .join("Application Support")
            .join("Code")
            .join("User")
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn vscode_user_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".config").join("Code").join("User"))
}

#[cfg(windows)]
fn vscode_running() -> bool {
    process::find_exe("code").is_some()
}

#[cfg(target_os = "macos")]
fn vscode_running() -> bool {
    std::process::Command::new("pgrep")
        .args(["-f", "Visual Studio Code.app/Contents/MacOS"])
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn vscode_running() -> bool {
    false
}

fn code_executable() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(running) = process::find_exe("code") {
        return Some(running);
    }
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(
                PathBuf::from(local)
                    .join("Programs")
                    .join("Microsoft VS Code")
                    .join("Code.exe"),
            );
        }
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(base) = std::env::var_os(env_key) {
                candidates.push(
                    PathBuf::from(base)
                        .join("Microsoft VS Code")
                        .join("Code.exe"),
                );
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut bases = vec![PathBuf::from("/Applications")];
        if let Some(home) = home_dir() {
            bases.push(home.join("Applications"));
        }
        for base in bases {
            let app = base.join("Visual Studio Code.app");
            candidates.push(
                app.join("Contents")
                    .join("Resources")
                    .join("app")
                    .join("bin")
                    .join("code"),
            );
            candidates.push(app.join("Contents").join("MacOS").join("Electron"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn modified_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn decode_workspace_folder(workspace_dir: &Path) -> (String, Option<String>) {
    let fallback = ("VS Code".to_string(), None);
    let Ok(text) = std::fs::read_to_string(workspace_dir.join("workspace.json")) else {
        return fallback;
    };
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return fallback;
    };
    let Some(uri) = val.get("folder").and_then(Value::as_str) else {
        return fallback;
    };
    let Ok(parsed) = url::Url::parse(uri) else {
        return fallback;
    };
    if parsed.scheme() == "file"
        && let Ok(path) = parsed.to_file_path()
    {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        return (name, Some(path.to_string_lossy().to_string()));
    }
    fallback
}

fn short_model(raw: &str) -> String {
    let trimmed = raw.strip_prefix("copilot/").unwrap_or(raw);
    trimmed.to_string()
}

fn clip_line(s: &str, max: usize) -> String {
    let collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max {
        collapsed
    } else {
        let mut out: String = collapsed.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn parse_time_ms(v: &Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return (n > 0).then_some(n);
    }
    if let Some(f) = v.as_f64() {
        return (f > 0.0).then_some(f as u64);
    }
    v.as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis().max(0) as u64)
}

/// When a chat request finished (or was last active): completion time if
/// known, otherwise the request's start time.
fn request_time(req: &Value) -> Option<u64> {
    [
        req.get("responseTimestamp"),
        req.pointer("/modelState/completedAt"),
        req.get("timestamp"),
    ]
    .into_iter()
    .flatten()
    .find_map(parse_time_ms)
}

fn response_has_answer(req: &Value) -> bool {
    req.get("response")
        .and_then(Value::as_array)
        .is_some_and(|parts| {
            parts.iter().any(|part| {
                part.get("value")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty())
                    || part.get("kind").and_then(Value::as_str) == Some("text")
            })
        })
}

fn has_completion_marker(req: &Value) -> bool {
    req.get("isComplete").and_then(Value::as_bool) == Some(true)
        || req.get("result").is_some_and(|r| !r.is_null())
        || req
            .pointer("/modelState/completedAt")
            .is_some_and(|v| parse_time_ms(v).is_some())
}

/// A legacy chat request is finished when it carries a completion marker. In
/// older files that have no markers at all, a non-empty assistant answer is
/// the only completion signal available.
fn request_completed(req: &Value, markers_used: bool) -> bool {
    if markers_used {
        has_completion_marker(req)
    } else {
        has_completion_marker(req) || response_has_answer(req)
    }
}

fn ensure_slot<'a>(root: &'a mut Value, path: &[Value]) -> Option<&'a mut Value> {
    let mut cur = root;
    for key in path {
        if let Some(idx) = key.as_u64() {
            if !cur.is_array() {
                *cur = Value::Array(Vec::new());
            }
            let arr = cur.as_array_mut()?;
            let idx = idx as usize;
            if arr.len() <= idx {
                arr.resize(idx + 1, Value::Null);
            }
            cur = &mut arr[idx];
        } else if let Some(name) = key.as_str() {
            if !cur.is_object() {
                *cur = Value::Object(serde_json::Map::new());
            }
            cur = cur
                .as_object_mut()?
                .entry(name.to_string())
                .or_insert(Value::Null);
        } else {
            return None;
        }
    }
    Some(cur)
}

/// `chatSessions/*.jsonl` files are event logs: kind 0 is the initial snapshot,
/// kind 1 sets the value at path `k`, kind 2 appends `v` to the array at `k`.
fn replay_chat_events(text: &str) -> Value {
    let mut root = json!({ "requests": [] });
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(v) = ev.get("v") else {
            continue;
        };
        let kind = ev.get("kind").and_then(Value::as_u64);
        match kind {
            Some(0) => root = v.clone(),
            Some(1) => {
                let Some(path) = ev.get("k").and_then(Value::as_array) else {
                    continue;
                };
                if let Some(slot) = ensure_slot(&mut root, path) {
                    *slot = v.clone();
                }
            }
            Some(2) => {
                let Some(path) = ev.get("k").and_then(Value::as_array) else {
                    continue;
                };
                let Some(slot) = ensure_slot(&mut root, path) else {
                    continue;
                };
                if let Value::Array(arr) = slot {
                    match v {
                        Value::Array(items) => arr.extend(items.iter().cloned()),
                        other => arr.push(other.clone()),
                    }
                } else {
                    *slot = v.clone();
                }
            }
            _ => {}
        }
    }
    root
}

fn parse_chat_state(
    val: &Value,
    path: &Path,
    project: String,
    cwd: Option<String>,
    now: u64,
    vscode_running: bool,
) -> Option<(Option<CopilotSession>, Vec<u64>)> {
    let requests = val.get("requests").and_then(Value::as_array)?;
    if requests.is_empty() {
        return Some((None, Vec::new()));
    }

    let id = val
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        });

    let session_last = ["lastMessageDate", "creationDate"]
        .into_iter()
        .find_map(|k| val.get(k).and_then(parse_time_ms))
        .unwrap_or(0);

    let markers_used = requests.iter().any(has_completion_marker);
    let mut response_times = Vec::with_capacity(requests.len());
    let mut seen = std::collections::HashSet::new();
    let mut last_req: Option<&Value> = None;
    for (index, req) in requests.iter().enumerate() {
        if !req.is_object() {
            continue;
        }
        let key = req
            .get("requestId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("#{index}"));
        if !seen.insert(key) {
            continue;
        }
        last_req = Some(req);
        if request_completed(req, markers_used)
            && let Some(ts) = request_time(req).filter(|ts| *ts > 0)
        {
            response_times.push(ts);
        }
    }

    let last_req = last_req?;
    let last_ts = request_time(last_req)
        .unwrap_or(session_last)
        .max(session_last);

    let is_complete = request_completed(last_req, markers_used);

    let status = if !is_complete && vscode_running && now.saturating_sub(last_ts) < WORKING_WINDOW_MS
    {
        "working"
    } else if now.saturating_sub(last_ts) < RECENT_WINDOW_MS {
        "done"
    } else {
        "idle"
    };

    let prompt = last_req
        .pointer("/message/text")
        .and_then(Value::as_str)
        .map(|s| clip_line(s, 120))
        .filter(|s| !s.is_empty());

    let model = last_req
        .get("modelId")
        .and_then(Value::as_str)
        .map(short_model);

    let summary = last_req
        .get("response")
        .and_then(Value::as_array)
        .and_then(|parts| {
            parts
                .iter()
                .find_map(|p| p.get("value").and_then(Value::as_str))
        })
        .map(|s| clip_line(s, 140))
        .filter(|s| !s.is_empty());

    let session = CopilotSession {
        id,
        project,
        cwd,
        hwnd: None,
        status,
        turn_started_at: (status == "working").then_some(last_ts),
        finished_at: (status == "done").then_some(last_ts),
        last_event_at: last_ts,
        model,
        summary,
        prompt,
    };
    Some((Some(session), response_times))
}

/// Legacy VS Code chat session: `.json` is a saved session state, `.jsonl` is
/// an append-only event log of that state.
fn parse_session_file(
    path: &Path,
    project: String,
    cwd: Option<String>,
    now: u64,
    vscode_running: bool,
) -> Option<(Option<CopilotSession>, Vec<u64>)> {
    let text = std::fs::read_to_string(path).ok()?;
    let state = if path.extension().is_some_and(|e| e == "jsonl") {
        replay_chat_events(&text)
    } else {
        serde_json::from_str::<Value>(&text).ok()?
    };
    parse_chat_state(&state, path, project, cwd, now, vscode_running)
}

struct AgentCall {
    ts: u64,
    tool_requests: usize,
    content: String,
    final_answer: bool,
    commentary: bool,
}

fn project_from_cwd(cwd: &str) -> String {
    Path::new(cwd)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "VS Code".to_string())
}

/// Current VS Code Copilot Chat (agent host) sessions write one `events.jsonl`
/// per session under `%USERPROFILE%\.copilot\session-state\<id>\`. A finished
/// reply is a model call (grouped by `apiCallId` across streamed chunks) with
/// text and no tool requests; intermediate tool-calling steps are not replies.
fn parse_agent_events(
    path: &Path,
    mtime: u64,
    now: u64,
    vscode_running: bool,
) -> Option<(Option<CopilotSession>, Vec<u64>)> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut cwd: Option<String> = None;
    let mut selected_model: Option<String> = None;
    let mut last_prompt: Option<String> = None;
    let mut last_model: Option<String> = None;
    let mut calls: Vec<AgentCall> = Vec::new();
    let mut call_index: HashMap<String, usize> = HashMap::new();
    let mut latest_event = 0u64;

    for line in text.lines() {
        if !(line.contains("assistant.message")
            || line.contains("user.message")
            || line.contains("session.start"))
        {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let data = v.get("data");
        let event_ts = v.get("timestamp").and_then(parse_time_ms);
        match v.get("type").and_then(Value::as_str) {
            Some("session.start") => {
                if let Some(d) = data {
                    cwd = d
                        .pointer("/context/cwd")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .filter(|s| !s.is_empty());
                    selected_model = d
                        .get("selectedModel")
                        .and_then(Value::as_str)
                        .map(short_model)
                        .filter(|s| !s.is_empty() && s != "auto");
                }
            }
            Some("user.message") => {
                if let Some(ts) = event_ts {
                    latest_event = latest_event.max(ts);
                }
                if let Some(content) = data.and_then(|d| d.get("content")).and_then(Value::as_str) {
                    let clipped = clip_line(content, 120);
                    if !clipped.is_empty() {
                        last_prompt = Some(clipped);
                    }
                }
            }
            Some("assistant.message") => {
                let Some(d) = data else { continue };
                let Some(ts) = event_ts else { continue };
                latest_event = latest_event.max(ts);
                let Some(key) = d
                    .get("apiCallId")
                    .and_then(Value::as_str)
                    .or_else(|| d.get("messageId").and_then(Value::as_str))
                    .or_else(|| v.get("id").and_then(Value::as_str))
                else {
                    continue;
                };
                if let Some(model) = d.get("model").and_then(Value::as_str) {
                    let model = short_model(model);
                    if !model.is_empty() {
                        last_model = Some(model);
                    }
                }
                let idx = *call_index.entry(key.to_string()).or_insert_with(|| {
                    calls.push(AgentCall {
                        ts,
                        tool_requests: 0,
                        content: String::new(),
                        final_answer: false,
                        commentary: false,
                    });
                    calls.len() - 1
                });
                let call = &mut calls[idx];
                call.ts = call.ts.max(ts);
                if let Some(tools) = d.get("toolRequests").and_then(Value::as_array) {
                    call.tool_requests += tools.len();
                }
                if let Some(content) = d.get("content").and_then(Value::as_str) {
                    call.content.push_str(content);
                }
                match d.get("phase").and_then(Value::as_str) {
                    Some("final_answer") => call.final_answer = true,
                    Some("commentary") => call.commentary = true,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    let mut response_times = Vec::new();
    let mut last_answer: Option<String> = None;
    for call in &calls {
        let has_text = !call.content.trim().is_empty();
        if call.tool_requests == 0 && has_text && (call.final_answer || !call.commentary) {
            response_times.push(call.ts);
            let summary = clip_line(&call.content, 140);
            if !summary.is_empty() {
                last_answer = Some(summary);
            }
        }
    }

    let last_ts = mtime.max(latest_event);
    let status = if vscode_running && now.saturating_sub(last_ts) < WORKING_WINDOW_MS {
        "working"
    } else if now.saturating_sub(last_ts) < RECENT_WINDOW_MS {
        "done"
    } else {
        "idle"
    };
    let id = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let project = cwd
        .as_deref()
        .map(project_from_cwd)
        .unwrap_or_else(|| "VS Code".to_string());
    let session = CopilotSession {
        id: format!("agent-{id}"),
        project,
        cwd,
        hwnd: None,
        status,
        turn_started_at: (status == "working").then_some(last_ts),
        finished_at: (status == "done").then_some(last_ts),
        last_event_at: last_ts,
        model: last_model.or(selected_model),
        summary: last_answer,
        prompt: last_prompt,
    };
    Some((Some(session), response_times))
}

fn copilot_session_state_dir() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("COPILOT_HOME") {
        return Some(PathBuf::from(home).join("session-state"));
    }
    home_dir().map(|p| p.join(".copilot").join("session-state"))
}

fn github_token() -> Option<String> {
    if let Some(tok) = credentials::read(TOKEN_TARGET).filter(|t| !t.trim().is_empty()) {
        return Some(tok);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("gh")
            .args(["auth", "token"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        if out.status.success() {
            let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !tok.is_empty() {
                return Some(tok);
            }
        }
    }
    None
}

fn fetch_copilot_limits(token: &str) -> Option<Vec<CopilotLimit>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .into();
    let mut response = agent
        .get("https://api.github.com/copilot_internal/user")
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "WinIsland")
        .call()
        .ok()?;
    let body = response
        .body_mut()
        .with_config()
        .limit(256 * 1024)
        .read_to_string()
        .ok()?;
    let val: Value = serde_json::from_str(&body).ok()?;
    let reset_at = val
        .get("quota_reset_date_utc")
        .or_else(|| val.get("quota_reset_date"))
        .and_then(Value::as_str)
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp_millis() as u64);

    let snapshots = val.get("quota_snapshots")?.as_object()?;
    let mut limits = Vec::new();
    for (key, label) in [
        ("premium_interactions", "Premium"),
        ("chat", "Chat"),
        ("completions", "Completions"),
    ] {
        let Some(snap) = snapshots.get(key) else {
            continue;
        };
        if snap.get("unlimited").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(remaining) = snap.get("percent_remaining").and_then(Value::as_f64) else {
            continue;
        };
        let used_pct = (100.0 - remaining).clamp(0.0, 100.0);
        limits.push(CopilotLimit {
            id: format!("copilot-{key}"),
            label: label.to_string(),
            used_pct,
            resets_at: reset_at,
        });
    }
    Some(limits)
}

impl CopilotProvider {
    fn refresh(&self, hub: &Hub, force_limits: bool) {
        if !enabled(hub) {
            hub.publish(
                ID,
                json!({
                    "available": false,
                    "sessions": [],
                    "limits": [],
                    "hasAuth": false,
                    "responsesToday": 0,
                    "usage": { "daily": [], "last5hTokens": 0 },
                }),
            );
            return;
        }

        let Some(user_dir) = vscode_user_dir() else {
            hub.publish(ID, json!({ "available": false, "sessions": [], "limits": [] }));
            return;
        };
        let ws_root = user_dir.join("workspaceStorage");
        let empty_root = user_dir.join("globalStorage").join("emptyWindowChatSessions");
        let state_root = copilot_session_state_dir();
        let has_state_storage = state_root.as_ref().is_some_and(|p| p.is_dir());
        let code_exe = code_executable();
        let available =
            ws_root.is_dir() || empty_root.is_dir() || has_state_storage || code_exe.is_some();

        if !available {
            hub.publish(ID, json!({ "available": false, "sessions": [], "limits": [] }));
            return;
        }

        let now = now_ms();
        let cutoff = now.saturating_sub(SEVEN_DAYS_MS);
        let vscode_running = vscode_running();

        let mut session_files: Vec<(PathBuf, String, Option<String>)> = Vec::new();
        if let Ok(workspaces) = std::fs::read_dir(&ws_root) {
            for ws in workspaces.flatten() {
                let ws_path = ws.path();
                let chat_dir = ws_path.join("chatSessions");
                if !chat_dir.is_dir() {
                    continue;
                }
                let (project, cwd) = decode_workspace_folder(&ws_path);
                if let Ok(files) = std::fs::read_dir(&chat_dir) {
                    for f in files.flatten() {
                        let p = f.path();
                        if p.extension().is_some_and(|e| e == "json" || e == "jsonl") {
                            session_files.push((p, project.clone(), cwd.clone()));
                        }
                    }
                }
            }
        }
        if let Ok(files) = std::fs::read_dir(&empty_root) {
            for f in files.flatten() {
                let p = f.path();
                if p.extension().is_some_and(|e| e == "json" || e == "jsonl") {
                    session_files.push((p, "VS Code".to_string(), None));
                }
            }
        }
        let mut event_files: Vec<PathBuf> = Vec::new();
        if let Some(root) = state_root.as_ref().filter(|p| p.is_dir())
            && let Ok(dirs) = std::fs::read_dir(root)
        {
            for d in dirs.flatten() {
                let p = d.path().join("events.jsonl");
                if p.is_file() {
                    event_files.push(p);
                }
            }
        }

        let mut cache = self.cache.lock().unwrap();
        let mut sessions = Vec::new();
        let mut all_response_times = Vec::new();

        for (path, project, cwd) in session_files {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let mtime = modified_ms(&meta);
            if mtime < cutoff {
                continue;
            }
            let len = meta.len();
            let hit = cache.get(&path).is_some_and(|c| {
                c.mtime_ms == mtime
                    && c.len == len
                    && c.session.as_ref().is_none_or(|s| {
                        s.status != "working"
                            || (vscode_running && now.saturating_sub(s.last_event_at) < WORKING_WINDOW_MS)
                    })
            });
            if !hit {
                if let Some((session, response_times)) =
                    parse_session_file(&path, project, cwd, now, vscode_running)
                {
                    cache.insert(
                        path.clone(),
                        CachedFile {
                            mtime_ms: mtime,
                            len,
                            session,
                            response_times,
                        },
                    );
                }
            }
            if let Some(entry) = cache.get(&path) {
                if let Some(ref s) = entry.session {
                    sessions.push(s.clone());
                }
                all_response_times.extend_from_slice(&entry.response_times);
            }
        }

        for path in event_files {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let mtime = modified_ms(&meta);
            if mtime < cutoff {
                continue;
            }
            let len = meta.len();
            let hit = cache.get(&path).is_some_and(|c| {
                c.mtime_ms == mtime
                    && c.len == len
                    && c.session.as_ref().is_none_or(|s| {
                        s.status != "working"
                            || (vscode_running && now.saturating_sub(s.last_event_at) < WORKING_WINDOW_MS)
                    })
            });
            if !hit {
                if let Some((session, response_times)) =
                    parse_agent_events(&path, mtime, now, vscode_running)
                {
                    cache.insert(
                        path.clone(),
                        CachedFile {
                            mtime_ms: mtime,
                            len,
                            session,
                            response_times,
                        },
                    );
                }
            }
            if let Some(entry) = cache.get(&path) {
                if let Some(ref s) = entry.session {
                    sessions.push(s.clone());
                }
                all_response_times.extend_from_slice(&entry.response_times);
            }
        }
        drop(cache);

        sessions.sort_by(|a, b| b.last_event_at.cmp(&a.last_event_at));
        // Ensure every currently open VS Code window (e.g. `.claude`) appears in NOW and can be focused.
        #[cfg(windows)]
        for win in process::open_ide_windows("code") {
            if let Some(existing) = sessions
                .iter_mut()
                .find(|s| s.project.eq_ignore_ascii_case(&win.project))
            {
                existing.hwnd = Some(win.hwnd);
                if existing.status == "idle" {
                    existing.status = "done";
                    existing.last_event_at = existing.last_event_at.max(now);
                }
            } else {
                sessions.insert(
                    0,
                    CopilotSession {
                        id: format!("win-{}", win.hwnd),
                        project: win.project,
                        cwd: None,
                        hwnd: Some(win.hwnd),
                        status: "done",
                        turn_started_at: None,
                        finished_at: None,
                        last_event_at: now,
                        model: None,
                        summary: Some(win.title),
                        prompt: None,
                    },
                );
            }
        }
        let model = sessions.first().and_then(|s| s.model.clone());
        sessions.truncate(12);

        // Build 7-day response counts.
        let today = Local::now().date_naive();
        let mut daily_counts = [0usize; 7];
        let mut last5h_responses = 0usize;
        let five_h_cutoff = now.saturating_sub(FIVE_HOURS_MS);

        for &ts in &all_response_times {
            if ts >= five_h_cutoff {
                last5h_responses += 1;
            }
            if let Some(dt) = Local.timestamp_millis_opt(ts as i64).single() {
                let days_ago = today.signed_duration_since(dt.date_naive()).num_days();
                if (0..7).contains(&days_ago) {
                    daily_counts[6 - days_ago as usize] += 1;
                }
            }
        }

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
        let daily = super::agent_history::merge_daily(hub.app(), ID, &scanned);

        // Limits cache (refreshed on demand / throttled to 2 min).
        let (has_auth, limits) = {
            let mut guard = self.limits.lock().unwrap();
            let stale = guard
                .as_ref()
                .is_none_or(|c| now.saturating_sub(c.fetched_at) >= LIMITS_TTL_MS);
            if force_limits || stale {
                let token = github_token();
                let has_auth = token.is_some();
                let limits = token
                    .as_deref()
                    .and_then(fetch_copilot_limits)
                    .unwrap_or_default();
                *guard = Some(LimitsCache {
                    fetched_at: now,
                    has_auth,
                    limits,
                });
            }
            let cached = guard.as_ref().unwrap();
            (cached.has_auth, cached.limits.clone())
        };
        let limits_json: Vec<Value> = limits
            .into_iter()
            .filter_map(|l| serde_json::to_value(l).ok())
            .collect();
        let synced_limits = super::agent_history::sync_quota(hub.app(), ID, limits_json);

        hub.publish(
            ID,
            json!({
                "available": true,
                "sessions": sessions,
                "limits": synced_limits,
                "hasAuth": has_auth,
                "model": model,
                "responsesToday": daily_counts[6],
                "usage": {
                    "daily": daily,
                    "last5hTokens": last5h_responses,
                },
                "vscodeFound": code_exe.is_some(),
                "storageFound": ws_root.is_dir() || has_state_storage,
            }),
        );
    }
}

impl Provider for CopilotProvider {
    fn id(&self) -> &'static str {
        ID
    }

    fn start(self: Arc<Self>, hub: Arc<Hub>) {
        let _ = self.hub.set(hub.clone());
        std::thread::spawn(move || {
            loop {
                if !crate::window::is_paused(hub.app()) {
                    self.refresh(&hub, false);
                }
                std::thread::sleep(POLL);
            }
        });
    }

    fn action(&self, action: &str, payload: Value) -> Result<Value, String> {
        let hub = self.hub.get().ok_or("copilot: not started")?;
        match action {
            "refreshLimits" => {
                self.refresh(hub, true);
                Ok(Value::Null)
            }
            "focusWindow" => {
                #[cfg(windows)]
                if let Some(hwnd) = payload.as_i64() {
                    process::focus_window(hwnd as isize);
                }
                #[cfg(not(windows))]
                let _ = payload;
                Ok(Value::Null)
            }
            "openProject" => {
                let Some(cwd) = payload.as_str().filter(|s| !s.trim().is_empty()) else {
                    return Ok(Value::Null);
                };
                if let Some(exe) = code_executable() {
                    let _ = std::process::Command::new(exe).arg(cwd).spawn();
                } else {
                    let _ = std::process::Command::new("code").arg(cwd).spawn();
                }
                Ok(Value::Null)
            }
            _ => Err(format!("{ID}: unsupported action '{action}'")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_file(name: &str, content: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "winisland-copilot-test-{}-{}",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn ms(iso: &str) -> u64 {
        parse_time_ms(&json!(iso)).unwrap()
    }

    #[test]
    fn counts_agent_host_final_answers_only() {
        let events = [
            r#"{"type":"session.start","timestamp":"2026-12-15T05:00:00Z","data":{"sessionId":"s1","selectedModel":"auto","context":{"cwd":"C:\\work\\proj"}}}"#,
            r#"{"type":"user.message","timestamp":"2026-12-15T05:00:01Z","data":{"content":"fix the bug"}}"#,
            r#"{"type":"assistant.message","timestamp":"2026-12-15T05:00:02Z","data":{"apiCallId":"call-1","model":"copilot/gpt-5","content":"","toolRequests":[{"toolCallId":"t1"}],"phase":null}}"#,
            r#"{"type":"assistant.message","timestamp":"2026-12-15T05:00:03Z","data":{"apiCallId":"call-2","model":"copilot/gpt-5","content":"Checking the file first.","toolRequests":[{"toolCallId":"t2"}],"phase":"commentary"}}"#,
            r#"{"type":"assistant.message","timestamp":"2026-12-15T05:00:04Z","data":{"apiCallId":"call-3","model":"copilot/gpt-5","content":"First part. ","toolRequests":[],"chunkIndex":0,"chunkCount":2}}"#,
            r#"{"type":"assistant.message","timestamp":"2026-12-15T05:00:05Z","data":{"apiCallId":"call-3","model":"copilot/gpt-5","content":"Second part.","toolRequests":[],"chunkIndex":1,"chunkCount":2,"phase":"final_answer"}}"#,
            r#"{"type":"assistant.turn_end","timestamp":"2026-12-15T05:00:05Z","data":{"turnId":"2"}}"#,
            r#"{"type":"user.message","timestamp":"2026-12-15T05:10:00Z","data":{"content":"second question"}}"#,
            r#"{"type":"assistant.message","timestamp":"2026-12-15T05:10:05Z","data":{"apiCallId":"call-4","model":"copilot/gpt-5","content":"Final without phase.","toolRequests":[]}}"#,
        ]
        .join("\n");
        let path = temp_file("events.jsonl", &events);
        let now = ms("2026-12-15T06:00:00Z");
        let (session, times) = parse_agent_events(&path, now - 1000, now, false).unwrap();
        assert_eq!(
            times,
            vec![
                ms("2026-12-15T05:00:05Z"),
                ms("2026-12-15T05:10:05Z")
            ]
        );
        let s = session.unwrap();
        assert_eq!(s.project, "proj");
        assert_eq!(s.model.as_deref(), Some("gpt-5"));
        assert_eq!(s.prompt.as_deref(), Some("second question"));
        assert_eq!(s.summary.as_deref(), Some("Final without phase."));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn replays_legacy_chat_event_log_and_dedupes() {
        let events = [
            r#"{"kind":0,"v":{"sessionId":"s1","requests":[{"requestId":"r1","timestamp":1000,"modelId":"copilot/gpt-5","message":{"text":"first"},"response":[{"value":"hello"}],"modelState":{"completedAt":1500}}]}}"#,
            r#"{"kind":2,"k":["requests"],"v":[{"requestId":"r2","timestamp":2000,"modelId":"copilot/gpt-5","message":{"text":"second"},"response":[{"kind":"mcpServersStarting"}]}]}"#,
            r#"{"kind":2,"k":["requests"],"v":[{"requestId":"r2","timestamp":2000,"modelId":"copilot/gpt-5","message":{"text":"second"},"response":[]}]}"#,
            r#"{"kind":2,"k":["requests",1,"response"],"v":[{"value":"second answer"}]}"#,
            r#"{"kind":1,"k":["requests",1,"modelState"],"v":{"value":1,"completedAt":2500}}"#,
            r#"{"kind":1,"k":["requests",1,"result"],"v":{"timings":{"totalElapsed":500}}}"#,
            r#"{"kind":2,"k":["requests"],"v":[{"requestId":"r3","timestamp":3000,"modelId":"copilot/gpt-5","message":{"text":"third"},"response":[{"value":"still streaming"}]}]}"#,
        ]
        .join("\n");
        let path = temp_file("legacy.jsonl", &events);
        let now = 10_000;
        let (session, times) = parse_session_file(
            &path,
            "proj".into(),
            Some("C:\\work\\proj".into()),
            now,
            false,
        )
        .unwrap();
        assert_eq!(times, vec![1500, 2500]);
        let s = session.unwrap();
        assert_eq!(s.prompt.as_deref(), Some("third"));
        assert_eq!(s.summary.as_deref(), Some("still streaming"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn counts_legacy_json_answers_without_completion_markers() {
        let state = json!({
            "sessionId": "legacy",
            "requests": [
                {"requestId": "a", "timestamp": 1000, "modelId": "copilot/gpt-5", "message": {"text": "q1"}, "response": [{"value": "done one"}]},
                {"requestId": "b", "timestamp": 2000, "modelId": "copilot/gpt-5", "message": {"text": "q2"}, "response": [{"value": "done two"}]},
                {"requestId": "c", "timestamp": 3000, "modelId": "copilot/gpt-5", "message": {"text": "q3"}, "response": []}
            ]
        });
        let path = temp_file("legacy.json", &state.to_string());
        let now = 10_000;
        let (session, times) = parse_session_file(&path, "proj".into(), None, now, false).unwrap();
        assert_eq!(times, vec![1000, 2000]);
        let s = session.unwrap();
        assert_eq!(s.prompt.as_deref(), Some("q3"));
        assert_eq!(s.summary, None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn ignores_state_files_without_requests() {
        let path = temp_file("state.json", r#"{"sessionId":"edit"}"#);
        assert!(parse_session_file(&path, "proj".into(), None, 6000, true).is_none());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
