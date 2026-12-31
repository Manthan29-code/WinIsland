//! Skills library: folders the user dropped on the Skills tab, kept by
// Short in-memory `folders`/`ctx` mutex locks on background/provider_action threads.
#![allow(clippy::disallowed_methods)]
//! reference in the app data folder as `skills.json` (only their paths are
//! stored). Clicking a folder copies the whole folder to the clipboard, ready
//! to paste into a project; removing an entry never touches the files.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::Manager;

use super::Provider;
use crate::hub::Hub;

pub const ID: &str = "skills";
const FILE: &str = "skills.json";
const POLL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    path: String,
    name: String,
    exists: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
struct State {
    items: Vec<Item>,
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    #[serde(default)]
    folders: Vec<String>,
}

struct Ctx {
    hub: Arc<Hub>,
    file: PathBuf,
    folders: Mutex<Vec<String>>,
}

impl Ctx {
    /// Rebuilds the published state from the stored paths (missing folders stay listed).
    fn items(&self) -> Vec<Item> {
        self.folders
            .lock()
            .unwrap()
            .iter()
            .map(|p| item(p))
            .collect()
    }

    fn publish(&self) {
        self.hub.publish(
            ID,
            &State {
                items: self.items(),
            },
        );
    }

    fn save(&self) {
        let folders = self.folders.lock().unwrap().clone();
        if let Some(dir) = self.file.parent()
            && std::fs::create_dir_all(dir).is_err()
        {
            return;
        }
        if let Ok(bytes) = serde_json::to_vec(&Saved { folders }) {
            let tmp = self.file.with_file_name(format!("{FILE}.tmp"));
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }

    fn commit(&self) {
        self.save();
        self.publish();
    }
}

fn item(path: &str) -> Item {
    let p = Path::new(path);
    Item {
        name: p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string()),
        exists: p.is_dir(),
        path: path.to_string(),
    }
}

/// Keeps the dropped folders that exist, newest first; dropping one that is
/// already in the library moves it to the front (case-insensitive on Windows).
fn add_folders(folders: &mut Vec<String>, new: Vec<String>) {
    for p in new.into_iter().rev() {
        if !Path::new(&p).is_dir() {
            continue;
        }
        folders.retain(|q| !q.eq_ignore_ascii_case(&p));
        folders.insert(0, p);
    }
}

fn remove_folder(folders: &mut Vec<String>, path: &str) {
    folders.retain(|p| !p.eq_ignore_ascii_case(path));
}

/// The stored spelling of a path that is actually in the library.
fn find_folder(folders: &[String], path: &str) -> Option<String> {
    folders
        .iter()
        .find(|p| p.eq_ignore_ascii_case(path))
        .cloned()
}

/// Only folders that are actually in the library can be copied, opened or dragged.
fn known(ctx: &Ctx, path: &str) -> Option<String> {
    find_folder(&ctx.folders.lock().unwrap(), path)
}

#[derive(Default)]
pub struct SkillsProvider {
    ctx: Mutex<Option<Arc<Ctx>>>,
}

