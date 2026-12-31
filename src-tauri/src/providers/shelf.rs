//! The island's shelf: files and folders dropped on it, kept by reference
// Short in-memory locks for `paths`/`thumbs`; thumbnail I/O runs on `workers::JobKind::Io`.
#![allow(clippy::disallowed_methods)]
//! (nothing is copied) until you drag them somewhere else or remove them.
//! Persisted in the app data folder as `shelf.json`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::Manager;

use super::Provider;
use super::ask::image_media_type;
use crate::hub::Hub;

pub const ID: &str = "shelf";
/// Take an item off the shelf once it's dropped somewhere (`settings.ts`).
const REMOVE_ON_DRAG_KEY: &str = "shelf.removeOnDrag.label";
pub const MAX_ITEMS: usize = 100;
const MAX_THUMB_BYTES: u64 = 4_000_000;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    path: String,
    name: String,
    is_dir: bool,
    /// Lowercase extension, for the file icon.
    ext: String,
    /// Small pictures: the picture itself, as a data URL.
    thumb: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
struct State {
    items: Vec<Item>,
}

struct Ctx {
    hub: Arc<Hub>,
    file: PathBuf,
    thumb_dir: PathBuf,
    paths: Mutex<Vec<String>>,
    thumbs: Mutex<HashMap<String, Option<String>>>,
}

fn cache_thumbnail(path: &Path, thumb_dir: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_THUMB_BYTES {
        return None;
    }
    image_media_type(path)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "png".to_string());
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().as_bytes());
    let hash = format!("{:x}", hasher.finalize());
    let dst = thumb_dir.join(format!("{}.{ext}", &hash[..16]));
    if !dst.is_file() {
        let _ = std::fs::create_dir_all(thumb_dir);
        std::fs::copy(path, &dst).ok()?;
    }
    Some(dst.to_string_lossy().to_string())
}

impl Ctx {
    fn publish_items(&self, paths: &[String]) {
        let mut thumbs = self.thumbs.lock().unwrap();
        let items = paths
            .iter()
            .map(|p| {
                let path = Path::new(p);
                let thumb = thumbs.get(p).cloned().flatten();
                Item {
                    path: p.clone(),
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| p.clone()),
                    is_dir: path.is_dir(),
                    ext: path
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                        .unwrap_or_default(),
                    thumb,
                }
            })
            .collect();
        thumbs.retain(|k, _| paths.contains(k));
        drop(thumbs);
        self.hub.publish(ID, &State { items });
    }

    /// Drops entries whose file was deleted or moved, saves, publishes, and
    /// dispatches uncached thumbnails to the bounded IO worker pool.
    fn commit(self: &Arc<Self>) {
        let paths: Vec<String> = {
            let mut paths = self.paths.lock().unwrap();
            paths.retain(|p| Path::new(p).exists());
            paths.truncate(MAX_ITEMS);
            paths.clone()
        };
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string(&paths) {
            let _ = std::fs::write(&self.file, text);
        }

        let uncached: Vec<String> = {
            let thumbs = self.thumbs.lock().unwrap();
            paths
                .iter()
                .filter(|p| !thumbs.contains_key(*p) && image_media_type(Path::new(p)).is_some())
                .cloned()
                .collect()
        };

        self.publish_items(&paths);

        for p in uncached {
            let ctx = Arc::clone(self);
            let thumb_dir = self.thumb_dir.clone();
            crate::workers::dispatch(
                crate::workers::JobKind::Io,
                Some(format!("shelf-thumb:{p}")),
                move || {
                    let cached = cache_thumbnail(Path::new(&p), &thumb_dir);
                    ctx.thumbs.lock().unwrap().insert(p, cached);
                    let cur = ctx.paths.lock().unwrap().clone();
                    ctx.publish_items(&cur);
                },
            );
        }
    }
}

#[derive(Default)]
pub struct ShelfProvider {
    ctx: Mutex<Option<Arc<Ctx>>>,
}

