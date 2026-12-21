//! Reads completed downloads from Chromium browser history databases
//! (Edge, Chrome, Brave), so downloads saved outside the Downloads folder
//! still show up in the island.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags, params};
use url::Url;

const WEBKIT_EPOCH_OFFSET_SECS: i64 = 11_644_473_600;
const HISTORY_FILE: &str = "History";
const MAX_ROWS: i64 = 100;

const BROWSERS: [(&str, &str, &str); 3] = [
    ("msedge", "Microsoft Edge", r"Microsoft\Edge\User Data"),
    ("chrome", "Google Chrome", r"Google\Chrome\User Data"),
    ("brave", "Brave", r"BraveSoftware\Brave-Browser\User Data"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BrowserDownload {
    pub path: PathBuf,
    pub browser_key: &'static str,
    pub browser_name: &'static str,
    pub downloaded_at: u64,
    pub received_bytes: u64,
}

fn webkit_us_to_unix_ms(us: i64) -> u64 {
    let ms = us / 1000 - WEBKIT_EPOCH_OFFSET_SECS * 1000;
    ms.max(0) as u64
}

fn unix_ms_to_webkit_us(ms: u64) -> i64 {
    let ms = i64::try_from(ms).unwrap_or(i64::MAX);
    ms.saturating_add(WEBKIT_EPOCH_OFFSET_SECS.saturating_mul(1000))
        .saturating_mul(1000)
}

fn history_files() -> Vec<(PathBuf, &'static str, &'static str)> {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return Vec::new();
    };
    let local = PathBuf::from(local);
    let mut files = Vec::new();
    for (key, name, rel) in BROWSERS {
        let root = local.join(rel);
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let history = entry.path().join(HISTORY_FILE);
            if history.is_file() {
                files.push((history, key, name));
            }
        }
    }
    files
}

