//! Reads Windows' own record of when programs were last started (UserAssist).
//!
//! Explorer keeps one value per program under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist`. Names are
//! ROT13-encoded paths; the data holds the time of the last start. Programs that a
//! launcher starts don't show up here, so this is only ever combined with file dates.

use crate::guard::{norm, within};

#[derive(Default)]
pub struct Usage {
    /// Normalised program path and Unix time of the last start.
    starts: Vec<(String, i64)>,
}

impl Usage {
    /// The last time anything inside `dir` was started.
    pub fn last_start_in(&self, dir: &std::path::Path) -> Option<i64> {
        let dir = norm(dir);
        self.starts.iter().filter(|(p, _)| within(p, &dir)).map(|(_, t)| *t).max()
    }

    #[cfg(windows)]
    pub fn load() -> Self {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let mut starts = Vec::new();
        let root = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(root) {
            for sub in key.enum_keys().flatten() {
                let Ok(count) = key.open_subkey(format!(r"{sub}\Count")) else { continue };
                for (name, value) in count.enum_values().flatten() {
                    if let Some(entry) = decode(&name, &value.bytes, |k| std::env::var(k).ok()) {
                        starts.push(entry);
                    }
                }
            }
        }
        Usage { starts }
    }

    #[cfg(not(windows))]
    pub fn load() -> Self {
        Usage::default()
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn decode(name: &str, data: &[u8], env: impl Fn(&str) -> Option<String>) -> Option<(String, i64)> {
    let path = expand(&rot13(name), env)?;
    let lower = path.to_lowercase();
    let file = lower.rsplit('\\').next()?;
    // Running the uninstaller isn't using the program.
    if !lower.ends_with(".exe") || file.starts_with("unins") {
        return None;
    }
    let time = filetime_to_unix(u64::from_le_bytes(data.get(60..68)?.try_into().ok()?))?;
    Some((norm(std::path::Path::new(&path)), time))
}

fn rot13(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char,
            'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char,
            _ => c,
        })
        .collect()
}

/// Replaces a leading known-folder id with the folder it stands for.
fn expand(path: &str, env: impl Fn(&str) -> Option<String>) -> Option<String> {
    let Some(rest) = path.strip_prefix('{') else {
        return (path.as_bytes().get(1) == Some(&b':')).then(|| path.to_string());
    };
    let (id, tail) = rest.split_once('}')?;
    let (var, sub) = match id.to_ascii_uppercase().as_str() {
        "6D809377-6AF0-444B-8957-A3773F02200E" => ("ProgramW6432", ""),
        "905E63B6-C1BF-494E-B29C-65B732D3D21A" => ("ProgramFiles", ""),
        "7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E" => ("ProgramFiles(x86)", ""),
        "F1B32785-6FBA-4FCF-9D55-7B8E7F157091" => ("LOCALAPPDATA", ""),
        "3EB685DB-65F9-4CF6-A03A-E3EF65729F3D" => ("APPDATA", ""),
        "5E6C858F-0E22-4760-9AFE-EA3317B67173" => ("USERPROFILE", ""),
        "374DE290-123F-4565-9164-39C4925E467B" => ("USERPROFILE", r"\Downloads"),
        "B4BFCC3A-DB2C-424C-B029-7FE99A87C641" => ("USERPROFILE", r"\Desktop"),
        "FDD39AD0-238F-46AF-ADB4-6C85480369C7" => ("USERPROFILE", r"\Documents"),
        _ => return None,
    };
    Some(format!("{}{sub}{tail}", env(var)?))
}

/// FILETIME counts 100 ns steps from 1601. Zero means "never".
fn filetime_to_unix(ft: u64) -> Option<i64> {
    let secs = (ft / 10_000_000) as i64 - 11_644_473_600;
    (secs > 0).then_some(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(unix: i64) -> Vec<u8> {
        let mut data = vec![0u8; 72];
        let ft = ((unix + 11_644_473_600) as u64) * 10_000_000;
        data[60..68].copy_from_slice(&ft.to_le_bytes());
        data
    }

    fn env(k: &str) -> Option<String> {
        (k == "ProgramFiles(x86)").then(|| r"C:\Program Files (x86)".to_string())
    }

    #[test]
    fn decodes_a_start() {
        let name = rot13(r"{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\Foo\Foo.exe");
        assert_eq!(
            decode(&name, &record(1_700_000_000), env),
            Some((r"c:\program files (x86)\foo\foo.exe".into(), 1_700_000_000))
        );
    }

    #[test]
    fn ignores_what_is_not_a_start() {
        assert_eq!(decode(&rot13(r"D:\Foo\unins000.exe"), &record(1_700_000_000), env), None);
        assert_eq!(decode(&rot13("UEME_CTLSESSION"), &record(1_700_000_000), env), None);
        assert_eq!(decode(&rot13(r"D:\Foo\foo.exe"), &[0u8; 72], env), None);
        assert_eq!(decode(&rot13(r"D:\Foo\foo.exe"), &[0u8; 16], env), None);
    }

    #[test]
    fn finds_the_latest_start_in_a_folder() {
        let usage = Usage {
            starts: vec![(r"d:\foo\a.exe".into(), 5), (r"d:\foo\bin\b.exe".into(), 9), (r"d:\foobar\c.exe".into(), 99)],
        };
        assert_eq!(usage.last_start_in(std::path::Path::new(r"D:\Foo")), Some(9));
    }
}
