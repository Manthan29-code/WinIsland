//! Files dragged in from other apps (Explorer…) onto the island.
// Short in-memory `HOOKED`/`hover` locks; OLE drag callbacks run on the UI thread.
#![allow(clippy::disallowed_methods)]
//!
//! wry has a drop handler, but it only hooks the webview's child windows that
//! exist when the webview is created. The island starts hidden and WebView2
//! creates (and replaces) its windows later, so OLE found no target there and
//! showed the "no" cursor. This one is registered on the island window and
//! every child it has right now, each time a drag comes near (`window.rs`).
//!
//! The frontend gets `island://file-drop` events (see `useFileDrop.ts`).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;
use tauri::{AppHandle, WebviewWindow};

pub const EVENT: &str = "island://file-drop";

/// The island itself is dragging files out (shelf, clipboard history). Its own
/// drop target must ignore that drag: taking it for files coming in opened the
/// drop zone mid-drag and the drop elsewhere was often lost.
static OUTGOING: AtomicBool = AtomicBool::new(false);

/// Runs a drag that starts on the island; it blocks until the drop.
///
/// `pass_through` runs first, on the drag's thread: it must make the island's
/// window click-through. The window is a mostly transparent strip across the
/// top of the screen, and the hit-test loop's own click-through calls queue
/// for this thread, which `DoDragDrop` holds until the drop. Left alone, the
/// strip kept the cursor and refused the drag (the "no" cursor over whatever
/// was below the island). The hit-test loop restores it after the drag.
pub fn outgoing<R>(pass_through: impl FnOnce(), drag: impl FnOnce() -> R) -> R {
    OUTGOING.store(true, Ordering::Relaxed);
    pass_through();
    let result = drag();
    OUTGOING.store(false, Ordering::Relaxed);
    result
}

/// The island is dragging files out right now.
pub fn is_outgoing() -> bool {
    OUTGOING.load(Ordering::Relaxed)
}

/// Whether a drag the drop target sees should be taken as files coming in.
fn incoming(has_files: bool) -> bool {
    has_files && !OUTGOING.load(Ordering::Relaxed)
}

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum DropEvent {
    Enter { x: f64, y: f64 },
    Hover { x: f64, y: f64 },
    Leave,
    Drop { paths: Vec<String>, x: f64, y: f64 },
}

/// Sent when the cursor position isn't available: the frontend treats it as
/// outside every box and falls back to the Shelf.
#[cfg_attr(not(windows), allow(dead_code))]
const UNKNOWN_POINT: (f64, f64) = (-1.0, -1.0);

/// Maps OLE's screen physical `POINTL` to island CSS pixels, the same
/// window-relative space as `getBoundingClientRect()` in the frontend.
#[cfg_attr(not(windows), allow(dead_code))]
fn point_to_css(cursor: (i32, i32), origin: (i32, i32), scale: f64) -> (f64, f64) {
    (
        (cursor.0 as f64 - origin.0 as f64) / scale,
        (cursor.1 as f64 - origin.1 as f64) / scale,
    )
}

/// (Re)registers the drop target on any unhooked window/child. Must run on the window's thread.
#[cfg(windows)]
pub fn hook(app: &AppHandle, win: &WebviewWindow) {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::Ole::{IDropTarget, RegisterDragDrop, RevokeDragDrop};
    use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, IsWindow};
    use windows::core::BOOL;

    static HOOKED: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
    let hooked = HOOKED.get_or_init(|| Mutex::new(HashSet::new()));

    let Ok(hwnd) = win.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd.0);

    let mut targets = vec![hwnd];
    unsafe extern "system" fn collect(h: HWND, lparam: LPARAM) -> BOOL {
        let list = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
        list.push(h);
        true.into()
    }
    let _ = unsafe {
        EnumChildWindows(
            Some(hwnd),
            Some(collect),
            LPARAM(&mut targets as *mut _ as isize),
        )
    };

    let mut guard = hooked.lock().unwrap();
    guard.retain(|&raw| unsafe { IsWindow(Some(HWND(raw as *mut _))).as_bool() });
    let pending: Vec<HWND> = targets
        .into_iter()
        .filter(|h| !guard.contains(&(h.0 as isize)))
        .collect();
    if pending.is_empty() {
        return;
    }

    let target: IDropTarget = imp::Target::new(app.clone(), win.clone()).into();
    for h in pending {
        unsafe {
            // Replaces wry's (or WebView2's own) target; fails quietly on windows
            // of another process.
            let _ = RevokeDragDrop(h);
            let _ = RegisterDragDrop(h, &target);
        }
        guard.insert(h.0 as isize);
    }
}

