// Windows Dynamic Island
// Copyright (C) 2026 HeyyCzer <contato@rafaelpereira.me> and contributors
// Original by HeyyCzer - https://github.com/HeyyCzer
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.
// Additional terms under GPLv3 section 7(b) apply: see the NOTICE file.

mod autostart;
mod dialog;
mod display;
mod file_drop;
mod glass;
mod hub;
mod i18n;
mod memory;
mod plugins;
mod portable;
mod providers;
mod screen;
mod settings;
mod sound;
mod store;
mod tray;
mod updater;
mod window;
mod workers;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::ShortcutState;

use hub::Hub;
use providers::Providers;

pub use providers::claude::statusline::BRIDGE_FLAG as STATUSLINE_BRIDGE_FLAG;
pub use providers::claude::statusline::run_bridge as run_statusline_bridge;

// `tauri::generate_context!()` expands to build-time code that triggers `JoinHandle::join` outside our control.
#[allow(clippy::disallowed_methods)]
pub fn run() {
    tauri::Builder::default()
        // Must be registered first. Launching the app again opens settings.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            let _ = settings::open(app);
        }))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    // See `providers/shortcuts.rs`.
                    if event.state() == ShortcutState::Pressed
                        && let Some(target) = providers::shortcuts::event_for(shortcut)
                    {
                        match target {
                            providers::shortcuts::ShortcutTarget::Event(event) => {
                                open_page(app, event)
                            }
                            providers::shortcuts::ShortcutTarget::Module(id) => {
                                open_module(app, &id)
                            }
                            providers::shortcuts::ShortcutTarget::Plugin { plugin, shortcut } => {
                                let _ = app.emit(
                                    "plugin://shortcut",
                                    serde_json::json!({ "plugin": plugin, "shortcut": shortcut }),
                                );
                            }
                        }
                    }
                })
                .build(),
        )
        .manage(window::HitState::default())
        .manage(window::DragState::default())
        .manage(i18n::Locale::default())
        // Plugins' files, for their sandboxed iframes (see `plugins/protocol.rs`).
        .register_asynchronous_uri_scheme_protocol(
            plugins::protocol::SCHEME,
            plugins::protocol::handle,
        )
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(settings::Settings::load(&handle));
            app.manage(plugins::Plugins::load(&handle));

            let hub = Arc::new(Hub::new(handle.clone()));
            let providers = providers::registry();
            for provider in &providers {
                provider.clone().start(hub.clone());
            }
            app.manage(hub);
            app.manage(Providers(providers));

            if let Some(win) = app.get_webview_window(window::ISLAND_LABEL) {
                window::make_overlay(&win);
                display::place(&win)?;
                win.set_ignore_cursor_events(true)?;
                let hide_from_capture = handle
                    .state::<settings::Settings>()
                    .get("island.hideFromCapture")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if hide_from_capture {
                    let _ = win.set_content_protected(true);
                }
                win.show()?;
                file_drop::hook(&handle, &win);
                #[cfg(windows)]
                plugins::frames::guard(&win);
            }
            memory::sync_island(&handle);
            glass::setup(&handle);
            workers::start_controller();
            window::spawn_hit_test(handle.clone());
            display::spawn_placement(handle.clone());

            tray::setup(&handle)?;
            tray::enable_autostart_on_first_run(&handle);
            updater::spawn(handle.clone());
            #[cfg(debug_assertions)]
            spawn_dev_server_guard(handle.clone());
            settings::open(&handle)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            providers::get_snapshot,
            providers::provider_action,
            window::set_hit_rects,
            glass::set_glass_shapes,
            glass::set_glass_level,
            glass::glass_supported,
            window::set_dragging,
            window::is_fullscreen_active,
            window::is_island_covered,
            window::focus_island,
            window::restore_focus,
            display::list_monitors,
            display::island_dock,
            settings::get_settings,
            settings::set_setting,
            settings::open_settings,
            settings::get_autostart,
            settings::set_autostart,
            settings::open_repo,
            settings::open_external,
            updater::check_update,
            updater::install_update,
            updater::pending_update,
            i18n::set_locale,
            plugins::plugins_list,
            plugins::plugin_sources,
            plugins::plugin_source_add,
            plugins::plugin_source_remove,
            plugins::plugin_catalog,
            plugins::plugin_install,
            plugins::plugin_uninstall,
            plugins::plugin_load_dev,
            plugins::plugin_pick_dev_folder,
            plugins::plugins_reload,
            plugins::api::plugin_fetch,
            plugins::api::plugin_storage,
            plugins::api::plugin_read_file,
            plugins::api::plugin_clipboard,
            plugins::api::plugin_open_url,
            plugins::api::plugin_can_read_provider,
            plugins::api::plugin_launch_app,
            plugins::api::plugin_app_running,
            plugins::api::plugin_media_control,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Brings the island forward on a page that takes the keyboard (`event` tells which).
fn open_page(app: &AppHandle, event: &str) {
    if tray::is_hidden(app) {
        return;
    }
    if let Some(win) = app.get_webview_window(window::ISLAND_LABEL) {
        window::allow_activation();
        let _ = win.set_focus();
    }
    let _ = app.emit(event, ());
}

fn open_module(app: &AppHandle, id: &str) {
    if tray::is_hidden(app) {
        return;
    }
    if let Some(win) = app.get_webview_window(window::ISLAND_LABEL) {
        window::allow_activation();
        let _ = win.set_focus();
    }
    let _ = app.emit("island://open-module", id);
}

/// In `bun run app:dev`, exits `dynamic-island.exe` automatically as soon as the
/// Vite dev server (`localhost:1420`) stops, so no background tray process is left behind.
#[cfg(debug_assertions)]
fn spawn_dev_server_guard(app: AppHandle) {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
    use std::time::Duration;

    fn dev_port_open() -> bool {
        let timeout = Duration::from_millis(400);
        let v4 = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 1420);
        let v6 = SocketAddr::new(Ipv6Addr::LOCALHOST.into(), 1420);
        TcpStream::connect_timeout(&v4, timeout).is_ok()
            || TcpStream::connect_timeout(&v6, timeout).is_ok()
    }

    std::thread::spawn(move || {
        if !dev_port_open() {
            return;
        }
        let mut misses = 0u8;
        loop {
            std::thread::sleep(Duration::from_millis(1000));
            if dev_port_open() {
                misses = 0;
            } else {
                misses += 1;
                if misses >= 2 {
                    app.exit(0);
                    std::thread::sleep(Duration::from_millis(400));
                    std::process::exit(0);
                }
            }
        }
    });
}
