//! Mic & Webcam privacy dots.
// Short non-blocking `CAMERA_SENSORS` map lock updated by Media Foundation callback.
#![allow(clippy::disallowed_methods)]
//!
//! Live sources (used first):
//! - Microphone: active recording sessions on capture endpoints (Core Audio).
//! - Camera: streaming state reported by the Media Foundation sensor activity
//!   monitor (`MFCreateSensorActivityMonitor`, Windows 10 2004+), event-driven.
//!   State is tracked per camera and exited processes are dropped on read.
//!
//! These cover desktop apps, browsers and Store apps alike. The old
//! CapabilityAccessManager registry (`LastUsedTimeStop == 0`) stopped being
//! updated live on Windows 11 builds 26200 (Oct 2026 updates) / 26300, so it
//! is only kept as a fallback for older Windows builds.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tauri::Manager;

use super::Provider;
use crate::hub::Hub;
use crate::settings::Settings;

pub const ID: &str = "privacy";
const ENABLED_KEY: &str = "module.privacy.enabled";
const POLL: Duration = Duration::from_secs(2);

fn enabled(hub: &Hub) -> bool {
    hub.app()
        .state::<Settings>()
        .get(ENABLED_KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

#[cfg(windows)]
fn device_in_use(capability: &str) -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_ANY, RegCloseKey,
        RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    };
    use windows::core::{HSTRING, PWSTR};

    fn read_u64(hkey: HKEY, name: &str) -> Option<u64> {
        let mut val = 0u64;
        let mut size = std::mem::size_of::<u64>() as u32;
        unsafe {
            RegGetValueW(
                hkey,
                None,
                &HSTRING::from(name),
                RRF_RT_ANY,
                None,
                Some(&raw mut val as *mut _),
                Some(&mut size),
            )
        }
        .ok()
        .ok()?;
        Some(val)
    }

    fn key_active(hkey: HKEY) -> bool {
        let start = read_u64(hkey, "LastUsedTimeStart").unwrap_or(0);
        let stop = read_u64(hkey, "LastUsedTimeStop").unwrap_or(0);
        start > 0 && (stop == 0 || start > stop)
    }

    fn scan_subkeys(parent: HKEY, depth: u8) -> bool {
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let res = unsafe {
                RegEnumKeyExW(
                    parent,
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
            let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let mut sub_key = HKEY::default();
            if unsafe {
                RegOpenKeyExW(parent, &HSTRING::from(&sub_name), None, KEY_READ, &mut sub_key)
            }
            .is_ok()
            {
                let active = if sub_name.eq_ignore_ascii_case("NonPackaged") && depth == 0 {
                    scan_subkeys(sub_key, depth + 1)
                } else {
                    key_active(sub_key)
                };
                unsafe {
                    let _ = RegCloseKey(sub_key);
                }
                if active {
                    return true;
                }
            }
        }
        false
    }

    let path = format!(
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{capability}"
    );
    let hpath = HSTRING::from(path);
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut root = HKEY::default();
        if unsafe { RegOpenKeyExW(hive, &hpath, None, KEY_READ, &mut root) }.is_ok() {
            let active = scan_subkeys(root, 0);
            unsafe {
                let _ = RegCloseKey(root);
            }
            if active {
                return true;
            }
        }
    }
    false
}

#[cfg(not(windows))]
fn device_in_use(_capability: &str) -> bool {
    false
}