#[cfg(not(windows))]
pub fn hook(_: &AppHandle, _: &WebviewWindow) {}

#[cfg(windows)]
mod imp {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
    use windows::Win32::Foundation::POINTL;
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::{
        CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
        ReleaseStgMedium,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    use windows::core::{Ref, implement};

    use super::{DropEvent, EVENT, UNKNOWN_POINT, incoming, point_to_css};

    /// A hover is emitted once the cursor has moved this far (CSS px)…
    const HOVER_MIN_PX: f64 = 2.0;
    /// …or this long has passed since the last one (ms).
    const HOVER_MIN_MS: u128 = 30;

    struct LastHover {
        x: f64,
        y: f64,
        at: Instant,
    }

    #[implement(IDropTarget)]
    pub struct Target {
        app: AppHandle,
        win: WebviewWindow,
        /// The dragged thing holds files (text, links… aren't taken).
        files: AtomicBool,
        /// Last sent cursor point, for throttling `Hover` events.
        hover: Mutex<Option<LastHover>>,
    }

    impl Target {
        pub fn new(app: AppHandle, win: WebviewWindow) -> Self {
            Self {
                app,
                win,
                files: AtomicBool::new(false),
                hover: Mutex::new(None),
            }
        }

        fn emit(&self, event: DropEvent) {
            let _ = self.app.emit(EVENT, event);
        }

        /// Cursor in island CSS pixels, or [`UNKNOWN_POINT`] if it can't be
        /// computed (the frontend falls back to the Shelf).
        fn point(&self, pt: &POINTL) -> (f64, f64) {
            let Ok(origin) = self.win.outer_position() else {
                return UNKNOWN_POINT;
            };
            let scale = {
                let hit = self.app.state::<crate::window::HitState>();
                let hit = hit.0.lock().unwrap();
                if hit.scale > 0.0 {
                    hit.scale
                } else {
                    crate::window::css_to_physical_scale(&self.win, hit.viewport_width)
                        .or_else(|| self.win.scale_factor().ok())
                        .unwrap_or(1.0)
                }
            };
            if scale <= 0.0 || scale.is_nan() {
                return UNKNOWN_POINT;
            }
            point_to_css((pt.x, pt.y), (origin.x, origin.y), scale)
        }

        fn remember_hover(&self, x: f64, y: f64) {
            *self.hover.lock().unwrap() = Some(LastHover {
                x,
                y,
                at: Instant::now(),
            });
        }

        fn clear_hover(&self) {
            *self.hover.lock().unwrap() = None;
        }

        /// Emits `Hover` if the cursor moved enough or enough time passed.
        fn hover(&self, pt: &POINTL) {
            let (x, y) = self.point(pt);
            let now = Instant::now();
            let mut last = self.hover.lock().unwrap();
            let due = match &*last {
                Some(prev) => {
                    (x - prev.x).hypot(y - prev.y) >= HOVER_MIN_PX
                        || now.duration_since(prev.at).as_millis() >= HOVER_MIN_MS
                }
                None => true,
            };
            if due {
                *last = Some(LastHover { x, y, at: now });
                drop(last);
                self.emit(DropEvent::Hover { x, y });
            }
        }
    }

    /// Paths in the data object, if it carries files.
    fn paths(data: Ref<IDataObject>) -> Option<Vec<String>> {
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let data = data.as_ref()?;
        let mut medium = unsafe { data.GetData(&format) }.ok()?;
        let hdrop = HDROP(unsafe { medium.u.hGlobal.0 });
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
        let paths = (0..count)
            .map(|i| {
                let len = unsafe { DragQueryFileW(hdrop, i, None) } as usize;
                let mut buf = vec![0u16; len + 1];
                unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
                OsString::from_wide(&buf[..len])
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        unsafe { ReleaseStgMedium(&mut medium) };
        Some(paths)
    }

    impl IDropTarget_Impl for Target_Impl {
        fn DragEnter(
            &self,
            data: Ref<IDataObject>,
            _keys: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> windows::core::Result<()> {
            crate::window::set_main_phase(3);
            let files = incoming(paths(data).is_some_and(|p| !p.is_empty()));
            self.files.store(files, Ordering::Relaxed);
            if files {
                let (x, y) = self.point(pt);
                self.remember_hover(x, y);
                self.emit(DropEvent::Enter { x, y });
            } else {
                self.clear_hover();
            }
            // Copy: the source keeps its files (the shelf only keeps a reference).
            unsafe {
                *effect = if files {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                }
            };
            crate::window::set_main_phase(0);
            Ok(())
        }

        fn DragOver(
            &self,
            _keys: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> windows::core::Result<()> {
            crate::window::set_main_phase(4);
            let files = self.files.load(Ordering::Relaxed);
            if files {
                self.hover(pt);
            }
            unsafe {
                *effect = if files {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                }
            };
            crate::window::set_main_phase(0);
            Ok(())
        }

        fn DragLeave(&self) -> windows::core::Result<()> {
            crate::window::set_main_phase(5);
            self.clear_hover();
            if self.files.swap(false, Ordering::Relaxed) {
                self.emit(DropEvent::Leave);
            }
            crate::window::set_main_phase(0);
            Ok(())
        }

        fn Drop(
            &self,
            data: Ref<IDataObject>,
            _keys: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> windows::core::Result<()> {
            crate::window::set_main_phase(6);
            self.clear_hover();
            if !self.files.swap(false, Ordering::Relaxed) {
                unsafe { *effect = DROPEFFECT_NONE };
                crate::window::set_main_phase(0);
                return Ok(());
            }
            let (x, y) = self.point(pt);
            match paths(data) {
                Some(paths) if !paths.is_empty() => {
                    self.emit(DropEvent::Drop { paths, x, y });
                    unsafe { *effect = DROPEFFECT_COPY };
                }
                _ => {
                    self.emit(DropEvent::Leave);
                    unsafe { *effect = DROPEFFECT_NONE };
                }
            }
            crate::window::set_main_phase(0);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_drag_is_not_taken_as_incoming() {
        assert!(incoming(true));
        assert!(!incoming(false));
        outgoing(
            || {},
            || {
                assert!(
                    !incoming(true),
                    "a drag out of the island must not open its drop zone"
                );
            },
        );
        assert!(incoming(true));
    }

    #[test]
    fn cursor_position_maps_to_island_css_pixels() {
        // 100% scaling, window at (100, 20): cursor 250 px right and 90 px down.
        assert_eq!(point_to_css((350, 110), (100, 20), 1.0), (250.0, 90.0));
        // 150% scaling: physical offsets shrink by 1.5.
        assert_eq!(point_to_css((400, 170), (100, 20), 1.5), (200.0, 100.0));
        // 125% scaling with a non-zero monitor origin, not on whole pixels.
        let (x, y) = point_to_css((1920 + 187, 47), (1920, 0), 1.25);
        assert!((x - 149.6).abs() < 1e-9, "x was {x}");
        assert!((y - 37.6).abs() < 1e-9, "y was {y}");
    }

    /// Regression: without this the island's transparent strip caught the
    /// drag and the desktop below it showed the "no" cursor.
    #[test]
    fn own_drag_passes_through_the_window_first() {
        let steps = std::cell::RefCell::new(Vec::new());
        outgoing(
            || steps.borrow_mut().push(("pass through", is_outgoing())),
            || steps.borrow_mut().push(("drag", is_outgoing())),
        );
        assert_eq!(
            steps.into_inner(),
            [("pass through", true), ("drag", true)],
            "the window must let the cursor through before the drag starts"
        );
        assert!(!is_outgoing());
    }
}
