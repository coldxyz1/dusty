//! Walks the chosen drives and reports what is big, with the best "last used" date it can find.

use crate::folder::Folder;
use crate::guard::{Guard, norm};
use crate::model::{Evidence, Item, Kind, MIN_SIZE, Removal, now};
use crate::sources::{self, Found};
use crate::usage::Usage;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// Shared between the scan and the window, so progress can be drawn while it runs.
#[derive(Default)]
pub struct Progress {
    pub stop: AtomicBool,
    pub files: AtomicU64,
    pub place: Mutex<String>,
}

pub enum Event {
    Found(Item),
    Done,
}

pub struct Scan {
    pub progress: Arc<Progress>,
    pub events: Receiver<Event>,
}

/// Starts scanning in the background. `wake` is called whenever there is something new.
pub fn start(roots: Vec<PathBuf>, wake: impl Fn() + Send + Sync + 'static) -> Scan {
    let progress = Arc::new(Progress::default());
    let (tx, events) = channel();
    let shared = progress.clone();
    std::thread::spawn(move || {
        // Folders nest deeper than the default worker stack likes.
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads()).stack_size(16 << 20).build();
        let job = || Walker::new(&shared, &tx, &wake).run(&roots);
        match pool {
            Ok(pool) => pool.install(job),
            Err(_) => job(),
        }
        let _ = tx.send(Event::Done);
        wake();
    });
    Scan { progress, events }
}

/// Reading folders is mostly waiting for the drive, and drives answer many questions at once.
fn threads() -> usize {
    if let Some(n) = std::env::var("DUSTY_THREADS").ok().and_then(|n| n.parse().ok()) {
        return n;
    }
    std::thread::available_parallelism().map_or(4, |n| n.get()).max(4) * 3 / 2
}

struct Walker<'a> {
    progress: &'a Progress,
    tx: &'a Sender<Event>,
    wake: &'a (dyn Fn() + Send + Sync),
    now: i64,
    guard: Guard,
    claimed: Claimed,
    usage: Usage,
}

/// Folders of installed things.
#[derive(Default)]
struct Claimed {
    paths: HashSet<String>,
    /// Just their last parts. Most folders aren't claimed, and this rules them out cheaply.
    names: HashSet<String>,
}

impl Claimed {
    fn new<'a>(paths: impl Iterator<Item = &'a Path>) -> Claimed {
        let mut out = Claimed::default();
        for p in paths {
            out.names.insert(file_name(p).to_lowercase());
            out.paths.insert(norm(p));
        }
        out
    }

    fn holds(&self, dir: &Path) -> bool {
        self.names.contains(&file_name(dir).to_lowercase()) && self.paths.contains(&norm(dir))
    }
}

#[derive(Default, Clone, Copy)]
struct Measure {
    bytes: u64,
    newest: i64,
}

impl Measure {
    fn plus(self, other: Measure) -> Measure {
        Measure { bytes: self.bytes + other.bytes, newest: self.newest.max(other.newest) }
    }
}