impl Provider for ShelfProvider {
    fn id(&self) -> &'static str {
        ID
    }

    fn start(self: Arc<Self>, hub: Arc<Hub>) {
        let data_dir = hub
            .app()
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir());
        let file = data_dir.join("shelf.json");
        let thumb_dir = data_dir.join("shelf-thumbs");
        let paths = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
            .unwrap_or_default();
        let ctx = Arc::new(Ctx {
            hub,
            file,
            thumb_dir,
            paths: Mutex::new(paths),
            thumbs: Mutex::default(),
        });
        *self.ctx.lock().unwrap() = Some(ctx.clone());
        ctx.commit();
        // Notice files deleted or moved meanwhile.
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(10));
                let stale = ctx
                    .paths
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|p| !Path::new(p).exists());
                if stale {
                    ctx.commit();
                }
            }
        });
    }

    fn action(&self, action: &str, payload: Value) -> Result<Value, String> {
        let ctx = self
            .ctx
            .lock()
            .unwrap()
            .clone()
            .ok_or("shelf not started")?;
        match action {
            // Newest first; dropping something already there moves it to the front.
            "add" => {
                let new: Vec<String> =
                    serde_json::from_value(payload).map_err(|e| e.to_string())?;
                let mut paths = ctx.paths.lock().unwrap();
                for p in new.into_iter().rev() {
                    paths.retain(|q| !q.eq_ignore_ascii_case(&p));
                    paths.insert(0, p);
                }
            }
            "remove" => {
                let path = payload.as_str().unwrap_or_default();
                ctx.paths.lock().unwrap().retain(|p| p != path);
            }
            "clear" => ctx.paths.lock().unwrap().clear(),
            "open" => {
                if let Some(path) = known(&ctx, &payload) {
                    crate::settings::open_url(&path);
                }
                return Ok(Value::Null);
            }
            // Drag an item out to any app (Explorer, WhatsApp, an e-mail…).
            "drag" => {
                let path = known(&ctx, &payload).ok_or("not on the shelf")?;
                let after = ctx.clone();
                let dragged = path.clone();
                start_drag(ctx.hub.app(), vec![PathBuf::from(path)], move || {
                    let remove = after
                        .hub
                        .app()
                        .state::<crate::settings::Settings>()
                        .get(REMOVE_ON_DRAG_KEY)
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if remove {
                        after.paths.lock().unwrap().retain(|p| *p != dragged);
                        after.commit();
                    }
                });
                return Ok(Value::Null);
            }
            _ => return Err(format!("{ID}: unknown action '{action}'")),
        }
        ctx.commit();
        Ok(Value::Null)
    }
}

/// Only paths that are actually on the shelf can be opened or dragged.
fn known(ctx: &Ctx, payload: &Value) -> Option<String> {
    let path = payload.as_str()?;
    ctx.paths
        .lock()
        .unwrap()
        .iter()
        .find(|p| *p == path)
        .cloned()
}

/// OLE drag & drop has to run on the UI thread, while the mouse button is down.
/// Also used by the clipboard history. `on_dropped` runs once the files were
/// dropped somewhere (not when the drag is cancelled).
pub(crate) fn start_drag(
    app: &tauri::AppHandle,
    paths: Vec<PathBuf>,
    on_dropped: impl FnOnce() + Send + 'static,
) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(win) = handle.get_webview_window(crate::window::ISLAND_LABEL) else {
            return;
        };
        let image = match paths.as_slice() {
            [one] if image_media_type(one).is_some() => drag::Image::File(one.clone()),
            _ => drag::Image::Raw(vec![]),
        };
        let dropped = Arc::new(AtomicBool::new(false));
        let flag = dropped.clone();
        let result = crate::file_drop::outgoing(
            // On this thread the call applies right away (see `outgoing`).
            || {
                let _ = win.set_ignore_cursor_events(true);
            },
            || {
                drag::start_drag(
                    &win,
                    drag::DragItem::Files(paths),
                    image,
                    move |result, _| {
                        flag.store(
                            matches!(result, drag::DragResult::Dropped),
                            Ordering::Relaxed,
                        );
                    },
                    drag::Options::default(),
                )
            },
        );
        match result {
            Ok(()) if dropped.load(Ordering::Relaxed) => on_dropped(),
            Ok(()) => {}
            Err(e) => log::warn!("drag failed: {e}"),
        }
    });
}
