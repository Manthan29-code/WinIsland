//! Microsoft Store edition (`--features store`). It's a separate app from the
//! GitHub build, so both can be installed side by side. Differences:
//! - the Store updates it: no self-update;
//! - the MSIX gives it a package identity: no sparse package for notifications;
//! - startup goes through the package's `StartupTask` (`autostart.rs`);
//! - its install folder changes on every update, so commands written outside
//!   the app (the Claude statusline) run it through its execution alias.

use std::path::PathBuf;

pub const IS_STORE: bool = cfg!(feature = "store");

/// App execution alias provided by the Store package.
const ALIAS: &str = "island-for-windows.exe";
/// Startup task ID provided by the Store package.
// Only `autostart.rs`'s Store implementation reads it.
#[cfg_attr(not(feature = "store"), allow(dead_code))]
pub const STARTUP_TASK_ID: &str = "IslandStartup";

/// Path other programs should use to start this exe: the current exe, or in
/// the Store edition its execution alias, which survives updates.
pub fn launch_path() -> std::io::Result<PathBuf> {
    if !IS_STORE {
        return std::env::current_exe();
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "LOCALAPPDATA not set"))?;
    Ok(PathBuf::from(local)
        .join("Microsoft")
        .join("WindowsApps")
        .join(ALIAS))
}
