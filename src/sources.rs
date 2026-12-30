//! Finds installed games and programs from the places that already know about them.

use crate::guard::norm;
use crate::model::{Evidence, Kind, Removal, unix};
use crate::vdf;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Something installed, before it has been measured.
#[derive(Clone, Debug)]
pub struct Found {
    pub name: String,
    pub path: PathBuf,
    /// `None` when only the files can tell a game from a program.
    pub kind: Option<Kind>,
    pub store: Option<&'static str>,
    pub removal: Removal,
    pub size: Option<u64>,
    pub used: Option<(i64, Evidence)>,
}

/// Every source, best first: when two know the same folder, the first one wins.
pub fn installed() -> Vec<Found> {
    let mut all = steam_roots().iter().flat_map(|r| steam(r)).collect::<Vec<_>>();
    all.extend(windows_sources());
    for f in &mut all {
        // The registry likes trailing slashes. Rebuilding the path drops them.
        f.path = f.path.components().collect();
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|f| f.path.is_dir() && seen.insert(norm(&f.path)));
    all
}

// ---- Steam ----

fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        for (hive, key, value) in [
            (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
        ] {
            if let Ok(p) = RegKey::predef(hive).open_subkey(key).and_then(|k| k.get_value::<String, _>(value)) {
                // Steam writes forward slashes here; Explorer and the user expect the other kind.
                roots.push(PathBuf::from(p.replace('/', "\\")));
            }
        }
    }
    #[cfg(not(windows))]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(home.join(".local/share/Steam"));
        roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
    }
    roots.retain(|r| r.join("steamapps").is_dir());
    roots.dedup_by_key(|r| norm(r));
    roots
}

pub fn steam(root: &Path) -> Vec<Found> {
    let mut libraries = vec![root.to_path_buf()];
    if let Some(doc) = read_vdf(&root.join("steamapps").join("libraryfolders.vdf"))
        && let Some(folders) = doc.get("libraryfolders")
    {
        libraries.extend(folders.entries().iter().filter_map(|(_, f)| f.text("path")).map(PathBuf::from));
    }
    let mut seen = std::collections::HashSet::new();
    libraries.retain(|l| seen.insert(norm(l)));

    let history = steam_history(root);
    let mut out = Vec::new();
    for library in libraries {
        let apps = library.join("steamapps");
        for entry in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("appmanifest_") && name.ends_with(".acf") {
                out.extend(read_vdf(&entry.path()).and_then(|doc| steam_app(&doc, &apps, &history)));
            }
        }
    }
    out
}

fn steam_app(doc: &vdf::Value, apps: &Path, history: &HashMap<u32, i64>) -> Option<Found> {
    let app = doc.get("AppState")?;
    let id: u32 = app.number("appid")?;
    let name = app.text("name")?.to_string();
    let runtime = id == 228_980 || name.starts_with("Proton") || name.starts_with("Steam Linux Runtime");
    let dir = app.text("installdir").filter(|d| is_plain_name(d))?;
    if runtime {
        return None;
    }
    let path = apps.join("common").join(dir);
    // Steam stores tiny placeholder dates for sessions older than its own tracking.
    let real = |t: &i64| *t > 1_000_000_000;
    let played = app.number::<i64>("LastPlayed").into_iter().chain(history.get(&id).copied()).filter(real).max();
    let used = match played {
        Some(t) => Some((t, Evidence::Steam)),
        None => std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.created().or_else(|_| m.modified()).ok())
            .map(|t| (unix(t), Evidence::NeverPlayed)),
    };
    Some(Found {
        name,
        path,
        kind: Some(Kind::Game),
        store: Some("Steam"),
        removal: Removal::Steam(id),
        size: app.number::<u64>("SizeOnDisk").filter(|s| *s > 0),
        used,
    })
}

