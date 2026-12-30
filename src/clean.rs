//! Quick clean: leftovers that programs rebuild by themselves.

use crate::model::{now, unix};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Spot {
    Temp,
    Browsers,
    Shaders,
    Crashes,
    Packages,
    RecycleBin,
}

impl Spot {
    pub const ALL: [Spot; 6] =
        [Spot::RecycleBin, Spot::Temp, Spot::Browsers, Spot::Shaders, Spot::Packages, Spot::Crashes];

    /// The Recycle Bin starts unticked: it may still hold something the user wants back.
    pub fn on_by_default(self) -> bool {
        self != Spot::RecycleBin
    }

    /// Files younger than this may still be in use, so they stay.
    fn min_age(self) -> i64 {
        if self == Spot::Temp { 24 * 3600 } else { 0 }
    }

    fn folders(self) -> Vec<PathBuf> {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
        let (local, roaming, home) = (env("LOCALAPPDATA"), env("APPDATA"), env("USERPROFILE"));
        let in_local = |subs: &[&str]| -> Vec<PathBuf> {
            local.iter().flat_map(|l| subs.iter().map(move |s| l.join(s))).collect()
        };
        let folders = match self {
            Spot::RecycleBin => vec![],
            Spot::Temp => {
                let mut v = in_local(&["Temp"]);
                v.extend(env("SystemRoot").map(|w| w.join("Temp")));
                v
            }
            Spot::Browsers => {
                let mut v = Vec::new();
                for data in in_local(&[
                    r"Google\Chrome\User Data",
                    r"Microsoft\Edge\User Data",
                    r"BraveSoftware\Brave-Browser\User Data",
                    r"Vivaldi\User Data",
                ]) {
                    v.extend(subfolders(&data).into_iter().flat_map(|p| chromium_caches(&p)));
                }
                for base in [&local, &roaming].into_iter().flatten() {
                    v.extend(subfolders(&base.join("Opera Software")).into_iter().flat_map(|p| chromium_caches(&p)));
                }
                for data in in_local(&[r"Mozilla\Firefox\Profiles"]) {
                    v.extend(subfolders(&data).into_iter().map(|p| p.join("cache2")));
                }
                v
            }
            Spot::Shaders => {
                let mut v = in_local(&[
                    r"NVIDIA\DXCache",
                    r"NVIDIA\GLCache",
                    "D3DSCache",
                    r"AMD\DxCache",
                    r"AMD\DxcCache",
                    r"AMD\VkCache",
                ]);
                v.extend(home.map(|h| h.join(r"AppData\LocalLow\NVIDIA\PerDriverVersion\DXCache")));
                v
            }
            Spot::Crashes => in_local(&["CrashDumps", r"Microsoft\Windows\WER"]),
            Spot::Packages => in_local(&[r"npm-cache\_cacache", r"pip\cache", r"Yarn\Cache", r"uv\cache"]),
        };
        folders.into_iter().filter(|p| is_real_dir(p)).collect()
    }

    pub fn size(self) -> u64 {
        match self {
            Spot::RecycleBin => crate::platform::recycle_bin_size(),
            _ => self.folders().iter().map(|f| sweep(f, now() - self.min_age(), false)).sum(),
        }
    }

    /// Deletes what it can and returns the bytes that went. Files in use are left alone.
    pub fn clean(self) -> u64 {
        match self {
            Spot::RecycleBin => {
                let before = self.size();
                let _ = crate::platform::empty_recycle_bin();
                before.saturating_sub(self.size())
            }
            _ => self.folders().iter().map(|f| sweep(f, now() - self.min_age(), true)).sum(),
        }
    }
}

fn chromium_caches(profile: &Path) -> Vec<PathBuf> {
    ["Cache", "Code Cache", "GPUCache"].iter().map(|c| profile.join(c)).collect()
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

/// A folder in its own right, not a link to one somewhere else.
fn is_real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// Adds up files in `dir` last touched before `before`, deleting them if asked. Links are neither
/// followed nor removed, and `dir` itself always stays.
fn sweep(dir: &Path, before: i64, delete: bool) -> u64 {
    let mut total = 0;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            total += sweep(&entry.path(), before, delete);
            if delete && age_date(&entry) <= before {
                // Fails, as it should, when something inside had to stay.
                let _ = std::fs::remove_dir(entry.path());
            }
        } else if kind.is_file() && age_date(&entry) <= before {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if !delete || std::fs::remove_file(entry.path()).is_ok() {
                total += size;
            }
        }
    }
    total
}

fn age_date(entry: &std::fs::DirEntry) -> i64 {
    let Ok(meta) = entry.metadata() else { return i64::MAX };
    [meta.modified().ok(), meta.created().ok()].into_iter().flatten().map(unix).max().unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweeps_but_keeps_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("a/b")).unwrap();
        std::fs::write(tmp.path().join("a/b/x"), [0u8; 100]).unwrap();
        std::fs::write(tmp.path().join("y"), [0u8; 50]).unwrap();
        assert_eq!(sweep(tmp.path(), now() + 5, false), 150);
        assert!(tmp.path().join("y").exists());
        assert_eq!(sweep(tmp.path(), now() + 5, true), 150);
        assert!(tmp.path().is_dir());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[test]
    fn keeps_recent_files() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("d")).unwrap();
        std::fs::write(tmp.path().join("d/new"), "x").unwrap();
        assert_eq!(sweep(tmp.path(), now() - 24 * 3600, true), 0);
        assert!(tmp.path().join("d/new").exists());
    }

    #[cfg(unix)]
    #[test]
    fn never_reaches_through_a_link() {
        let (tmp, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(outside.path().join("precious"), "x").unwrap();
        std::os::unix::fs::symlink(outside.path(), tmp.path().join("link")).unwrap();
        assert_eq!(sweep(tmp.path(), now() + 5, true), 0);
        assert!(outside.path().join("precious").exists());
    }
}
