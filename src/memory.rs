//! Remembers the last scan, so that the app opens with something to show.
//!
//! How to uninstall something is never read from here. That's looked up again each time, so a
//! changed or tampered file can't decide what gets run.

use crate::guard::norm;
use crate::model::{Evidence, Item, Kind, Removal};
use crate::sources::{self, Found};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(serde::Serialize, serde::Deserialize)]
struct Page {
    version: u32,
    when: i64,
    roots: Vec<PathBuf>,
    items: Vec<Line>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Line {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
    last_used: i64,
    evidence: Evidence,
    kind: Kind,
    installed: bool,
}

const VERSION: u32 = 1;

pub struct Remembered {
    pub when: i64,
    pub roots: Vec<PathBuf>,
    pub items: Vec<Item>,
}

fn file() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".cache")
    };
    Some(base.join("Dusty").join("last-scan.json"))
}

pub fn exists() -> bool {
    file().is_some_and(|f| f.is_file())
}

pub fn save(when: i64, roots: &[PathBuf], items: &[Item]) {
    if let (Some(file), Some(text)) = (file(), write(when, roots, items)) {
        let _ = file.parent().map(std::fs::create_dir_all);
        // Written beside it first, so that a crash can't leave half a file.
        let part = file.with_extension("part");
        if std::fs::write(&part, text).is_ok() {
            let _ = std::fs::rename(part, file);
        }
    }
}

/// Reads the last scan, without anything that has gone since.
pub fn load() -> Option<Remembered> {
    read(&std::fs::read_to_string(file()?).ok()?, sources::installed())
}

fn write(when: i64, roots: &[PathBuf], items: &[Item]) -> Option<String> {
    let items = items
        .iter()
        .map(|i| Line {
            name: i.name.clone(),
            path: i.path.clone(),
            is_dir: i.is_dir,
            size: i.size,
            last_used: i.last_used,
            evidence: i.evidence,
            kind: i.kind,
            installed: !i.removal.is_trash(),
        })
        .collect();
    serde_json::to_string(&Page { version: VERSION, when, roots: roots.to_vec(), items }).ok()
}

fn read(text: &str, installed: Vec<Found>) -> Option<Remembered> {
    let page: Page = serde_json::from_str(text).ok().filter(|p: &Page| p.version == VERSION)?;
    let mut installed: HashMap<String, Found> = installed.into_iter().map(|f| (norm(&f.path), f)).collect();
    let items = page
        .items
        .into_iter()
        .filter_map(|l| {
            let found = installed.remove(&norm(&l.path));
            let (removal, store, used) = match (l.installed, found) {
                (true, Some(f)) => (f.removal, f.store, f.used),
                (false, None) if l.path.exists() => (Removal::Trash, None, None),
                // Uninstalled, deleted, or installed since.
                _ => return None,
            };
            let (last_used, evidence) = used.unwrap_or((l.last_used, l.evidence));
            Some(Item {
                name: l.name,
                path: l.path,
                is_dir: l.is_dir,
                size: l.size,
                last_used,
                evidence,
                kind: l.kind,
                store,
                removal,
            })
        })
        .collect();
    Some(Remembered { when: page.when, roots: page.roots, items })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: PathBuf, removal: Removal) -> Item {
        Item {
            name: "thing".into(),
            path,
            is_dir: true,
            size: 5,
            last_used: 7,
            evidence: Evidence::FileDates,
            kind: Kind::Game,
            store: None,
            removal,
        }
    }

    #[test]
    fn keeps_only_what_is_still_there() {
        let tmp = tempfile::tempdir().unwrap();
        let (here, gone, game, old) =
            (tmp.path().to_path_buf(), tmp.path().join("gone"), tmp.path().join("game"), tmp.path().join("old"));
        let run = |s: &str| Removal::Uninstaller(s.into());
        let items = [
            item(here.clone(), Removal::Trash),
            item(gone, Removal::Trash),
            item(game.clone(), run("from the file")),
            item(old, run("uninstalled since")),
        ];
        let text = write(99, std::slice::from_ref(&here), &items).unwrap();
        assert!(!text.contains("from the file"));

        let installed = vec![Found {
            name: "thing".into(),
            path: game.clone(),
            kind: None,
            store: Some("GOG"),
            removal: run("looked up"),
            size: None,
            used: Some((8, Evidence::Launched)),
        }];
        let back = read(&text, installed).unwrap();
        assert_eq!((back.when, back.roots), (99, vec![here.clone()]));
        assert_eq!(back.items.iter().map(|i| i.path.clone()).collect::<Vec<_>>(), [here, game]);
        assert_eq!(back.items[1].removal, run("looked up"));
        assert_eq!(back.items[1].last_used, 8);
    }

    #[test]
    fn ignores_damage() {
        assert!(read("", vec![]).is_none());
        assert!(read("{\"version\":1", vec![]).is_none());
        assert!(read("{\"version\":2,\"when\":0,\"roots\":[],\"items\":[]}", vec![]).is_none());
    }
}
