//! The few choices worth keeping between runs.

use crate::filter::{Limits, SIZES, SPANS};
use crate::i18n::Lang;
use crate::model::GB;
use std::path::PathBuf;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: Lang,
    /// `None` follows the system.
    pub dark: Option<bool>,
    pub min_size: u64,
    pub min_days: u32,
}

impl Default for Settings {
    fn default() -> Self {
        let lang = if crate::platform::prefers_hungarian() { Lang::Hu } else { Lang::En };
        Settings { lang, dark: None, min_size: GB, min_days: 180 }
    }
}

impl Settings {
    fn file() -> Option<PathBuf> {
        let base = if cfg!(windows) {
            PathBuf::from(std::env::var_os("APPDATA")?)
        } else {
            PathBuf::from(std::env::var_os("HOME")?).join(".config")
        };
        Some(base.join("Dusty").join("settings.json"))
    }

    pub fn load() -> Settings {
        let text = Self::file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        serde_json::from_str::<Settings>(&text).map(Settings::checked).unwrap_or_default()
    }

    pub fn save(&self) {
        if let (Some(file), Ok(text)) = (Self::file(), serde_json::to_string_pretty(self)) {
            let _ = file.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(file, text);
        }
    }

    pub fn limits(&self) -> Limits {
        Limits { size: self.min_size, days: self.min_days }
    }

    /// A hand-edited file may hold values the controls can't show.
    fn checked(mut self) -> Settings {
        if !SIZES.contains(&self.min_size) {
            self.min_size = GB;
        }
        if !SPANS.contains(&self.min_days) {
            self.min_days = 180;
        }
        self
    }
}
