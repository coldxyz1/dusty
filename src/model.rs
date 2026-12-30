//! What Dusty finds, and how it can be removed.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const KB: u64 = 1024;
pub const MB: u64 = 1024 * KB;
pub const GB: u64 = 1024 * MB;

/// Nothing smaller than this is worth listing.
pub const MIN_SIZE: u64 = 100 * MB;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Game,
    App,
    Video,
    Archive,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Game, Kind::App, Kind::Video, Kind::Archive, Kind::Other];

    /// Groups a loose file by its extension.
    pub fn of_file(name: &str) -> Kind {
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "ts" | "mts" | "m2ts" | "flv" | "mpg" => {
                Kind::Video
            }
            "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "zst" | "iso" | "img" | "msi" | "exe" | "cab" | "bin"
            | "dmg" | "apk" | "msix" | "appx" => Kind::Archive,
            _ => Kind::Other,
        }
    }
}

/// Where a "last used" date comes from. The app always shows this, because the
/// sources are not equally trustworthy.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Evidence {
    /// Steam's own play history.
    Steam,
    /// Steam has it installed but has never recorded a session. The date is the install date.
    NeverPlayed,
    /// Windows' record of programs started from the desktop, Start menu or Explorer.
    Launched,
    /// The newest date on the files themselves.
    FileDates,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Removal {
    /// Ask Steam to uninstall it.
    Steam(u32),
    /// Run the program's own uninstaller.
    Uninstaller(String),
    /// Open the launcher or settings page that owns it.
    Open(&'static str),
    /// Move it to the Recycle Bin.
    Trash,
}

impl Removal {
    pub fn is_trash(&self) -> bool {
        matches!(self, Removal::Trash)
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    /// Unix seconds.
    pub last_used: i64,
    pub evidence: Evidence,
    pub kind: Kind,
    /// Store or launcher it came from, if any.
    pub store: Option<&'static str>,
    pub removal: Removal,
}

impl Item {
    pub fn idle_days(&self, now: i64) -> f32 {
        ((now - self.last_used).max(0) as f64 / 86_400.0) as f32
    }
}

pub fn unix(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

pub fn now() -> i64 {
    unix(SystemTime::now())
}

/// Civil date (year, month, day) for a Unix timestamp, in UTC.
pub fn civil(secs: i64) -> (i64, u32, u32) {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(1_709_164_800), (2024, 2, 29));
        assert_eq!(civil(1_798_588_800), (2026, 12, 30));
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(Kind::of_file("Holiday.MKV"), Kind::Video);
        assert_eq!(Kind::of_file("setup.exe"), Kind::Archive);
        assert_eq!(Kind::of_file("noext"), Kind::Other);
    }
}