impl Provider for SkillsProvider {
    fn id(&self) -> &'static str {
        ID
    }

    fn start(self: Arc<Self>, hub: Arc<Hub>) {
        let file = hub
            .app()
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir())
            .join(FILE);
        let folders = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Saved>(&text).ok())
            .map(|saved| saved.folders)
            .unwrap_or_default();
        let ctx = Arc::new(Ctx {
            hub,
            file,
            folders: Mutex::new(folders),
        });
        *self.ctx.lock().unwrap() = Some(ctx.clone());
        ctx.publish();
        // Notice folders that disappeared or came back (e.g. a drive reconnected).
        // `Hub::publish` skips unchanged state, so this only emits when `exists` flips.
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(POLL);
                ctx.publish();
            }
        });
    }

    fn action(&self, action: &str, payload: Value) -> Result<Value, String> {
        let ctx = self
            .ctx
            .lock()
            .unwrap()
            .clone()
            .ok_or("skills not started")?;
        let path = || payload.as_str().unwrap_or_default().to_string();
        match action {
            "add" => {
                let new: Vec<String> =
                    serde_json::from_value(payload).map_err(|e| e.to_string())?;
                add_folders(&mut ctx.folders.lock().unwrap(), new);
                ctx.commit();
            }
            "remove" => {
                remove_folder(&mut ctx.folders.lock().unwrap(), &path());
                ctx.commit();
            }
            "clear" => {
                ctx.folders.lock().unwrap().clear();
                ctx.commit();
            }
            "copy" => {
                let target = known(&ctx, &path()).ok_or("not in the skills library")?;
                if !Path::new(&target).is_dir() {
                    return Err("folder not found".into());
                }
                super::clipboard::write_files(ctx.hub.app(), &[PathBuf::from(target)])?;
            }
            "open" => {
                if let Some(target) = known(&ctx, &path())
                    && Path::new(&target).is_dir()
                {
                    crate::settings::open_url(&target);
                }
            }
            "reveal" => {
                let p = known(&ctx, &path()).ok_or("not in the skills library")?;
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(format!("/select,{p}"))
                        .spawn();
                }
                #[cfg(not(windows))]
                let _ = p;
            }
            // Drag a folder out to any app (Explorer, a chat, an e-mail…).
            "drag" => {
                let target = known(&ctx, &path()).ok_or("not in the skills library")?;
                crate::providers::shelf::start_drag(
                    ctx.hub.app(),
                    vec![PathBuf::from(target)],
                    || {},
                );
            }
            _ => return Err(format!("{ID}: unknown action '{action}'")),
        }
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_root(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "winisland-skills-{label}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn add_keeps_only_existing_folders_newest_first_without_duplicates() {
        let root = temp_root("add");
        let a = root.join("liquid_glass");
        let b = root.join("react-ui");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let file = root.join("notes.txt");
        std::fs::write(&file, "x").unwrap();
        let (a, b) = (
            a.to_string_lossy().to_string(),
            b.to_string_lossy().to_string(),
        );

        let mut folders = Vec::new();
        add_folders(
            &mut folders,
            vec![
                a.clone(),
                file.to_string_lossy().to_string(),
                root.join("missing").to_string_lossy().to_string(),
                b.clone(),
            ],
        );
        // The file and the missing folder are ignored.
        assert_eq!(folders, vec![a.clone(), b.clone()]);

        // Dropping a folder again moves it to the front instead of duplicating it.
        let a_again = if cfg!(windows) {
            a.to_uppercase()
        } else {
            a.clone()
        };
        add_folders(&mut folders, vec![b.clone(), a_again]);
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0], b);
        assert!(folders[1].eq_ignore_ascii_case(&a));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn remove_and_lookup_ignore_ascii_case() {
        let mut folders = vec![
            r"C:\skills\Alpha".to_string(),
            r"C:\skills\beta".to_string(),
        ];
        assert_eq!(
            find_folder(&folders, r"c:\SKILLS\alpha").as_deref(),
            Some(r"C:\skills\Alpha")
        );
        assert_eq!(find_folder(&folders, r"C:\skills\gamma"), None);

        remove_folder(&mut folders, r"c:\skills\ALPHA");
        assert_eq!(folders, vec![r"C:\skills\beta".to_string()]);
    }

    #[test]
    fn items_report_name_and_existence() {
        let root = temp_root("items");
        let dir = root.join("liquid_glass");
        std::fs::create_dir_all(&dir).unwrap();
        let file = root.join("not_a_folder");
        std::fs::write(&file, "x").unwrap();

        let existing = item(&dir.to_string_lossy());
        assert_eq!(existing.name, "liquid_glass");
        assert!(existing.exists);

        let missing = item(&root.join("gone").to_string_lossy());
        assert_eq!(missing.name, "gone");
        assert!(!missing.exists);

        assert!(!item(&file.to_string_lossy()).exists);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn saved_file_holds_the_folder_paths() {
        let saved = Saved {
            folders: vec![r"C:\skills\liquid_glass".to_string()],
        };
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(text, r#"{"folders":["C:\\skills\\liquid_glass"]}"#);
        let parsed: Saved = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.folders, saved.folders);
        assert!(
            serde_json::from_str::<Saved>("{}")
                .unwrap()
                .folders
                .is_empty()
        );
    }
}
