//! Windows notifications (WhatsApp, Teams, Outlook, Discord…) mirrored into
// Short in-memory `state`/`ctx` locks on the dedicated notifications polling thread.
#![allow(clippy::disallowed_methods)]
//! the island: each new toast arrives as an alert, and the module keeps a
//! short history. Dismissing one in the Notification Center drops it here too.
//!
//! Windows only lets apps with *package identity* read notifications, so the
//! island registers a sparse package for itself (`package.rs`) on request.
//! Polls instead of relying on `NotificationChanged`, which is unreliable for
//! unpackaged senders.

mod package;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use serde::Serialize;
use serde_json::Value;
use tauri::Manager;
use windows::Foundation::Size;
use windows::Storage::Streams::{DataReader, RandomAccessStreamReference};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use super::activities::{self, Activity, BLUE};
use super::{Provider, now_ms, process};
use crate::hub::Hub;

pub const ID: &str = "notifications";
const ENABLED_KEY: &str = "module.notifications.enabled";
/// Seconds a new notification stays in the pill (set in the settings window).
const PILL_DURATION_KEY: &str = "module.notifications.pillDurationSec";
const DEFAULT_PILL_SECONDS: u64 = 3;
const MAX_PILL_SECONDS: u64 = 300;
const POLL: Duration = Duration::from_secs(1);
/// After sleep/resume many can arrive at once; only surface the newest few.
const MAX_BURST: usize = 3;
const MAX_HISTORY: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    /// Not registered yet: the island has no package identity.
    #[default]
    NoIdentity,
    /// Blocked in Windows Settings → Privacy → Notifications.
    Denied,
    Allowed,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub logo: Option<String>,
    pub title: String,
    pub body: Option<String>,
    pub received_at: u64,
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct State {
    access: Access,
    items: Vec<Item>,
    /// Last error of the "enable" action (Developer Mode off, …).
    error: Option<String>,
}

struct Ctx {
    hub: Arc<Hub>,
    state: Mutex<State>,
}

impl Ctx {
    fn publish(&self) {
        let state = self.state.lock().unwrap().clone();
        self.hub.publish(ID, &state);
    }
}

#[derive(Default)]
pub struct NotificationsProvider {
    ctx: Mutex<Option<Arc<Ctx>>>,
}

impl Provider for NotificationsProvider {
    fn id(&self) -> &'static str {
        ID
    }

    fn start(self: Arc<Self>, hub: Arc<Hub>) {
        let ctx = Arc::new(Ctx {
            hub,
            state: Mutex::default(),
        });
        *self.ctx.lock().unwrap() = Some(ctx.clone());
        ctx.publish();
        std::thread::spawn(move || {
            package::refresh_assets();
            run(ctx)
        });
    }

    fn action(&self, action: &str, payload: Value) -> Result<Value, String> {
        let ctx = self
            .ctx
            .lock()
            .unwrap()
            .clone()
            .ok_or("notifications not started")?;
        match action {
            "open" => {
                let id = payload.as_u64().unwrap_or_default() as u32;
                let item = {
                    let mut state = ctx.state.lock().unwrap();
                    let item = state.items.iter().find(|i| i.id == id).cloned();
                    state.items.retain(|i| i.id != id);
                    item
                };
                if let Some(item) = item {
                    open_target(&item.aumid, &item.app, &item.title, item.body.as_deref());
                    if let Some(a) = activities::handle() {
                        a.remove(&activity_id(id));
                    }
                }
            }
            "markRead" => {
                for item in &mut ctx.state.lock().unwrap().items {
                    item.read = true;
                }
            }
            "clear" => ctx.state.lock().unwrap().items.clear(),
            // Register the sparse package, then relaunch to pick up the identity.
            "enable" => match package::register(ctx.hub.app()) {
                Ok(()) => {
                    ctx.hub.app().restart();
                }
                Err(e) => {
                    log::warn!("notifications: package registration failed: {e}");
                    ctx.state.lock().unwrap().error = Some(e.clone());
                    ctx.publish();
                    return Err(e);
                }
            },
            "openPrivacy" => crate::settings::open_url("ms-settings:privacy-notifications"),
            "openDeveloper" => crate::settings::open_url("ms-settings:developers"),
            _ => return Err(format!("{ID}: unknown action '{action}'")),
        }
        ctx.publish();
        Ok(Value::Null)
    }
}

