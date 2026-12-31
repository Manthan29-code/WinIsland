//! Compact `%APPDATA%/.../agents/history.json` cache for AI agents.
// Short file-sync `LOCK` used only on background agent polling threads.
#![allow(clippy::disallowed_methods)]
//! Stores daily activity counts (auto-pruned after 30 days) and last-seen
//! quota snapshots so 7-day history survives IDE log rotation and startup is fast.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use chrono::{Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

const RETENTION_DAYS: i64 = 30;
const SCHEMA_VERSION: u32 = 3;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DailyCount {
    pub tokens: u64,
    pub responses: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentRecord {
    #[serde(default)]
    daily: BTreeMap<String, DailyCount>,
    #[serde(default)]
    last_quota: Vec<Value>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    agents: HashMap<String, AgentRecord>,
}

static LOCK: LazyLock<Mutex<()>> = LazyLock::new(Mutex::default);

fn history_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("agents")
        .join("history.json")
}

fn prune_old(store: &mut Store, today: NaiveDate) {
    let cutoff = (today - Duration::days(RETENTION_DAYS))
        .format("%Y-%m-%d")
        .to_string();
    for rec in store.agents.values_mut() {
        rec.daily.retain(|date, _| date.as_str() >= cutoff.as_str());
    }
}

/// Version 3 resets only the agents whose response counters were rebuilt
/// (Antigravity conversations and legacy VS Code chat files counted mtimes /
/// conversations instead of finished replies); other agents keep their history.
fn migrate(store: &mut Store) -> bool {
    if store.version >= SCHEMA_VERSION {
        return false;
    }
    if store.version < 2 {
        for rec in store.agents.values_mut() {
            rec.daily.clear();
        }
    } else {
        for id in ["antigravity", "copilot"] {
            if let Some(rec) = store.agents.get_mut(id) {
                rec.daily.clear();
            }
        }
    }
    store.version = SCHEMA_VERSION;
    true
}

fn load(path: &Path, today: NaiveDate) -> (Store, bool) {
    let mut store = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Store>(&b).ok())
        .unwrap_or_default();
    let migrated = migrate(&mut store);
    prune_old(&mut store, today);
    (store, migrated)
}

fn save(path: &Path, store: &Store) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(store) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// Merges freshly scanned daily counts (`max(stored, scanned)` per day) into
/// `%APPDATA%/.../agents/history.json` and returns the last 7 days as UI JSON.
pub fn merge_daily(app: &AppHandle, agent_id: &str, scanned: &[(String, DailyCount)]) -> Vec<Value> {
    let today = Local::now().date_naive();
    let path = history_path(app);
    let _guard = LOCK.lock().unwrap();
    let (mut store, migrated) = load(&path, today);
    let today_str = today.format("%Y-%m-%d").to_string();
    let mut changed = migrated;
    {
        let rec = store.agents.entry(agent_id.to_string()).or_default();
        for (date, count) in scanned {
            let cur = rec.daily.entry(date.clone()).or_default();
            if *date == today_str {
                if cur.tokens != count.tokens || cur.responses != count.responses {
                    cur.tokens = count.tokens;
                    cur.responses = count.responses;
                    changed = true;
                }
            } else {
                if count.tokens > cur.tokens {
                    cur.tokens = count.tokens;
                    changed = true;
                }
                if count.responses > cur.responses {
                    cur.responses = count.responses;
                    changed = true;
                }
            }
        }
    }
    if changed {
        save(&path, &store);
    }

    let rec = store.agents.get(agent_id);
    (0..7)
        .map(|i| {
            let date = (today - Duration::days(6 - i)).format("%Y-%m-%d").to_string();
            let c = rec
                .and_then(|r| r.daily.get(&date))
                .cloned()
                .unwrap_or_default();
            json!({
                "date": date,
                "tokens": c.tokens,
                "responses": c.responses,
            })
        })
        .collect()
}

/// Saves fresh quota limits or returns the last cached snapshot when `fresh` is empty.
pub fn sync_quota(app: &AppHandle, agent_id: &str, fresh: Vec<Value>) -> Vec<Value> {
    let today = Local::now().date_naive();
    let path = history_path(app);
    let _guard = LOCK.lock().unwrap();
    let (mut store, migrated) = load(&path, today);
    let rec = store.agents.entry(agent_id.to_string()).or_default();
    if !fresh.is_empty() {
        if rec.last_quota != fresh || migrated {
            rec.last_quota = fresh.clone();
            save(&path, &store);
        }
        fresh
    } else {
        let cached = rec.last_quota.clone();
        if migrated {
            save(&path, &store);
        }
        cached
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prunes_entries_older_than_retention() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let mut store = Store::default();
        let rec = store.agents.entry("antigravity".into()).or_default();
        rec.daily.insert(
            "2026-10-01".into(),
            DailyCount {
                tokens: 0,
                responses: 5,
            },
        );
        rec.daily.insert(
            "2026-12-14".into(),
            DailyCount {
                tokens: 0,
                responses: 2,
            },
        );
        prune_old(&mut store, today);
        let kept = &store.agents["antigravity"].daily;
        assert!(!kept.contains_key("2026-10-01"));
        assert!(kept.contains_key("2026-12-14"));
    }

    #[test]
    fn migration_clears_only_rebuilt_agents_at_version_2() {
        let mut store = Store {
            version: 2,
            ..Store::default()
        };
        for id in ["antigravity", "copilot", "claude", "codex"] {
            store.agents.insert(
                id.into(),
                AgentRecord {
                    daily: BTreeMap::from([(
                        "2026-12-14".into(),
                        DailyCount {
                            tokens: 0,
                            responses: 3,
                        },
                    )]),
                    last_quota: Vec::new(),
                },
            );
        }
        migrate(&mut store);
        assert_eq!(store.version, SCHEMA_VERSION);
        assert!(store.agents["antigravity"].daily.is_empty());
        assert!(store.agents["copilot"].daily.is_empty());
        assert!(store.agents["claude"].daily.contains_key("2026-12-14"));
        assert!(store.agents["codex"].daily.contains_key("2026-12-14"));
    }

    #[test]
    fn migration_from_version_1_still_clears_everything() {
        let mut store = Store {
            version: 1,
            ..Store::default()
        };
        store.agents.insert(
            "claude".into(),
            AgentRecord {
                daily: BTreeMap::from([(
                    "2026-12-14".into(),
                    DailyCount {
                        tokens: 10,
                        responses: 1,
                    },
                )]),
                last_quota: Vec::new(),
            },
        );
        migrate(&mut store);
        assert_eq!(store.version, SCHEMA_VERSION);
        assert!(store.agents["claude"].daily.is_empty());
    }
}