/// Play dates from every Steam account that has signed in on this computer.
fn steam_history(root: &Path) -> HashMap<u32, i64> {
    let mut out = HashMap::new();
    for user in std::fs::read_dir(root.join("userdata")).into_iter().flatten().flatten() {
        let Some(doc) = read_vdf(&user.path().join("config").join("localconfig.vdf")) else { continue };
        let apps = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]
            .iter()
            .try_fold(&doc, |node, key| node.get(key));
        for (id, app) in apps.map(|a| a.entries()).unwrap_or_default() {
            if let (Ok(id), Some(t)) = (id.parse::<u32>(), app.number::<i64>("LastPlayed")) {
                let latest = out.entry(id).or_insert(t);
                *latest = t.max(*latest);
            }
        }
    }
    out
}

fn read_vdf(path: &Path) -> Option<vdf::Value> {
    Some(vdf::parse(&String::from_utf8_lossy(&std::fs::read(path).ok()?)))
}

/// A manifest must not be able to point outside its own library.
fn is_plain_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', ':'])
}

// ---- Epic ----

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
struct EpicManifest {
    display_name: String,
    install_location: String,
    install_size: u64,
    app_name: String,
    main_game_app_name: String,
    app_categories: Vec<String>,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn epic(manifests: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(manifests).into_iter().flatten().flatten() {
        if entry.path().extension().is_none_or(|e| e != "item") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
        let Ok(m) = serde_json::from_str::<EpicManifest>(&text) else { continue };
        // Add-ons have their own manifest that points at the main game's folder.
        let addon = !m.main_game_app_name.is_empty() && m.main_game_app_name != m.app_name;
        if addon || m.install_location.is_empty() {
            continue;
        }
        let game = m.app_categories.is_empty() || m.app_categories.iter().any(|c| c == "games");
        out.push(Found {
            name: m.display_name,
            path: PathBuf::from(m.install_location.replace('/', "\\")),
            kind: Some(if game { Kind::Game } else { Kind::App }),
            store: Some("Epic Games"),
            removal: Removal::Open("com.epicgames.launcher://"),
            size: (m.install_size > 0).then_some(m.install_size),
            used: None,
        });
    }
    out
}

// ---- The rest of Windows ----

#[cfg(not(windows))]
fn windows_sources() -> Vec<Found> {
    Vec::new()
}

#[cfg(windows)]
fn windows_sources() -> Vec<Found> {
    let mut out = Vec::new();
    if let Some(data) = std::env::var_os("ProgramData").map(PathBuf::from) {
        out.extend(epic(&data.join(r"Epic\EpicGamesLauncher\Data\Manifests")));
    }
    out.extend(gog());
    out.extend(xbox());
    out.extend(uninstall_entries());
    out
}

#[cfg(windows)]
fn gog() -> Vec<Found> {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let Ok(games) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\WOW6432Node\GOG.com\Games") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for id in games.enum_keys().flatten() {
        let Ok(game) = games.open_subkey(&id) else { continue };
        let text = |k: &str| game.get_value::<String, _>(k).ok().filter(|s| !s.trim().is_empty());
        if let (Some(name), Some(path), Some(cmd)) = (text("gameName"), text("path"), text("uninstallCommand")) {
            out.push(Found {
                name,
                path: PathBuf::from(path),
                kind: Some(Kind::Game),
                store: Some("GOG"),
                removal: Removal::Uninstaller(cmd),
                size: None,
                used: None,
            });
        }
    }
    out
}

#[cfg(windows)]
fn xbox() -> Vec<Found> {
    let mut out = Vec::new();
    for drive in crate::platform::drives() {
        for entry in std::fs::read_dir(drive.root.join("XboxGames")).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name != "GameSave" && entry.path().join("Content").is_dir() {
                out.push(Found {
                    name,
                    path: entry.path(),
                    kind: Some(Kind::Game),
                    store: Some("Xbox"),
                    removal: Removal::Open("ms-settings:appsfeatures"),
                    size: None,
                    used: None,
                });
            }
        }
    }
    out
}

