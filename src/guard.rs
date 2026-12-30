//! Decides which paths Dusty refuses to remove, whatever the list says.

use std::path::{Path, PathBuf};

/// Lowercase, one kind of slash, no trailing slash, no `\\?\` prefix. For comparing only.
pub fn norm(path: &Path) -> String {
    let mut s = path.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    while s.len() > 1 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

/// True if `path` is `parent` or lies inside it. Both must come from [`norm`].
pub fn within(path: &str, parent: &str) -> bool {
    path.strip_prefix(parent).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\') || parent == "\\")
}

pub struct Guard {
    /// Can't be removed, and neither can a folder that holds one of them.
    keep: Vec<String>,
    /// Nothing inside these can be removed.
    sealed: Vec<String>,
}

impl Guard {
    pub fn new(keep: &[PathBuf], sealed: &[PathBuf]) -> Self {
        let list = |v: &[PathBuf]| v.iter().filter(|p| p.is_absolute()).map(|p| norm(p)).collect();
        Guard { keep: list(keep), sealed: list(sealed) }
    }

    pub fn system() -> Self {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let mut keep: Vec<PathBuf> = Vec::new();
        let mut sealed: Vec<PathBuf> =
            ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData"]
                .iter()
                .filter_map(|k| env(k))
                .collect();
        if cfg!(not(windows)) {
            sealed.extend(["/usr", "/etc", "/bin", "/lib", "/boot", "/sys", "/proc", "/dev"].map(PathBuf::from));
        }
        if let Some(home) = env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
            for sub in [
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Music",
                "Videos",
                "AppData",
                "OneDrive",
                "Saved Games",
            ] {
                keep.push(home.join(sub));
            }
            keep.push(home.join("AppData").join("Local"));
            keep.push(home.join("AppData").join("LocalLow"));
            keep.push(home.join("AppData").join("Roaming"));
            keep.push(home);
        }
        keep.extend(["OneDrive", "OneDriveConsumer", "OneDriveCommercial", "PUBLIC"].iter().filter_map(|k| env(k)));
        Guard::new(&keep, &sealed)
    }

    /// A folder many programs share, like Program Files itself or anything in Windows. An
    /// installer that names one of these as its home can't be measured by it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn is_shared(&self, path: &Path) -> bool {
        let p = norm(path);
        self.keep.iter().chain(&self.sealed).any(|k| within(k, &p))
            || std::env::var_os("SystemRoot").is_some_and(|w| within(&p, &norm(Path::new(&w))))
            || p.ends_with("\\common files")
    }

    /// Whether `path` may go to the Recycle Bin.
    pub fn allows(&self, path: &Path) -> bool {
        use std::path::Component;
        let relative = path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir));
        if !path.is_absolute() || relative || path.parent().is_none() {
            return false;
        }
        let p = norm(path);
        // A folder that holds something protected is as off-limits as the thing itself.
        !self.keep.iter().any(|k| within(k, &p)) && !self.sealed.iter().any(|s| within(&p, s) || within(s, &p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        if cfg!(windows) { PathBuf::from(format!("C:{}", s.replace('/', "\\"))) } else { PathBuf::from(s) }
    }

    fn guard() -> Guard {
        Guard::new(&[p("/Users/me"), p("/Users/me/Downloads")], &[p("/Windows")])
    }

    #[test]
    fn refuses_what_matters() {
        let g = guard();
        for bad in ["/", "/Users", "/Users/me", "/Users/me/Downloads", "/Windows", "/Windows/System32/x.dll"] {
            assert!(!g.allows(&p(bad)), "{bad}");
        }
        assert!(!g.allows(Path::new("Downloads/x")));
        assert!(!g.allows(&p("/Users/me/Downloads/../../me")));
    }

    #[test]
    fn allows_ordinary_things() {
        let g = guard();
        for ok in ["/Users/me/Downloads/movie.mkv", "/Users/me/Games/Old", "/Games/Thing", "/WindowsStuff/a.iso"] {
            assert!(g.allows(&p(ok)), "{ok}");
        }
    }

    #[test]
    fn case_and_slashes_do_not_matter() {
        assert_eq!(norm(Path::new(r"\\?\C:\Games/Foo\")), r"c:\games\foo");
        assert!(within(r"c:\games\foo", r"c:\games"));
        assert!(!within(r"c:\games2", r"c:\games"));
    }

    #[test]
    fn system_guard_protects_home() {
        let g = Guard::system();
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap();
        assert!(!g.allows(&home));
        assert!(!g.allows(&home.join("Downloads")));
        assert!(g.allows(&home.join("Downloads").join("big.iso")));
    }
}