/// Live Windows signals: Core Audio recording sessions (microphone) and the
/// Media Foundation sensor activity monitor (camera).
#[cfg(windows)]
mod live {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};

    use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, STILL_ACTIVE};
    use windows::Win32::Media::Audio::{
        AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionManager2, IMMDeviceEnumerator,
        MMDeviceEnumerator, eCapture,
    };
    use windows::Win32::Media::MediaFoundation::{
        IMFSensorActivitiesReport, IMFSensorActivitiesReportCallback,
        IMFSensorActivitiesReportCallback_Impl, IMFSensorActivityMonitor, IMFSensorActivityReport,
        MFCreateSensorActivityMonitor, MFSTARTUP_FULL, MFStartup, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::core::{Ref, implement};

    /// Streaming process ids per camera, keyed by the sensor's symbolic link.
    ///
    /// A report can carry only the cameras whose activity just changed (on this
    /// machine one report listed the built-in camera and the next only the Phone
    /// Link virtual camera), and can occasionally carry no camera at all. So each
    /// report updates only the cameras it mentions instead of replacing the whole
    /// snapshot, which would let an unrelated report clear a streaming camera.
    static CAMERA_SENSORS: LazyLock<Mutex<HashMap<String, Vec<u32>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    fn sensor_key(device: &IMFSensorActivityReport, index: u32) -> Option<String> {
        fn read(
            call: impl FnOnce(&mut [u16], *mut u32) -> windows::core::Result<()>,
        ) -> Option<String> {
            let mut buf = [0u16; 512];
            let mut written = 0u32;
            call(&mut buf, &mut written).ok()?;
            let len = (written as usize).min(buf.len());
            let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
            (end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
        }
        match read(|buf, n| unsafe { device.GetSymbolicLink(buf, n) }) {
            Some(link) => Some(link),
            None => match read(|buf, n| unsafe { device.GetFriendlyName(buf, n) }) {
                Some(name) => Some(name),
                None => (index < 64).then(|| format!("#{index}")),
            },
        }
    }

    fn process_alive(pid: u32) -> bool {
        unsafe {
            match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                Ok(handle) => {
                    let mut code = 0u32;
                    let ok = GetExitCodeProcess(handle, &mut code).is_ok();
                    let _ = CloseHandle(handle);
                    ok && code == STILL_ACTIVE.0 as u32
                }
                // Access denied means the process exists but is protected; any
                // other error (typically invalid parameter) means it is gone.
                Err(_) => GetLastError() != ERROR_INVALID_PARAMETER,
            }
        }
    }

    #[implement(IMFSensorActivitiesReportCallback)]
    struct CameraCallback;

    impl IMFSensorActivitiesReportCallback_Impl for CameraCallback_Impl {
        fn OnActivitiesReport(
            &self,
            sensoractivitiesreport: Ref<IMFSensorActivitiesReport>,
        ) -> windows::core::Result<()> {
            if let Some(report) = sensoractivitiesreport.as_ref() {
                unsafe {
                    let Ok(devices) = report.GetCount() else {
                        return Ok(());
                    };
                    let mut updates: Vec<(String, Vec<u32>)> = Vec::new();
                    for d in 0..devices {
                        let Ok(device) = report.GetActivityReport(d) else {
                            continue;
                        };
                        let Ok(processes) = device.GetProcessCount() else {
                            continue;
                        };
                        let mut streaming = Vec::new();
                        let mut complete = true;
                        for p in 0..processes {
                            let Ok(process) = device.GetProcessActivity(p) else {
                                complete = false;
                                continue;
                            };
                            match process.GetStreamingState() {
                                Ok(state) if state.as_bool() => match process.GetProcessId() {
                                    Ok(pid) => streaming.push(pid),
                                    Err(_) => complete = false,
                                },
                                Ok(_) => {}
                                Err(_) => complete = false,
                            }
                        }
                        // Don't clear a camera's state from a report we could not read fully.
                        if complete {
                            if let Some(key) = sensor_key(&device, d) {
                                updates.push((key, streaming));
                            }
                        }
                    }
                    // An empty report (no cameras mentioned) changes nothing.
                    if !updates.is_empty() {
                        let mut sensors = CAMERA_SENSORS.lock().unwrap_or_else(|e| e.into_inner());
                        for (key, pids) in updates {
                            if pids.is_empty() {
                                sensors.remove(&key);
                            } else {
                                sensors.insert(key, pids);
                            }
                        }
                    }
                }
            }
            Ok(())
        }
    }

    /// Holds the Media Foundation monitor alive for the provider thread. The
    /// callback updates `CAMERA_SENSORS`; nothing is polled.
    pub struct CameraMonitor {
        _callback: IMFSensorActivitiesReportCallback,
        _monitor: IMFSensorActivityMonitor,
    }

    impl CameraMonitor {
        pub fn start() -> Option<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                    log::warn!("privacy: MFStartup failed: {e}");
                    return None;
                }
                let callback: IMFSensorActivitiesReportCallback = CameraCallback.into();
                let monitor = match MFCreateSensorActivityMonitor(&callback) {
                    Ok(m) => m,
                    Err(e) => {
                        log::warn!("privacy: sensor activity monitor unavailable: {e}");
                        return None;
                    }
                };
                if let Err(e) = monitor.Start() {
                    log::warn!("privacy: camera monitor start failed: {e}");
                    return None;
                }
                Some(Self {
                    _callback: callback,
                    _monitor: monitor,
                })
            }
        }

        pub fn active(&self) -> bool {
            let mut sensors = CAMERA_SENSORS.lock().unwrap_or_else(|e| e.into_inner());
            // An app killed mid-stream never sends a stop report: drop processes
            // that have exited so the dot cannot stay on forever.
            sensors.retain(|_, pids| {
                pids.retain(|&pid| process_alive(pid));
                !pids.is_empty()
            });
            !sensors.is_empty()
        }
    }

    /// True when any app (desktop, browser or Store) has an active recording
    /// session on an active capture endpoint. `None` when Core Audio can't be
    /// read, so the caller can fall back to the registry.
    pub fn mic_active() -> Option<bool> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let devices = enumerator
                .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
                .ok()?;
            let device_count = devices.GetCount().ok()?;
            for d in 0..device_count {
                let Ok(device) = devices.Item(d) else {
                    continue;
                };
                let Ok(manager) =
                    device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                else {
                    continue;
                };
                let Ok(sessions) = manager.GetSessionEnumerator() else {
                    continue;
                };
                let Ok(count) = sessions.GetCount() else {
                    continue;
                };
                for i in 0..count {
                    let Ok(session) = sessions.GetSession(i) else {
                        continue;
                    };
                    if session
                        .GetState()
                        .is_ok_and(|state| state == AudioSessionStateActive)
                    {
                        return Some(true);
                    }
                }
            }
            Some(false)
        }
    }
}