#[cfg(windows)]
fn uninstall_entries() -> Vec<Found> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let guard = crate::guard::Guard::system();
    let mut out = Vec::new();
    for (hive, path) in [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        let Ok(list) = RegKey::predef(hive).open_subkey(path) else { continue };
        for id in list.enum_keys().flatten() {
            let Ok(key) = list.open_subkey(&id) else { continue };
            let text = |k: &str| key.get_value::<String, _>(k).ok().filter(|s| !s.trim().is_empty());
            let hidden =
                key.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 || text("ParentKeyName").is_some();
            let (Some(name), Some(cmd)) = (text("DisplayName"), text("UninstallString")) else { continue };
            let publisher = text("Publisher").unwrap_or_default();
            // Steam lists its games here too, but its own manifests know more about them.
            if hidden || id.starts_with("Steam App ") || is_plumbing(&name, &publisher) {
                continue;
            }
            let dir = text("InstallLocation")
                .map(|p| PathBuf::from(p.trim().trim_matches('"')))
                .or_else(|| icon_folder(&text("DisplayIcon")?));
            let Some(dir) = dir.filter(|d| d.is_absolute() && d.parent().is_some() && !guard.is_shared(d)) else {
                continue;
            };
            out.push(Found {
                name,
                path: dir,
                kind: is_game_publisher(&publisher).then_some(Kind::Game),
                store: None,
                removal: Removal::Uninstaller(cmd),
                size: None,
                used: None,
            });
        }
    }
    out
}

/// `"C:\Foo\foo.exe",0` → `C:\Foo`
#[cfg_attr(not(windows), allow(dead_code))]
fn icon_folder(icon: &str) -> Option<PathBuf> {
    let s = icon.trim();
    let s = match s.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => s.rsplit_once(',').map_or(s, |(p, _)| p),
    };
    let (dir, file) = s.rsplit_once('\\')?;
    file.to_ascii_lowercase().ends_with(".exe").then(|| PathBuf::from(dir))
}

/// Drivers, runtimes and Windows parts: things that are used without anyone opening them.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_plumbing(name: &str, publisher: &str) -> bool {
    let (name, publisher) = (name.to_lowercase(), publisher.to_lowercase());
    ["driver", "redistributable", "runtime", "webview", "microsoft edge", "windows sdk", "windows software"]
        .iter()
        .any(|w| name.contains(w))
        || ["nvidia", "advanced micro devices", "intel", "realtek"].iter().any(|w| publisher.starts_with(w))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn is_game_publisher(publisher: &str) -> bool {
    let p = publisher.to_lowercase();
    [
        "riot games",
        "ubisoft",
        "electronic arts",
        "blizzard",
        "rockstar",
        "mojang",
        "roblox",
        "wargaming",
        "gaijin",
        "hoyoverse",
        "cognosphere",
        "mihoyo",
        "ppy",
        "bethesda",
        "square enix",
        "innersloth",
        "digital extremes",
        "grinding gear",
        "krafton",
        "smilegate",
        "nexon",
        "activision",
        "kuro games",
        "gog.com",
    ]
    .iter()
    .any(|g| p.contains(g))
}

