//! Reads one folder in a single pass, keeping only what the scan needs.
//!
//! On Windows this asks for a large batch of entries at a time, with sizes and dates included,
//! instead of one entry per call. Names of small files are looked at in place and never copied,
//! which matters when there are a million of them.

use crate::model::MIN_SIZE;
use std::ffi::OsString;
use std::path::Path;

pub struct BigFile {
    pub name: OsString,
    pub size: u64,
    /// Newest of changed, created and last read.
    pub used: i64,
}

#[derive(Default)]
pub struct Folder {
    /// Subfolders, without links and junctions.
    pub dirs: Vec<OsString>,
    /// Files worth listing on their own.
    pub big: Vec<BigFile>,
    pub files: u64,
    pub bytes: u64,
    /// Newest change or creation, counting last reads only for programs.
    pub newest: i64,
    pub has_library: bool,
    /// Names of programs, lowercase, without `.exe`.
    pub programs: Vec<String>,
    /// A file that only game engines ship.
    pub engine_file: bool,
}

struct Dates {
    created: i64,
    modified: i64,
    read: i64,
}

impl Folder {
    pub fn read(dir: &Path, now: i64) -> Folder {
        let mut folder = Folder::default();
        imp::read(dir, now, &mut folder);
        folder
    }

    /// Whether a subfolder with this lowercase name is here.
    pub fn has_dir(&self, name: &str) -> bool {
        self.dirs.iter().any(|d| d.eq_ignore_ascii_case(name))
    }

    fn add_file(&mut self, name: &[u16], size: u64, dates: &Dates, now: i64, os: impl FnOnce() -> OsString) {
        // A clock that was once wrong leaves dates in the future. They say nothing.
        let sane = |t: i64| if t <= now { t } else { 0 };
        let changed = sane(dates.created).max(sane(dates.modified));
        self.files += 1;
        self.bytes += size;
        self.newest = self.newest.max(changed);
        if ends_with(name, "exe") {
            self.newest = self.newest.max(sane(dates.read));
            self.programs.push(String::from_utf16_lossy(&name[..name.len() - 4]).to_lowercase());
        } else if ends_with(name, "dll") {
            self.has_library = true;
            self.engine_file |= [
                "unityplayer.dll",
                "gameassembly.dll",
                "steam_api.dll",
                "steam_api64.dll",
                "bink2w64.dll",
                "binkw32.dll",
            ]
            .iter()
            .any(|e| equals(name, e));
        } else {
            self.engine_file |=
                ends_with(name, "pck") || ["data.win", "game.rgss3a", "game.rgss2a"].iter().any(|e| equals(name, e));
        }
        if size >= MIN_SIZE {
            self.big.push(BigFile { name: os(), size, used: changed.max(sane(dates.read)) });
        }
    }
}

fn equals(name: &[u16], ascii: &str) -> bool {
    name.len() == ascii.len()
        && name.iter().zip(ascii.bytes()).all(|(&c, a)| c < 128 && (c as u8).eq_ignore_ascii_case(&a))
}