fn run(ctx: Arc<Ctx>) {
    let access = request_access();
    ctx.state.lock().unwrap().access = access;
    ctx.publish();
    if access != Access::Allowed {
        return;
    }
    let Ok(listener) = UserNotificationListener::Current() else {
        return;
    };

    // Don't replay what is already sitting in the Notification Center.
    let mut known: HashSet<u32> = toasts(&listener)
        .unwrap_or_default()
        .iter()
        .filter_map(|n| n.Id().ok())
        .collect();
    let mut logos: HashMap<String, Option<String>> = HashMap::new();

    loop {
        std::thread::sleep(POLL);
        if crate::window::is_paused(ctx.hub.app()) || !enabled(&ctx) {
            continue;
        }
        let Ok(current) = toasts(&listener) else {
            continue;
        };
        let present: HashSet<u32> = current.iter().filter_map(|n| n.Id().ok()).collect();

        let mut arrived: Vec<&UserNotification> = current
            .iter()
            .filter(|n| n.Id().is_ok_and(|id| !known.contains(&id)))
            .collect();
        arrived.sort_by_key(|n| n.CreationTime().map(|t| t.ticks()).unwrap_or(0));
        let skip = arrived.len().saturating_sub(MAX_BURST);
        for n in &arrived {
            if let Ok(id) = n.Id() {
                known.insert(id);
            }
        }
        for n in arrived.into_iter().skip(skip) {
            if let Some(item) = read_item(n, &mut logos) {
                show(&ctx, item);
            }
        }

        // Dismissed in the Notification Center (or by the app): drop it here too.
        let gone: Vec<u32> = known
            .iter()
            .copied()
            .filter(|id| !present.contains(id))
            .collect();
        if !gone.is_empty() {
            for id in &gone {
                known.remove(id);
                if let Some(a) = activities::handle() {
                    a.remove(&activity_id(*id));
                }
            }
            ctx.state
                .lock()
                .unwrap()
                .items
                .retain(|i| !gone.contains(&i.id));
            ctx.publish();
        }
    }
}