impl Walker<'_> {
    fn new<'a>(progress: &'a Progress, tx: &'a Sender<Event>, wake: &'a (dyn Fn() + Send + Sync)) -> Walker<'a> {
        Walker {
            progress,
            tx,
            wake,
            now: now(),
            guard: Guard::system(),
            claimed: Claimed::default(),
            usage: Usage::load(),
        }
    }

    fn run(mut self, roots: &[PathBuf]) {
        let mut installed = sources::installed();
        installed.retain(|f| roots.iter().any(|r| crate::guard::within(&norm(&f.path), &norm(r))));
        self.claimed = Claimed::new(installed.iter().map(|f| f.path.as_path()));
        let this = &self;
        rayon::join(
            || installed.into_par_iter().for_each(|f| this.report_installed(f)),
            || roots.par_iter().for_each(|root| this.walk(root, true)),
        );
    }

    fn stopped(&self) -> bool {
        self.progress.stop.load(Relaxed)
    }

    fn report(&self, item: Item) {
        if item.size >= MIN_SIZE && !self.stopped() {
            let _ = self.tx.send(Event::Found(item));
            (self.wake)();
        }
    }

    fn report_installed(&self, f: Found) {
        let known = f.size.is_some() && f.used.is_some();
        let folder = if known { Folder::default() } else { self.read(&f.path) };
        let kind = f.kind.unwrap_or_else(|| if is_game(&f.path, &folder) { Kind::Game } else { Kind::App });
        let measured = if known { Measure::default() } else { self.measure(&f.path, folder) };
        let (last_used, evidence) = f.used.unwrap_or_else(|| self.last_used(&f.path, measured));
        self.report(Item {
            name: f.name,
            path: f.path,
            is_dir: true,
            size: f.size.unwrap_or(measured.bytes),
            last_used,
            evidence,
            kind,
            store: f.store,
            removal: f.removal,
        });
    }

    /// The later of "last started" and "newest file". Each can miss a session the other saw, and
    /// calling something forgotten when it isn't is the worse mistake.
    fn last_used(&self, dir: &Path, m: Measure) -> (i64, Evidence) {
        match self.usage.last_start_in(dir) {
            Some(t) if t >= m.newest => (t.min(self.now), Evidence::Launched),
            _ => (m.newest, Evidence::FileDates),
        }
    }

    fn read(&self, dir: &Path) -> Folder {
        let folder = Folder::read(dir, self.now);
        let before = self.progress.files.fetch_add(folder.files, Relaxed);
        // The window shows ten places a second at most. Writing down each one would be a waste.
        if before / 512 != (before + folder.files) / 512
            && let Ok(mut place) = self.progress.place.try_lock()
        {
            *place = dir.to_string_lossy().into_owned();
        }
        folder
    }

    /// Adds up a folder that has just been read, leaving out other installed things that happen to
    /// live inside it (Steam's own folder usually holds the games).
    fn measure(&self, dir: &Path, folder: Folder) -> Measure {
        if self.stopped() {
            return Measure::default();
        }
        folder
            .dirs
            .into_par_iter()
            .map(|name| dir.join(name))
            .filter(|d| !self.claimed.holds(d))
            .map(|d| self.measure(&d, self.read(&d)))
            .reduce(Measure::default, Measure::plus)
            .plus(Measure { bytes: folder.bytes, newest: folder.newest })
    }

    fn walk(&self, dir: &Path, top: bool) {
        if self.stopped() || (!top && self.claimed.holds(dir)) {
            return;
        }
        let folder = self.read(dir);
        // A game or program that nothing knows how to uninstall is offered whole, or not at all:
        // deleting single files out of it would only break it.
        let whole = if top {
            None
        } else if is_game(dir, &folder) {
            Some(Kind::Game)
        } else if is_toolkit(dir, &folder, self.now) {
            Some(Kind::App)
        } else {
            None
        };
        if let Some(kind) = whole.filter(|_| !is_catch_all(dir) && self.guard.allows(dir)) {
            let m = self.measure(dir, folder);
            let (last_used, evidence) = self.last_used(dir, m);
            self.report(Item {
                name: file_name(dir),
                path: dir.to_path_buf(),
                is_dir: true,
                size: m.bytes,
                last_used,
                evidence,
                kind,
                store: None,
                removal: Removal::Trash,
            });
            return;
        }
        for file in folder.big {
            let name = file.name.to_string_lossy().into_owned();
            if !is_program_part(&name, folder.has_library) {
                self.report(Item {
                    kind: Kind::of_file(&name),
                    name,
                    path: dir.join(&file.name),
                    is_dir: false,
                    size: file.size,
                    last_used: file.used,
                    evidence: Evidence::FileDates,
                    store: None,
                    removal: Removal::Trash,
                });
            }
        }
        folder
            .dirs
            .into_par_iter()
            .map(|name| dir.join(name))
            .filter(|d| !is_off_limits(d))
            .for_each(|d| self.walk(&d, false));
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

/// Folders that belong to Windows, to installed programs, or to version control. Installed
/// programs are listed through their uninstallers instead.
fn is_off_limits(dir: &Path) -> bool {
    let name = file_name(dir).to_lowercase();
    // Folders like `.git` and `.rustup` hold a tool's own data.
    if name.starts_with('.') {
        return true;
    }
    if matches!(name.as_str(), "$recycle.bin" | "system volume information" | "appdata" | "xboxgames" | "windowsapps") {
        return true;
    }
    let at_root = dir.parent().is_some_and(|p| p.parent().is_none());
    let windows = matches!(
        name.as_str(),
        "windows"
            | "windows.old"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "recovery"
            | "msocache"
            | "perflogs"
            | "config.msi"
            | "$windows.~bt"
            | "$windows.~ws"
            | "$winreagent"
            | "boot"
            | "efi"
    );
    let unix = cfg!(not(windows))
        && matches!(
            name.as_str(),
            "proc" | "sys" | "dev" | "run" | "usr" | "etc" | "lib" | "lib64" | "bin" | "sbin" | "snap" | "var"
        );
    at_root && (windows || unix)
}

fn has_extension(name: &str, list: &[&str]) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Libraries, build output and programs that sit next to their libraries: useless on their own,
/// and missed by whatever they belong to.
fn is_program_part(name: &str, beside_libraries: bool) -> bool {
    has_extension(name, &["dll", "sys", "lib", "a", "rlib", "rmeta", "so", "pdb", "node", "pyd", "ocx", "winmd"])
        || (beside_libraries && has_extension(name, &["exe"]))
}

/// Folders where people drop all sorts of things. A program lying around in one doesn't make the
/// whole folder a program.
fn is_catch_all(dir: &Path) -> bool {
    let name = file_name(dir).to_lowercase();
    ["download", "letölt", "desktop", "asztal", "document", "dokumentum", "game", "játék", "jatek", "program"]
        .iter()
        .any(|w| name == *w || (name.starts_with(w) && name.chars().count() <= w.chars().count() + 5))
}

/// Unpacked developer tools and the like: a `lib` folder beside a `bin` folder with programs in it.
fn is_toolkit(dir: &Path, folder: &Folder, now: i64) -> bool {
    folder.has_dir("lib") && folder.has_dir("bin") && !Folder::read(&dir.join("bin"), now).programs.is_empty()
}

/// Recognises a game folder that no launcher knows about by the engine files next to its program.
fn is_game(dir: &Path, folder: &Folder) -> bool {
    !folder.programs.is_empty()
        && (folder.engine_file
            || folder.has_dir("renpy")
            || folder.dirs.iter().any(|d| {
                let d = d.to_string_lossy().to_lowercase();
                d.strip_suffix("_data").is_some_and(|stem| folder.programs.iter().any(|p| p == stem))
            })
            || (folder.has_dir("engine") && dir.join("Engine").join("Binaries").is_dir()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{File, FileTimes};
    use std::time::{Duration, UNIX_EPOCH};

    fn big_file(path: &Path, size: u64, date: u64) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = File::create(path).unwrap();
        #[cfg(not(windows))]
        {
            use std::io::Write;
            let chunk = vec![1u8; 1 << 20];
            let mut f = &f;
            for _ in 0..size >> 20 {
                f.write_all(&chunk).unwrap();
            }
        }
        #[cfg(windows)]
        f.set_len(size).unwrap();
        let t = UNIX_EPOCH + Duration::from_secs(date);
        f.set_times(FileTimes::new().set_modified(t).set_accessed(t)).unwrap();
    }

    fn collect(root: &Path) -> Vec<Item> {
        let scan = start(vec![root.to_path_buf()], || {});
        let mut out: Vec<Item> = scan
            .events
            .iter()
            .take_while(|e| !matches!(e, Event::Done))
            .filter_map(|e| match e {
                Event::Found(i) => Some(i),
                Event::Done => None,
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    #[test]
    fn finds_loose_games_and_big_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        big_file(&root.join("Games/Lantern/Lantern.exe"), 1 << 20, 1_600_000_000);
        big_file(&root.join("Games/Lantern/UnityPlayer.dll"), 1 << 20, 1_600_000_000);
        big_file(&root.join("Games/Lantern/Lantern_Data/level0"), 110 << 20, 1_600_000_000);
        big_file(&root.join("Videos/trip.mkv"), 101 << 20, 1_600_000_000);
        big_file(&root.join("Videos/small.mkv"), 1 << 20, 1_600_000_000);
        big_file(&root.join("AppData/huge.bin"), 101 << 20, 1_600_000_000);

        let found = collect(root);
        let names: Vec<_> = found.iter().map(|i| (i.name.as_str(), i.kind, i.size >> 20)).collect();
        assert_eq!(names, [("Lantern", Kind::Game, 112), ("trip.mkv", Kind::Video, 101)]);
        assert!(found.iter().all(|i| i.removal == Removal::Trash));
        // Just created here, so neither may look forgotten however old the contents claim to be.
        assert!(found.iter().all(|i| i.idle_days(now()) < 1.0));
    }

    #[test]
    fn never_offers_pieces_of_a_program() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let old = 1_600_000_000;
        big_file(&root.join("Kit/bin/kit.exe"), 1 << 20, old);
        big_file(&root.join("Kit/lib/modules"), 101 << 20, old);
        big_file(&root.join("Loose/engine.dll"), 101 << 20, old);
        big_file(&root.join("Loose/tool.exe"), 101 << 20, old);
        big_file(&root.join(".cache/blob"), 101 << 20, old);
        // One stray game in Downloads must not turn all of Downloads into a "game".
        big_file(&root.join("Downloads/a.exe"), 1 << 20, old);
        big_file(&root.join("Downloads/UnityPlayer.dll"), 1 << 20, old);
        big_file(&root.join("Downloads/photos.zip"), 101 << 20, old);
        let found: Vec<_> = collect(root).into_iter().map(|i| (i.name, i.kind)).collect();
        assert_eq!(found, [("Kit".to_string(), Kind::App), ("photos.zip".to_string(), Kind::Archive)]);
    }

    #[test]
    fn catch_all_folders() {
        for yes in ["Downloads", "Letöltések", "Games", "Játékok", "Programok"] {
            assert!(is_catch_all(Path::new(yes)), "{yes}");
        }
        assert!(!is_catch_all(Path::new("GameMaker Studio 2")));
        assert!(!is_catch_all(Path::new("Old One")));
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_links() {
        let tmp = tempfile::tempdir().unwrap();
        big_file(&tmp.path().join("real/a.iso"), 101 << 20, 1_600_000_000);
        std::os::unix::fs::symlink(tmp.path().join("real"), tmp.path().join("link")).unwrap();
        std::os::unix::fs::symlink(tmp.path(), tmp.path().join("real/loop")).unwrap();
        assert_eq!(collect(tmp.path()).len(), 1);
    }

    #[test]
    fn a_program_folder_is_not_a_game() {
        let tmp = tempfile::tempdir().unwrap();
        for f in ["tool.exe", "readme.txt", "library.dll"] {
            std::fs::write(tmp.path().join(f), "x").unwrap();
        }
        assert!(!is_game(tmp.path(), &Folder::read(tmp.path(), now())));
        std::fs::create_dir(tmp.path().join("tool_Data")).unwrap();
        assert!(is_game(tmp.path(), &Folder::read(tmp.path(), now())));
    }

    #[test]
    fn stays_out_of_system_folders() {
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        assert!(is_off_limits(&Path::new(root).join("Windows")));
        assert!(is_off_limits(&Path::new(root).join("Program Files")));
        assert!(!is_off_limits(&Path::new(root).join("Games")));
        assert!(!is_off_limits(&Path::new(root).join("Users").join("me").join("Windows")));
    }
}