fn resolve_existing(current: &str, target: &str) -> Option<PathBuf> {
    for candidate in [current, target] {
        if candidate.is_empty() {
            continue;
        }
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn query_history(
    conn: &Connection,
    browser_key: &'static str,
    browser_name: &'static str,
    since_ms: u64,
) -> rusqlite::Result<Vec<BrowserDownload>> {
    let since_us = unix_ms_to_webkit_us(since_ms);
    let sql = format!(
        "SELECT
            id,
            current_path,
            target_path,
            start_time,
            end_time,
            received_bytes,
            total_bytes
        FROM downloads
        WHERE state = 1
          AND (
                end_time >= ?1
                OR (end_time = 0 AND start_time >= ?1)
              )
        ORDER BY id DESC
        LIMIT {MAX_ROWS}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![since_us], |row| {
        let current_path: String = row.get(1)?;
        let target_path: String = row.get(2)?;
        let start_time: i64 = row.get(3)?;
        let end_time: i64 = row.get(4)?;
        let received_bytes: i64 = row.get(5)?;
        let _total_bytes: i64 = row.get(6)?;
        Ok((
            current_path,
            target_path,
            start_time,
            end_time,
            received_bytes,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let Ok((current_path, target_path, start_time, end_time, received_bytes)) = row else {
            continue;
        };
        let Some(path) = resolve_existing(&current_path, &target_path) else {
            continue;
        };
        let stamp = if end_time > 0 { end_time } else { start_time };
        out.push(BrowserDownload {
            path,
            browser_key,
            browser_name,
            downloaded_at: webkit_us_to_unix_ms(stamp),
            received_bytes: received_bytes.max(0) as u64,
        });
    }
    Ok(out)
}

static COPY_COUNTER: AtomicU64 = AtomicU64::new(0);

fn copy_to_temp(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let name = path.file_name()?;
    let dir = std::env::temp_dir().join(format!(
        "winisland-history-{}-{}",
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
    for suffix in ["-journal", "-wal", "-shm"] {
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

fn read_immutable(
    path: &Path,
    browser_key: &'static str,
    browser_name: &'static str,
    since_ms: u64,
) -> Option<Vec<BrowserDownload>> {
    let mut url = Url::from_file_path(path).ok()?;
    url.set_query(Some("immutable=1"));
    let conn = Connection::open_with_flags(
        url.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    query_history(&conn, browser_key, browser_name, since_ms).ok()
}

fn read_history(
    path: &Path,
    browser_key: &'static str,
    browser_name: &'static str,
    since_ms: u64,
) -> Vec<BrowserDownload> {
    if let Some(rows) = read_immutable(path, browser_key, browser_name, since_ms) {
        return rows;
    }
    let Some((dir, copy)) = copy_to_temp(path) else {
        return Vec::new();
    };
    // Read-write so SQLite can roll back a hot journal copied alongside it.
    let rows = Connection::open(&copy)
        .ok()
        .and_then(|conn| query_history(&conn, browser_key, browser_name, since_ms).ok())
        .unwrap_or_default();
    let _ = std::fs::remove_dir_all(dir);
    rows
}

type FileStamp = Option<(SystemTime, u64)>;

fn file_stamp(path: &Path) -> FileStamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Polls browser history databases. Unchanged files are skipped unless
/// `force` is set; callers can force a periodic full scan as a fallback.
/// Each completed row is returned only once, so removed/cleared items are not
/// re-imported on later polls.
#[derive(Default)]
pub(super) struct Watcher {
    stamps: HashMap<PathBuf, FileStamp>,
    seen: HashSet<(PathBuf, u64)>,
}

impl Watcher {
    pub(super) fn poll(&mut self, since_ms: u64, force: bool) -> Vec<BrowserDownload> {
        let mut current = HashSet::new();
        let mut out = Vec::new();
        for (path, key, name) in history_files() {
            current.insert(path.clone());
            let stamp = file_stamp(&path);
            let changed = force || self.stamps.get(&path).copied() != Some(stamp);
            self.stamps.insert(path.clone(), stamp);
            if changed {
                for row in read_history(&path, key, name, since_ms) {
                    if self.seen.insert((row.path.clone(), row.downloaded_at)) {
                        out.push(row);
                    }
                }
            }
        }
        self.stamps.retain(|path, _| current.contains(path));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW_MS: u64 = 1_800_000_000_000;
    const DAY_MS: u64 = 24 * 60 * 60 * 1000;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "winisland-downloads-test-{tag}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE downloads (
                id INTEGER PRIMARY KEY,
                current_path LONGVARCHAR NOT NULL,
                target_path LONGVARCHAR NOT NULL,
                start_time INTEGER NOT NULL,
                received_bytes INTEGER NOT NULL,
                total_bytes INTEGER NOT NULL,
                state INTEGER NOT NULL,
                end_time INTEGER NOT NULL
            );",
        )
        .unwrap();
        conn
    }

    fn insert_download(
        conn: &Connection,
        id: i64,
        current_path: &str,
        target_path: &str,
        state: i64,
        started_ms: u64,
        ended_ms: u64,
        received_bytes: i64,
    ) {
        conn.execute(
            "INSERT INTO downloads (
                id, current_path, target_path, state, start_time, end_time,
                received_bytes, total_bytes
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                id,
                current_path,
                target_path,
                state,
                unix_ms_to_webkit_us(started_ms),
                unix_ms_to_webkit_us(ended_ms),
                received_bytes
            ],
        )
        .unwrap();
    }

    fn temp_file(dir: &TempDir, rel: &str) -> String {
        let path = dir.path().join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, b"data").unwrap();
        path.to_string_lossy().to_string()
    }

    #[test]
    fn converts_webkit_microseconds_to_unix_ms() {
        assert_eq!(
            webkit_us_to_unix_ms(13_442_123_619_515_968),
            1_797_650_019_515
        );
        assert_eq!(webkit_us_to_unix_ms(0), 0);
    }

    #[test]
    fn filters_completed_downloads_within_retention() {
        let dir = TempDir::new("filter");
        let completed = temp_file(&dir, "done.zip");
        let canceled = temp_file(&dir, "canceled.zip");
        let in_progress = temp_file(&dir, "partial.zip");
        let old = temp_file(&dir, "old.zip");
        let conn = test_db();
        let since = NOW_MS - DAY_MS;

        insert_download(
            &conn,
            4,
            &completed,
            &completed,
            1,
            NOW_MS - 3000,
            NOW_MS - 1000,
            1234,
        );
        insert_download(
            &conn,
            3,
            &canceled,
            &canceled,
            2,
            NOW_MS - 3000,
            NOW_MS - 1000,
            1234,
        );
        insert_download(
            &conn,
            2,
            &in_progress,
            &in_progress,
            0,
            NOW_MS - 3000,
            0,
            512,
        );
        insert_download(
            &conn,
            1,
            &old,
            &old,
            1,
            NOW_MS - DAY_MS - 3000,
            NOW_MS - DAY_MS - 1000,
            1234,
        );

        let rows = query_history(&conn, "msedge", "Microsoft Edge", since).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, PathBuf::from(&completed));
        assert_eq!(rows[0].browser_key, "msedge");
        assert_eq!(rows[0].browser_name, "Microsoft Edge");
        assert_eq!(rows[0].downloaded_at, NOW_MS - 1000);
        assert_eq!(rows[0].received_bytes, 1234);
    }

    #[test]
    fn includes_download_saved_outside_downloads_folder() {
        let dir = TempDir::new("pictures");
        let image = temp_file(&dir, r"Pictures\image.webp");
        let conn = test_db();
        let since = NOW_MS - DAY_MS;
        insert_download(
            &conn,
            1,
            "",
            &image,
            1,
            NOW_MS - 2000,
            NOW_MS - 1000,
            274_546,
        );

        let rows = query_history(&conn, "msedge", "Microsoft Edge", since).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, PathBuf::from(&image));
    }

    #[test]
    fn skips_completed_download_whose_file_is_missing() {
        let dir = TempDir::new("missing");
        let missing = dir.path().join("gone.webp").to_string_lossy().to_string();
        let conn = test_db();
        let since = NOW_MS - DAY_MS;
        insert_download(
            &conn,
            1,
            &missing,
            &missing,
            1,
            NOW_MS - 2000,
            NOW_MS - 1000,
            274_546,
        );

        let rows = query_history(&conn, "msedge", "Microsoft Edge", since).unwrap();
        assert!(rows.is_empty());
    }
}
