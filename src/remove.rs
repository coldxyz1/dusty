//! Carries out removals. Runs off the window's thread.

use crate::guard::Guard;
use crate::model::{Item, Removal};
use crate::platform;
use std::path::Path;

#[derive(Clone, PartialEq, Debug)]
pub enum Failure {
    /// The Recycle Bin can't hold it. Only deleting it for good would work.
    TooBig,
    /// Dusty won't touch this path.
    Protected,
    Other(String),
}

/// Moves one item to the Recycle Bin. Never deletes for good: when recycling isn't possible the
/// item stays where it is.
pub fn recycle(item: &Item, guard: &Guard) -> Result<(), Failure> {
    if !item.removal.is_trash() || !guard.allows(&item.path) {
        return Err(Failure::Protected);
    }
    trash::delete(&item.path).map_err(|e| {
        let text = e.to_string();
        if text.contains("too large for the Recycle Bin") { Failure::TooBig } else { Failure::Other(text) }
    })
}

/// Deletes one item for good. Only offered after [`recycle`] said [`Failure::TooBig`].
pub fn delete_for_good(item: &Item, guard: &Guard) -> Result<(), Failure> {
    if !item.removal.is_trash() || !guard.allows(&item.path) {
        return Err(Failure::Protected);
    }
    // Neither call follows links.
    let result = if item.is_dir { std::fs::remove_dir_all(&item.path) } else { std::fs::remove_file(&item.path) };
    result.map_err(|e| Failure::Other(e.to_string()))
}

/// Hands over to whatever is responsible for uninstalling this item.
pub fn open_uninstaller(item: &Item) -> Result<(), String> {
    match &item.removal {
        Removal::Steam(id) => platform::shell_open(&format!("steam://uninstall/{id}"), ""),
        Removal::Open(uri) => platform::shell_open(uri, ""),
        Removal::Uninstaller(cmd) => {
            let (exe, args) = crate::sources::split_command(cmd);
            platform::shell_open(&exe, &args)
        }
        Removal::Trash => Err("nothing to uninstall".into()),
    }
}

/// Whether an uninstaller has finished with it.
pub fn is_gone(item: &Item) -> bool {
    let empty = |p: &Path| std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_none());
    if let Removal::Steam(id) = item.removal
        && let Some(apps) = item.path.parent().and_then(Path::parent)
        && apps.is_dir()
    {
        // Mods and saves can stay behind, but the manifest goes when the game does.
        return !apps.join(format!("appmanifest_{id}.acf")).exists();
    }
    !item.path.exists() || (item.is_dir && empty(&item.path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Evidence, Kind};

    fn item(path: &Path, is_dir: bool, removal: Removal) -> Item {
        Item {
            name: "x".into(),
            path: path.into(),
            is_dir,
            size: 1,
            last_used: 0,
            evidence: Evidence::FileDates,
            kind: Kind::Other,
            store: None,
            removal,
        }
    }

    #[test]
    fn protected_paths_survive() {
        let tmp = tempfile::tempdir().unwrap();
        let inside = tmp.path().join("inner");
        std::fs::create_dir(&inside).unwrap();
        let guard = Guard::new(std::slice::from_ref(&inside), &[]);
        for path in [tmp.path(), inside.as_path()] {
            let it = item(path, true, Removal::Trash);
            assert_eq!(recycle(&it, &guard), Err(Failure::Protected));
            assert_eq!(delete_for_good(&it, &guard), Err(Failure::Protected));
        }
        assert!(inside.exists());
    }

    #[test]
    fn installed_things_are_never_just_deleted() {
        let tmp = tempfile::tempdir().unwrap();
        let guard = Guard::new(&[], &[]);
        let it = item(&tmp.path().join("game"), true, Removal::Steam(1));
        std::fs::create_dir(&it.path).unwrap();
        assert_eq!(recycle(&it, &guard), Err(Failure::Protected));
        assert_eq!(delete_for_good(&it, &guard), Err(Failure::Protected));
        assert!(it.path.exists());
    }

    #[test]
    fn deletes_files_and_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let guard = Guard::new(&[], &[]);
        let (dir, file) = (tmp.path().join("d"), tmp.path().join("f"));
        std::fs::create_dir_all(dir.join("deep")).unwrap();
        std::fs::write(&file, "x").unwrap();
        delete_for_good(&item(&dir, true, Removal::Trash), &guard).unwrap();
        delete_for_good(&item(&file, false, Removal::Trash), &guard).unwrap();
        assert!(!dir.exists() && !file.exists());
    }

    #[test]
    fn steam_games_are_gone_when_the_manifest_is() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("steamapps/common/Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("save.dat"), "x").unwrap();
        let manifest = tmp.path().join("steamapps/appmanifest_7.acf");
        std::fs::write(&manifest, "x").unwrap();
        let it = item(&game, true, Removal::Steam(7));
        assert!(!is_gone(&it));
        std::fs::remove_file(&manifest).unwrap();
        assert!(is_gone(&it));
    }
}