/// Splits an uninstall command into program and arguments. The registry often leaves the
/// quotes off paths that have spaces in them.
pub fn split_command(cmd: &str) -> (String, String) {
    let cmd = cmd.trim();
    let (exe, args) = if let Some(rest) = cmd.strip_prefix('"') {
        rest.split_once('"').unwrap_or((rest, ""))
    } else {
        let lower = cmd.to_ascii_lowercase();
        let end = lower
            .match_indices(".exe")
            .map(|(i, _)| i + 4)
            .find(|&e| e == cmd.len() || lower.as_bytes()[e] == b' ')
            .or_else(|| cmd.find(' '))
            .unwrap_or(cmd.len());
        cmd.split_at(end)
    };
    let mut args = args.trim().to_string();
    // `/I` opens the "repair or change" page. `/X` goes straight to uninstalling.
    if exe.to_ascii_lowercase().trim_end_matches(".exe").ends_with("msiexec") {
        args = args.replacen("/I{", "/X{", 1).replacen("/i{", "/X{", 1);
    }
    (exe.to_string(), args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_uninstall_commands() {
        let s = |c| {
            let (a, b) = split_command(c);
            (a, b)
        };
        assert_eq!(s(r#""C:\A B\unins000.exe" /x"#), (r"C:\A B\unins000.exe".into(), "/x".into()));
        assert_eq!(s(r"C:\A B\unins.exe -q --id=1"), (r"C:\A B\unins.exe".into(), "-q --id=1".into()));
        assert_eq!(s(r"C:\A.exe.d\un.exe"), (r"C:\A.exe.d\un.exe".into(), "".into()));
        assert_eq!(s("MsiExec.exe /I{AB-1}"), ("MsiExec.exe".into(), "/X{AB-1}".into()));
        assert_eq!(s("rundll32 a,b"), ("rundll32".into(), "a,b".into()));
        assert_eq!(s(""), ("".into(), "".into()));
    }

    #[test]
    fn icon_paths() {
        assert_eq!(icon_folder(r#""C:\Foo\foo.exe",0"#), Some(PathBuf::from(r"C:\Foo")));
        assert_eq!(icon_folder(r"C:\Foo\foo.exe,0"), Some(PathBuf::from(r"C:\Foo")));
        assert_eq!(icon_folder(r"C:\Foo\foo.ico"), None);
    }

    #[test]
    fn leaves_plumbing_out() {
        assert!(is_plumbing("Microsoft Visual C++ 2022 Redistributable", "Microsoft Corporation"));
        assert!(is_plumbing("PhysX", "NVIDIA Corporation"));
        assert!(!is_plumbing("Blender", "Blender Foundation"));
    }

    #[test]
    fn reads_a_steam_library() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |p: &str, s: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        let app = |id: u32, name: &str, dir: &str, played: i64| {
            format!(
                r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "{dir}" "SizeOnDisk" "5000" "LastPlayed" "{played}" }}"#
            )
        };
        write("steamapps/appmanifest_1.acf", &app(1, "Old", "Old", 1_600_000_000));
        write("steamapps/appmanifest_2.acf", &app(2, "Fresh", "Fresh", 0));
        write("steamapps/appmanifest_3.acf", &app(3, "Escapes", "..", 0));
        write("steamapps/appmanifest_228980.acf", &app(228_980, "Redist", "Shared", 0));
        std::fs::create_dir_all(root.join("steamapps/common/Fresh")).unwrap();
        write(
            "userdata/9/config/localconfig.vdf",
            r#""UserLocalConfigStore" { "Software" { "valve" { "Steam" { "apps" { "1" { "LastPlayed" "1650000000" } } } } } }"#,
        );
        let mut found = steam(root);
        found.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "Fresh");
        assert_eq!(found[0].used.unwrap().1, Evidence::NeverPlayed);
        // The account's history is newer than the manifest, so it wins.
        assert_eq!(found[1].used, Some((1_650_000_000, Evidence::Steam)));
        assert_eq!(found[1].size, Some(5000));
        assert_eq!(found[1].removal, Removal::Steam(1));
    }

    #[test]
    fn reads_epic_manifests() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("a.item"),
            r#"{"DisplayName":"Game","InstallLocation":"D:/Epic/Game","InstallSize":77,"AppName":"g","MainGameAppName":"g","AppCategories":["public","games"],"X":1}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.path().join("b.item"),
            r#"{"DisplayName":"Add-on","InstallLocation":"D:/Epic/Game","AppName":"dlc","MainGameAppName":"g"}"#,
        )
        .unwrap();
        std::fs::write(tmp.path().join("c.item"), "not json").unwrap();
        let found = epic(tmp.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, PathBuf::from(r"D:\Epic\Game"));
        assert_eq!(found[0].size, Some(77));
    }
}
