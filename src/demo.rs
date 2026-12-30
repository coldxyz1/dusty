//! Made-up data for `dusty --demo`: try the app, or take screenshots, without touching any files.

use crate::clean::Spot;
use crate::model::{Evidence, GB, Item, Kind, MB, Removal, now};
use crate::platform::Drive;
use std::path::PathBuf;

pub fn drives() -> Vec<Drive> {
    let drive = |root: &str, label: &str, total: u64, free: u64| Drive {
        root: PathBuf::from(root),
        label: label.into(),
        total: total * GB,
        free: free * GB,
    };
    vec![drive("C:\\", "Windows", 476, 31), drive("D:\\", "Games", 931, 148)]
}

pub fn spot_size(s: Spot) -> u64 {
    match s {
        Spot::RecycleBin => 6 * GB + 300 * MB,
        Spot::Temp => 3 * GB + 870 * MB,
        Spot::Browsers => 2 * GB + 140 * MB,
        Spot::Shaders => GB + 460 * MB,
        Spot::Packages => 940 * MB,
        Spot::Crashes => 212 * MB,
    }
}

/// A crowded drive, for checking that the blocks cope.
pub fn crowd() -> Vec<Item> {
    let mut all = items();
    for n in 0..900u32 {
        let r = |k: u32| crate::dust::random(n * 9 + k);
        let mut item = all[(r(1) * 23.0) as usize].clone();
        item.name = format!("{} {n}", item.name);
        item.path.push(format!("{n}"));
        item.size = (r(2).powi(5) * 60.0 * GB as f32) as u64 + 100 * MB;
        item.last_used = now() - (r(3) * 1600.0 * 86_400.0) as i64;
        all.push(item);
    }
    all
}

/// Name, folder, size in MB, days idle, evidence, kind, and where it came from.
type Row = (&'static str, &'static str, u64, i64, Evidence, Kind, (Option<&'static str>, Removal));

pub fn items() -> Vec<Item> {
    use Evidence::*;
    use Kind::*;
    let steam = |id| (Some("Steam"), Removal::Steam(id));
    let epic = || (Some("Epic Games"), Removal::Open("com.epicgames.launcher://"));
    let setup = || (None, Removal::Uninstaller("unins000.exe".into()));
    let trash = || (None, Removal::Trash);
    let lib = r"D:\SteamLibrary\steamapps\common";
    let dl = r"C:\Users\Anna\Downloads";
    let rows: Vec<Row> = vec![
        ("Ironwake Online", lib, 118_400, 812, Steam, Game, steam(1)),
        ("Ashfall Tactics", lib, 46_300, 431, Steam, Game, steam(2)),
        ("Kartwheel 3", lib, 21_900, 1204, Steam, Game, steam(3)),
        ("Lantern Street", lib, 9_800, 655, NeverPlayed, Game, steam(4)),
        ("Starhaul", lib, 72_100, 6, Steam, Game, steam(5)),
        ("Mossgrave", lib, 14_200, 38, Steam, Game, steam(6)),
        ("Low Orbit Garage", lib, 3_400, 1490, Steam, Game, steam(7)),
        ("Deep Shift", lib, 31_800, 214, Steam, Game, steam(8)),
        ("Riftline Arena", r"D:\Epic Games", 64_700, 293, FileDates, Game, epic()),
        ("Paper Kingdoms", r"D:\Epic Games", 12_600, 997, FileDates, Game, epic()),
        ("Nightferry", r"D:\Games", 27_500, 1730, FileDates, Game, trash()),
        ("Tidebreaker beta", r"C:\Games", 7_900, 540, FileDates, Game, trash()),
        ("Framecut Studio", r"C:\Program Files", 5_600, 372, Launched, App, setup()),
        ("Modelbench", r"C:\Program Files", 2_900, 3, Launched, App, setup()),
        ("Soundroom", r"C:\Program Files", 1_450, 122, Launched, App, setup()),
        ("balaton_2023_raw.mov", r"C:\Users\Anna\Videos", 38_600, 1105, FileDates, Video, trash()),
        ("stream_vod_11_04.mkv", r"D:\Recordings", 17_300, 420, FileDates, Video, trash()),
        ("birthday_edit_final.mp4", r"C:\Users\Anna\Videos", 4_200, 58, FileDates, Video, trash()),
        ("linux-desktop-amd64.iso", dl, 4_900, 610, FileDates, Archive, trash()),
        ("phone_backup_2022.zip", dl, 23_100, 1410, FileDates, Archive, trash()),
        ("texture_pack.7z", dl, 2_300, 245, FileDates, Archive, trash()),
        ("driver_setup.exe", dl, 780, 333, FileDates, Archive, trash()),
        ("ubuntu-test.vdi", r"C:\Users\Anna\VirtualBox VMs", 19_400, 690, FileDates, Other, trash()),
        ("dataset.csv", r"C:\Users\Anna\Documents", 1_250, 17, FileDates, Other, trash()),
    ];
    let now = now();
    rows.into_iter()
        .map(|(name, dir, mb, days, evidence, kind, (store, removal))| Item {
            name: name.into(),
            path: PathBuf::from(format!(r"{dir}\{name}")),
            is_dir: matches!(kind, Game | App),
            size: mb * MB,
            last_used: now - days * 86_400,
            evidence,
            kind,
            store,
            removal,
        })
        .collect()
}