struct Detector {
    #[cfg(windows)]
    camera: Option<live::CameraMonitor>,
}

impl Detector {
    fn new() -> Self {
        #[cfg(windows)]
        {
            Self {
                camera: live::CameraMonitor::start(),
            }
        }
        #[cfg(not(windows))]
        {
            Self {}
        }
    }

    fn mic(&self) -> bool {
        #[cfg(windows)]
        {
            live::mic_active().unwrap_or_else(|| device_in_use("microphone"))
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn camera(&self) -> bool {
        #[cfg(windows)]
        {
            match &self.camera {
                Some(monitor) => monitor.active(),
                None => device_in_use("webcam"),
            }
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

#[derive(Default)]
pub struct PrivacyProvider;

impl Provider for PrivacyProvider {
    fn id(&self) -> &'static str {
        ID
    }

    fn start(self: Arc<Self>, hub: Arc<Hub>) {
        std::thread::spawn(move || {
            let detector = Detector::new();
            let mut last: Option<(bool, bool, bool)> = None;
            loop {
                if !crate::window::is_paused(hub.app()) {
                    let is_enabled = enabled(&hub);
                    let state = if is_enabled {
                        (true, detector.mic(), detector.camera())
                    } else {
                        (false, false, false)
                    };
                    if last != Some(state) {
                        last = Some(state);
                        hub.publish(
                            ID,
                            json!({
                                "enabled": state.0,
                                "mic": state.1,
                                "camera": state.2,
                            }),
                        );
                    }
                }
                std::thread::sleep(POLL);
            }
        });
    }
}
