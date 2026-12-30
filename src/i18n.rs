//! Every word the app shows, in English and Hungarian.

use crate::clean::Spot;
use crate::model::{Evidence, GB, Item, KB, Kind, MB, Removal, civil};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Hu,
}

/// `text!(lang, "English", "magyar")`
macro_rules! text {
    ($lang:expr, $en:expr, $hu:expr) => {
        match $lang {
            Lang::En => $en,
            Lang::Hu => $hu,
        }
    };
}

impl Lang {
    pub fn t(self, en: &'static str, hu: &'static str) -> &'static str {
        text!(self, en, hu)
    }

    pub fn size(self, bytes: u64) -> String {
        let (value, unit) = if bytes >= GB * 1024 {
            (bytes as f64 / (GB * 1024) as f64, "TB")
        } else if bytes >= GB {
            (bytes as f64 / GB as f64, "GB")
        } else if bytes >= MB {
            (bytes as f64 / MB as f64, "MB")
        } else {
            (bytes as f64 / KB as f64, "KB")
        };
        // 9.96 would otherwise round to "10.0".
        let number = if value < 9.95 && unit != "KB" && unit != "MB" {
            let s = format!("{value:.1}");
            s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
        } else {
            format!("{value:.0}")
        };
        format!("{} {unit}", text!(self, number, number.replace('.', ",")))
    }

    pub fn count(self, n: u64) -> String {
        let digits = n.to_string();
        let sep = text!(self, ',', '\u{a0}');
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(sep);
            }
            out.push(c);
        }
        out
    }

    pub fn date(self, secs: i64) -> String {
        const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        const HU: [&str; 12] =
            ["jan.", "febr.", "márc.", "ápr.", "máj.", "jún.", "júl.", "aug.", "szept.", "okt.", "nov.", "dec."];
        let (y, m, d) = civil(secs);
        let m = (m as usize - 1).min(11);
        text!(self, format!("{d} {} {y}", EN[m]), format!("{y}. {} {d}.", HU[m]))
    }

    /// "8 months ago" / "8 hónapja"
    pub fn ago(self, days: f32) -> String {
        let (n, en, hu) = match days {
            d if d < 1.0 => return self.t("Today", "Ma").into(),
            d if d < 2.0 => return self.t("Yesterday", "Tegnap").into(),
            d if d < 60.0 => (d as u32, "days", "napja"),
            d if d < 365.0 => ((d / 30.44) as u32, "months", "hónapja"),
            d if d < 730.0 => return self.t("Over a year ago", "Több mint egy éve").into(),
            d => ((d / 365.25).max(2.0) as u32, "years", "éve"),
        };
        text!(self, format!("{n} {en} ago"), format!("{n} {hu}"))
    }

    /// The choices after "Untouched for".
    pub fn span(self, days: u32) -> &'static str {
        match days {
            0 => self.t("any time", "mindegy, mióta"),
            30 => self.t("a month", "1 hónapja"),
            90 => self.t("3 months", "3 hónapja"),
            180 => self.t("6 months", "6 hónapja"),
            365 => self.t("a year", "1 éve"),
            730 => self.t("2 years", "2 éve"),
            _ => self.t("3 years", "3 éve"),
        }
    }

    /// "3.1 seconds"
    pub fn seconds(self, s: f32) -> String {
        let n = if s < 9.95 { format!("{s:.1}") } else { format!("{s:.0}") };
        text!(self, format!("{n} seconds"), format!("{} másodperc", n.replace('.', ",")))
    }

    pub fn smaller(self, n: usize) -> String {
        text!(self, format!("{} smaller", self.count(n as u64)), format!("{} kisebb", self.count(n as u64)))
    }

    pub fn things(self, n: usize) -> String {
        text!(self, format!("{n} {}", if n == 1 { "thing" } else { "things" }), format!("{n} elem"))
    }

    pub fn kind(self, k: Kind) -> &'static str {
        match k {
            Kind::Game => self.t("Game", "Játék"),
            Kind::App => self.t("Program", "Program"),
            Kind::Video => self.t("Video", "Videó"),
            Kind::Archive => self.t("Archive or installer", "Tömörített, telepítő"),
            Kind::Other => self.t("Other file", "Egyéb fájl"),
        }
    }

    pub fn kinds(self, k: Kind) -> &'static str {
        match k {
            Kind::Game => self.t("Games", "Játékok"),
            Kind::App => self.t("Programs", "Programok"),
            Kind::Video => self.t("Videos", "Videók"),
            Kind::Archive => self.t("Archives and installers", "Tömörítettek, telepítők"),
            Kind::Other => self.t("Other files", "Egyéb fájlok"),
        }
    }

    /// How we know when it was last used.
    pub fn evidence(self, item: &Item) -> String {
        let date = self.date(item.last_used);
        match item.evidence {
            Evidence::Steam => text!(self, format!("{date}, says Steam"), format!("{date}, a Steam szerint")),
            Evidence::NeverPlayed => {
                text!(self, format!("Never played, installed {date}"), format!("Sosem indult, telepítve: {date}"))
            }
            Evidence::Launched => text!(self, format!("Last started {date}"), format!("Utoljára indítva: {date}")),
            Evidence::FileDates => text!(self, format!("Newest file: {date}"), format!("Legfrissebb fájl: {date}")),
        }
    }

    pub fn uninstall_label(self, item: &Item) -> String {
        match &item.removal {
            Removal::Steam(_) => self.t("Uninstall in Steam", "Eltávolítás Steamben").into(),
            Removal::Open(uri) if uri.starts_with("ms-settings") => {
                self.t("Open Windows settings", "Windows-beállítások megnyitása").into()
            }
            Removal::Open(_) => {
                let store = item.store.unwrap_or("launcher");
                text!(self, format!("Open {store}"), format!("{store} megnyitása"))
            }
            _ => self.t("Run its uninstaller", "Eltávolító indítása").into(),
        }
    }

    pub fn spot(self, s: Spot) -> (&'static str, &'static str) {
        match s {
            Spot::RecycleBin => (
                self.t("Recycle Bin", "Lomtár"),
                self.t(
                    "Everything you've already thrown away. Emptying it can't be undone.",
                    "Minden, amit már kidobtál. Az ürítés nem vonható vissza.",
                ),
            ),
            Spot::Temp => (
                self.t("Temporary files", "Ideiglenes fájlok"),
                self.t(
                    "Leftovers from installers and programs. Anything from the last 24 hours stays.",
                    "Telepítők és programok maradványai. Az elmúlt 24 óra fájljai megmaradnak.",
                ),
            ),
            Spot::Browsers => (
                self.t("Browser cache", "Böngésző-gyorsítótár"),
                self.t(
                    "Saved copies of web pages. Logins, history and bookmarks stay. Close your browser first.",
                    "Weboldalak mentett másolatai. A belépések, előzmények és könyvjelzők megmaradnak. Előbb zárd be a böngészőt.",
                ),
            ),
            Spot::Shaders => (
                self.t("Graphics shader cache", "Grafikus shader-gyorsítótár"),
                self.t(
                    "Games rebuild it. They may stutter the first time you start them again.",
                    "A játékok újra felépítik. Az első indításkor kicsit akadozhatnak.",
                ),
            ),
            Spot::Packages => (
                self.t("Developer downloads", "Fejlesztői letöltések"),
                self.t(
                    "Packages kept by npm, pip, Yarn and uv. They download again when needed.",
                    "Az npm, pip, Yarn és uv által eltett csomagok. Szükség esetén újra letöltődnek.",
                ),
            ),
            Spot::Crashes => (
                self.t("Crash reports", "Összeomlási jelentések"),
                self.t(
                    "Records of programs that crashed. Only useful if you're chasing a bug.",
                    "Összeomlott programok jelentései. Csak hibakereséshez kellenek.",
                ),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(Lang::En.size(1536 * MB), "1.5 GB");
        assert_eq!(Lang::Hu.size(1536 * MB), "1,5 GB");
        assert_eq!(Lang::En.size(2 * GB), "2 GB");
        assert_eq!(Lang::En.size(10 * GB - MB), "10 GB");
        assert_eq!(Lang::En.size(250 * MB), "250 MB");
        assert_eq!(Lang::En.size(0), "0 KB");
    }

    #[test]
    fn ages() {
        assert_eq!(Lang::En.ago(0.2), "Today");
        assert_eq!(Lang::En.ago(59.0), "59 days ago");
        assert_eq!(Lang::En.ago(61.0), "2 months ago");
        assert_eq!(Lang::En.ago(729.0), "Over a year ago");
        assert_eq!(Lang::Hu.ago(730.0), "2 éve");
        assert_eq!(Lang::En.count(1_234_567), "1,234,567");
    }
}