fn enabled(ctx: &Ctx) -> bool {
    ctx.hub
        .app()
        .state::<crate::settings::Settings>()
        .get(ENABLED_KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

fn request_access() -> Access {
    if !package::has_identity() {
        return Access::NoIdentity;
    }
    let status = UserNotificationListener::Current().and_then(|l| l.RequestAccessAsync()?.join());
    match status {
        Ok(s) if s == UserNotificationListenerAccessStatus::Allowed => Access::Allowed,
        Ok(_) => Access::Denied,
        Err(e) => {
            log::warn!("notifications: {e}");
            Access::Unavailable
        }
    }
}

fn toasts(listener: &UserNotificationListener) -> windows::core::Result<Vec<UserNotification>> {
    let list = listener
        .GetNotificationsAsync(NotificationKinds::Toast)?
        .join()?;
    (0..list.Size()?).map(|i| list.GetAt(i)).collect()
}

fn read_item(n: &UserNotification, logos: &mut HashMap<String, Option<String>>) -> Option<Item> {
    let id = n.Id().ok()?;
    // Some Win32 senders expose no AppInfo; show the text anyway.
    let (app, aumid, logo) = match n.AppInfo() {
        Ok(info) => {
            let aumid = info
                .AppUserModelId()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            let display = info.DisplayInfo().ok();
            let app = display
                .as_ref()
                .and_then(|d| d.DisplayName().ok())
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            let logo = logos
                .entry(app.clone())
                .or_insert_with(|| {
                    display
                        .and_then(|d| {
                            d.GetLogo(Size {
                                Width: 64.0,
                                Height: 64.0,
                            })
                            .ok()
                        })
                        .and_then(|r| read_image(&r))
                })
                .clone();
            (app, aumid, logo)
        }
        Err(_) => (String::new(), String::new(), None),
    };
    // The package keeps its old display name until it is re-registered.
    if ["Island for Windows", "Dynamic Island"]
        .iter()
        .any(|own| app.eq_ignore_ascii_case(own))
    {
        return None;
    }

    let texts: Vec<String> = n
        .Notification()
        .and_then(|n| n.Visual())
        .and_then(|v| v.GetBinding(&KnownNotificationBindings::ToastGeneric()?))
        .and_then(|b| b.GetTextElements())
        .map(|list| {
            (0..list.Size().unwrap_or(0))
                .filter_map(|i| list.GetAt(i).ok()?.Text().ok().map(|t| t.to_string_lossy()))
                .filter(|t| !t.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    if texts.is_empty() && app.is_empty() {
        return None;
    }
    let title = texts.first().cloned().unwrap_or_else(|| app.clone());
    let body = (texts.len() > 1).then(|| texts[1..].join(" · "));
    let (app, logo) = if let Some((fork_stem, fork_display)) =
        detect_vscode_fork(&aumid, &app, &title, body.as_deref().unwrap_or_default())
    {
        let fork_logo = logos
            .entry(fork_display.to_string())
            .or_insert_with(|| {
                fork_executable(fork_stem)
                    .and_then(|exe| process::app_icon(&exe))
                    .or_else(|| (fork_stem == "antigravity").then(antigravity_logo_data_url))
                    .or_else(|| logo.clone())
            })
            .clone();
        (fork_display.to_string(), fork_logo)
    } else {
        (app, logo)
    };
    Some(Item {
        id,
        app,
        aumid,
        logo,
        title,
        body,
        received_at: now_ms(),
        read: false,
    })
}

fn show(ctx: &Ctx, item: Item) {
    {
        let mut state = ctx.state.lock().unwrap();
        state.items.insert(0, item.clone());
        state.items.truncate(MAX_HISTORY);
    }
    ctx.publish();

    let Some(activities) = activities::handle() else {
        return;
    };
    let mut alert = Activity::alert(activity_id(item.id), "notification", pill_duration(ctx));
    alert.caption = (!item.app.is_empty()).then(|| item.app.clone());
    alert.title = item.title;
    alert.subtitle = item.body;
    alert.image = item.logo;
    alert.icon = Some("bell".into());
    alert.color = Some(BLUE.into());
    alert.priority = 60;
    alert.expand = true;
    // Clicking the alert opens the app/window that sent it (`activities/mod.rs` routes `source == "notification"` to `open_target`).
    alert.action = Some(format!("shell:AppsFolder\\{}", item.aumid));
    activities.upsert(alert);
}

fn activity_id(id: u32) -> String {
    format!("notification.{id}")
}

/// How long a notification alert holds the pill; the same setting the
/// frontend uses for the notifications module.
fn pill_duration(ctx: &Ctx) -> Duration {
    let secs = ctx
        .hub
        .app()
        .state::<crate::settings::Settings>()
        .get(PILL_DURATION_KEY)
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_PILL_SECONDS)
        .clamp(1, MAX_PILL_SECONDS);
    Duration::from_secs(secs)
}

/// Detects VS Code forks (Antigravity, Cursor, Windsurf) that emit Windows
/// toasts using VS Code's `AppUserModelId` (`Microsoft.VisualStudioCode` or
/// `{...}\Microsoft VS Code\Code.exe`).
fn detect_vscode_fork(
    aumid: &str,
    app: &str,
    title: &str,
    body: &str,
) -> Option<(&'static str, &'static str)> {
    let aumid_low = aumid.to_lowercase();
    let app_low = app.to_lowercase();
    let looks_like_vscode_or_fork = aumid_low.contains("visualstudiocode")
        || aumid_low.contains("vs code")
        || aumid_low.contains("vscode")
        || aumid_low.ends_with("code.exe")
        || app_low.contains("visual studio code")
        || matches!(app_low.as_str(), "antigravity" | "cursor" | "windsurf");
    if !looks_like_vscode_or_fork {
        return None;
    }
    let head = title
        .split(['—', '–', '-', '|', ':', '·'])
        .next()
        .unwrap_or(title)
        .trim()
        .to_lowercase();
    let combined = format!("{app_low} {head} {}", body.to_lowercase());
    for (stem, display) in [
        ("antigravity", "Antigravity"),
        ("cursor", "Cursor"),
        ("windsurf", "Windsurf"),
    ] {
        if app_low == stem || head.contains(stem) || combined.contains(&format!("{stem} ide")) {
            return Some((stem, display));
        }
    }
    None
}

fn antigravity_logo_data_url() -> String {
    const SVG: &[u8] = include_bytes!("../../../../src/assets/antigravity-icon.svg");
    format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(SVG)
    )
}

fn fork_executable(stem: &str) -> Option<std::path::PathBuf> {
    if stem == "antigravity" {
        let default = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
            .join("Programs")
            .join("Antigravity")
            .join("Antigravity.exe");
        if default.is_file() {
            return Some(default);
        }
    }
    process::find_exe(stem)
}

/// Brings the exact originating app window (e.g. Antigravity vs VS Code, matching
/// workspace/chat window) to the foreground, falling back to the app exe or `shell:AppsFolder`.
pub fn open_target(aumid: &str, app: &str, title: &str, body: Option<&str>) {
    let body_str = body.unwrap_or_default();
    let fork = detect_vscode_fork(aumid, app, title, body_str);
    if let Some(hwnd) = find_sender_window(aumid, app, title, body_str, fork.map(|(s, _)| s)) {
        activate_window(hwnd);
        return;
    }
    if let Some((fork_stem, _)) = fork {
        if let Some(exe) = fork_executable(fork_stem) {
            let _ = std::process::Command::new(exe).spawn();
        }
        // Never fall back to `shell:AppsFolder\<VSCode AUMID>` for a fork notification.
        return;
    }
    if !aumid.is_empty() {
        crate::settings::open_url(&format!("shell:AppsFolder\\{aumid}"));
    }
}

fn aumid_process_hint(aumid: &str) -> String {
    let low = aumid.to_lowercase();
    if low.contains("visualstudiocode") || low.contains("vs code") || low.contains("vscode") {
        return "code".into();
    }
    low.rsplit(['\\', '!'])
        .next()
        .unwrap_or(&low)
        .trim_end_matches(".exe")
        .to_string()
}

fn find_sender_window(
    aumid: &str,
    app: &str,
    title: &str,
    body: &str,
    fork_stem: Option<&'static str>,
) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowTextW,
        IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
    };
    use windows::core::BOOL;

    struct Query {
        own_pid: u32,
        aumid_hint: String,
        app_low: String,
        fork_stem: Option<&'static str>,
        title_parts: Vec<String>,
        via_phone_link: bool,
        best: Option<(i32, HWND)>,
    }

    let title_low = title.to_lowercase();
    let title_parts: Vec<String> = title_low
        .split(['—', '–', '-', '|', ':', '·'])
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 3)
        .collect();
    let mut query = Query {
        own_pid: std::process::id(),
        aumid_hint: aumid_process_hint(aumid),
        app_low: app.trim().to_lowercase(),
        fork_stem,
        title_parts,
        via_phone_link: body.to_lowercase().contains("via phone link"),
        best: None,
    };

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let q = unsafe { &mut *(lparam.0 as *mut Query) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                return true.into();
            }
            if !GetWindow(hwnd, GW_OWNER).unwrap_or_default().is_invalid() {
                return true.into();
            }
            if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
                return true.into();
            }
            let Some(pid) = process::window_pid(hwnd) else {
                return true.into();
            };
            if pid == q.own_pid {
                return true.into();
            }
            let mut buf = [0u16; 512];
            let len = GetWindowTextW(hwnd, &mut buf) as usize;
            if len == 0 {
                return true.into();
            }
            let win_title = String::from_utf16_lossy(&buf[..len]).to_lowercase();
            let (stem, desc) = match process::exe_path(pid) {
                Some(path) => (
                    process::exe_stem(&path),
                    process::app_name(&path).to_lowercase(),
                ),
                // Still allow title matching if the target app runs elevated (UIPI).
                None => (String::new(), String::new()),
            };

            if let Some(fork) = q.fork_stem {
                // Hard-reject VS Code (`Code.exe`) when the notification belongs to a fork.
                if stem == "code" || win_title.ends_with("visual studio code") {
                    return true.into();
                }
                let matches_fork = stem == fork
                    || desc.contains(fork)
                    || win_title.contains(&format!("{fork} ide"))
                    || win_title.ends_with(&format!("- {fork}"))
                    || win_title.contains(&format!("- {fork} -"));
                if !matches_fork {
                    return true.into();
                }
                let mut score = 40i32;
                for part in &q.title_parts {
                    if part != fork && win_title.contains(part.as_str()) {
                        score += 12;
                    }
                }
                if q.best.is_none_or(|(best, _)| score > best) {
                    q.best = Some((score, hwnd));
                }
                return true.into();
            }

            let head = q.title_parts.first().map(String::as_str).unwrap_or("");
            let mut score = 0i32;
            if !head.is_empty()
                && head.len() >= 4
                && (stem == head
                    || desc == head
                    || (stem.len() >= 4 && head.contains(&stem))
                    || (desc.len() >= 4 && head.contains(&desc)))
            {
                score += 30;
            }
            if !q.app_low.is_empty()
                && (desc == q.app_low
                    || stem == q.app_low
                    || (!desc.is_empty() && desc.contains(&q.app_low))
                    || (stem.len() >= 4 && q.app_low.contains(&stem))
                    || (q.app_low.len() >= 4 && win_title.ends_with(&q.app_low)))
            {
                score += 15;
            } else if !q.aumid_hint.is_empty()
                && (stem == q.aumid_hint
                    || (q.aumid_hint.len() >= 4 && stem.contains(&q.aumid_hint)))
            {
                score += 15;
            } else if q.via_phone_link
                && matches!(stem.as_str(), "phoneexperiencehost" | "yourphone")
            {
                score += 15;
            }

            if score > 0 {
                for part in &q.title_parts {
                    if win_title.contains(part.as_str()) {
                        score += 8;
                    }
                }
                if q.best.is_none_or(|(best, _)| score > best) {
                    q.best = Some((score, hwnd));
                }
            }
        }
        true.into()
    }

    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut query as *mut Query as isize));
    }
    query.best.and_then(|(s, h)| (s >= 15).then_some(h))
}

fn activate_window(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, SW_RESTORE,
        SetForegroundWindow, ShowWindow, SwitchToThisWindow,
    };
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let current = GetCurrentThreadId();
        let fg = GetForegroundWindow();
        let fg_thread = if fg.is_invalid() {
            0
        } else {
            GetWindowThreadProcessId(fg, None)
        };
        let attach = fg_thread != 0 && fg_thread != current;
        if attach {
            let _ = AttachThreadInput(current, fg_thread, true);
        }
        let _ = BringWindowToTop(hwnd);
        let ok = SetForegroundWindow(hwnd).as_bool();
        if attach {
            let _ = AttachThreadInput(current, fg_thread, false);
        }
        if !ok {
            SwitchToThisWindow(hwnd, true);
        }
    }
}

fn read_image(reference: &RandomAccessStreamReference) -> Option<String> {
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 2 * 1024 * 1024 {
        return None;
    }
    let mime = stream
        .ContentType()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    let mime = if mime.is_empty() {
        "image/png".to_string()
    } else {
        mime
    };
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&buf)
    ))
}
