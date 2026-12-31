//! Self-update from GitHub releases.
// `Pending` mutex only guards an Option; `block_on` runs on the dedicated updater thread.
#![allow(clippy::disallowed_methods)]
//!
//! The release workflow publishes a signed `latest.json` next to the
//! installers (endpoint and public key in `tauri.conf.json`). Installed builds
//! check it shortly after startup and install a newer version right away,
//! silently (`installMode: quiet`); the installer restarts the app when done.
//! Later checks, every few hours, only download it and offer it in the tray,
//! since installing on Windows closes the app mid-use.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

const FIRST_CHECK: Duration = Duration::from_secs(5);
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// A downloaded update waiting for the user: the update and its installer.
#[derive(Default)]
pub struct Pending(Mutex<Option<(Update, Vec<u8>)>>);

pub fn spawn(app: AppHandle) {
    if cfg!(debug_assertions) {
        return; // dev builds would "update" into the released app
    }
    if crate::portable::is_portable() {
        return; // the installer would land elsewhere; portable users re-download
    }
    if crate::store::IS_STORE {
        return; // the Microsoft Store updates it
    }
    app.manage(Pending::default());
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        // Runs on a dedicated background updater thread, never on the main UI thread.
        #[allow(clippy::disallowed_methods)]
        match tauri::async_runtime::block_on(check(&app)) {
            Ok(Some(_)) => install(&app),
            Ok(None) => {}
            Err(e) => log::warn!("update check failed: {e}"),
        }
        loop {
            std::thread::sleep(INTERVAL);
            // Runs on a dedicated background updater thread, never on the main UI thread.
            #[allow(clippy::disallowed_methods)]
            if let Err(e) = tauri::async_runtime::block_on(check(&app)) {
                log::warn!("update check failed: {e}");
            }
        }
    });
}

/// Look for a newer release and download it. Returns the version waiting to
/// be installed, if any.
async fn check(app: &AppHandle) -> tauri_plugin_updater::Result<Option<String>> {
    if let Some((update, _)) = &*app.state::<Pending>().0.lock().unwrap() {
        return Ok(Some(update.version.clone())); // already waiting on the user
    }
    let Some(update) = app.updater()?.check().await? else {
        return Ok(None);
    };
    let bytes = update.download(|_, _| {}, || {}).await?;
    let version = update.version.clone();
    *app.state::<Pending>().0.lock().unwrap() = Some((update, bytes));
    crate::tray::show_update(app, &version);
    let _ = app.emit("updater://available", &version);
    Ok(Some(version))
}

/// Manual check from the About page. Errors with `"portable"` on portable
/// builds, `"store"` on the Microsoft Store edition and `"dev"` on dev builds,
/// which never self-update.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    if crate::portable::is_portable() {
        return Err("portable".into());
    }
    if crate::store::IS_STORE {
        return Err("store".into());
    }
    if app.try_state::<Pending>().is_none() {
        return Err("dev".into());
    }
    check(&app).await.map_err(|e| {
        log::warn!("update check failed: {e}");
        e.to_string()
    })
}

/// Install the pending update from the About page.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || install(&app))
        .await
        .map_err(|e| e.to_string())
}

/// Return the pending update version if one has been downloaded and is ready to install.
#[tauri::command]
pub fn pending_update(app: AppHandle) -> Option<String> {
    app.try_state::<Pending>()?
        .0
        .lock()
        .unwrap()
        .as_ref()
        .map(|(u, _)| u.version.clone())
}

/// Install the downloaded update. On Windows the installer takes over and the
/// app exits; the installer starts it again when done.
pub fn install(app: &AppHandle) {
    let Some(pending) = app.try_state::<Pending>() else {
        return;
    };
    let Some((update, bytes)) = pending.0.lock().unwrap().take() else {
        return;
    };
    if let Err(e) = update.install(bytes) {
        log::error!("update install failed: {e}");
        return;
    }
    app.restart();
}