/// Whether `name` has this extension.
fn ends_with(name: &[u16], extension: &str) -> bool {
    let n = extension.len();
    name.len() > n && name[name.len() - n - 1] == u16::from(b'.') && equals(&name[name.len() - n..], extension)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::cell::RefCell;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FULL_DIR_INFO, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, FileFullDirectoryInfo, GetFileInformationByHandleEx, OPEN_EXISTING,
    };

    const DIRECTORY: u32 = 0x10;
    const REPARSE_POINT: u32 = 0x400;
    /// Set in the tag of links and junctions, but not of OneDrive folders.
    const NAME_SURROGATE: u32 = 0x2000_0000;
    /// System files, and cloud files that aren't on this computer.
    const SKIP: u32 = 0x4 | 0x1000 | 0x4_0000 | 0x40_0000;

    /// 64 KB, in units that keep the records aligned.
    const WORDS: usize = 8192;

    thread_local! {
        static BUFFER: RefCell<Vec<u64>> = RefCell::new(vec![0; WORDS]);
    }

    fn unix(filetime: i64) -> i64 {
        filetime / 10_000_000 - 11_644_473_600
    }

    /// `C:\x` becomes `\\?\C:\x`, which lifts the 260-character limit.
    fn wide(dir: &Path) -> Vec<u16> {
        let mut out: Vec<u16> = Vec::with_capacity(dir.as_os_str().len() + 6);
        let raw = dir.as_os_str().encode_wide();
        let drive = dir.as_os_str().as_encoded_bytes().get(1) == Some(&b':');
        if drive {
            out.extend(r"\\?\".encode_utf16());
            out.extend(raw.map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c }));
        } else {
            out.extend(raw);
        }
        out.push(0);
        out
    }

    pub fn read(dir: &Path, now: i64, folder: &mut Folder) {
        let path = wide(dir);
        // SAFETY: `path` is null-terminated and outlives the call. The handle is closed below.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return;
        }
        BUFFER.with_borrow_mut(|buffer| {
            let size = (buffer.len() * 8) as u32;
            // SAFETY: the buffer is writable and `size` bytes long. It fails at the end of the folder.
            while unsafe {
                GetFileInformationByHandleEx(handle, FileFullDirectoryInfo, buffer.as_mut_ptr().cast(), size)
            } != 0
            {
                let base = buffer.as_ptr().cast::<u8>();
                let mut offset = 0usize;
                loop {
                    // SAFETY: Windows fills the buffer with 8-byte aligned records. Each one gives
                    // the distance to the next, and its name lies directly behind it.
                    let (entry, name) = unsafe {
                        let entry = base.add(offset).cast::<FILE_FULL_DIR_INFO>();
                        let name = (&raw const (*entry).FileName).cast::<u16>();
                        (&*entry, std::slice::from_raw_parts(name, (*entry).FileNameLength as usize / 2))
                    };
                    add(folder, entry, name, now);
                    if entry.NextEntryOffset == 0 {
                        break;
                    }
                    offset += entry.NextEntryOffset as usize;
                }
            }
        });
        // SAFETY: the handle is open, and nothing uses it after this.
        unsafe { CloseHandle(handle) };
    }

    fn add(folder: &mut Folder, entry: &FILE_FULL_DIR_INFO, name: &[u16], now: i64) {
        const DOT: u16 = b'.' as u16;
        let attributes = entry.FileAttributes;
        // For links, this field holds the kind of link instead.
        let link = attributes & REPARSE_POINT != 0 && entry.EaSize & NAME_SURROGATE != 0;
        if link || name == [DOT] || name == [DOT, DOT] {
            return;
        }
        if attributes & DIRECTORY != 0 {
            folder.dirs.push(OsString::from_wide(name));
        } else if attributes & SKIP == 0 {
            let dates = Dates {
                created: unix(entry.CreationTime),
                modified: unix(entry.LastWriteTime),
                read: unix(entry.LastAccessTime),
            };
            folder.add_file(name, entry.EndOfFile.max(0) as u64, &dates, now, || OsString::from_wide(name));
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    pub fn read(dir: &Path, now: i64, folder: &mut Folder) {
        let mut wide = Vec::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name();
            if kind.is_dir() {
                folder.dirs.push(name);
            } else if kind.is_file()
                && let Ok(meta) = entry.metadata()
            {
                wide.clear();
                wide.extend(name.to_string_lossy().encode_utf16());
                let created = meta.created().map(crate::model::unix).unwrap_or(0);
                let dates = Dates { created, modified: meta.mtime(), read: meta.atime() };
                // Sparse files claim far more than they use.
                let size = meta.len().min(meta.blocks() * 512);
                folder.add_file(&wide, size, &dates, now, || name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn names() {
        assert!(ends_with(&w("Setup.EXE"), "exe"));
        assert!(!ends_with(&w("exe"), "exe"));
        assert!(!ends_with(&w("setupexe"), "exe"));
        assert!(ends_with(&w(".exe"), "exe"));
        assert!(equals(&w("UnityPlayer.dll"), "unityplayer.dll"));
        assert!(!equals(&w("unityplayer.dlĺ"), "unityplayer.dll"));
    }

    #[test]
    fn reads_everything_once() {
        let tmp = tempfile::tempdir().unwrap();
        // More than fits in one batch.
        for i in 0..3000 {
            std::fs::write(tmp.path().join(format!("a file with quite a long name, number {i}.txt")), b"12345")
                .unwrap();
        }
        std::fs::write(tmp.path().join("Játék.exe"), b"x").unwrap();
        std::fs::create_dir(tmp.path().join("Mappa")).unwrap();
        let f = Folder::read(tmp.path(), crate::model::now() + 5);
        assert_eq!(f.files, 3001);
        assert_eq!(f.programs, ["játék"]);
        assert!(f.has_dir("mappa"));
        assert_eq!(f.dirs.len(), 1);
        assert!(f.newest > crate::model::now() - 600);
        if cfg!(windows) {
            assert_eq!(f.bytes, 15_001);
        }
    }

    #[test]
    fn a_missing_folder_is_empty() {
        let f = Folder::read(Path::new(if cfg!(windows) { r"C:\nope\nope" } else { "/nope/nope" }), 0);
        assert_eq!((f.files, f.dirs.len()), (0, 0));
    }
}
