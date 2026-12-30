//! The few places where Dusty talks to the operating system directly.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Drive {
    pub root: PathBuf,
    pub label: String,
    pub total: u64,
    pub free: u64,
}

impl Drive {
    /// `C:` rather than `C:\`.
    pub fn short(&self) -> String {
        let s = self.root.to_string_lossy();
        if s.len() > 1 { s.trim_end_matches(['\\', '/']).to_string() } else { s.to_string() }
    }
}

/// Internal drives, in order. Network, optical and removable drives are left out.
pub fn drives() -> Vec<Drive> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut out: Vec<Drive> = disks
        .iter()
        .filter(|d| !d.is_removable() && d.total_space() > 0 && is_fixed(d.mount_point()))
        .map(|d| Drive {
            root: d.mount_point().to_path_buf(),
            label: d.name().to_string_lossy().into_owned(),
            total: d.total_space(),
            free: d.available_space(),
        })
        .collect();
    out.sort_by(|a, b| a.root.cmp(&b.root));
    out.dedup_by(|a, b| a.root == b.root);
    out
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows_sys::Win32::UI::Shell::{SHEmptyRecycleBinW, SHQUERYRBINFO, SHQueryRecycleBinW, ShellExecuteW};

    fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain(Some(0)).collect()
    }

    pub fn is_fixed(root: &Path) -> bool {
        const DRIVE_FIXED: u32 = 3;
        let w = wide(root);
        // SAFETY: `w` is a null-terminated string that outlives the call.
        unsafe { GetDriveTypeW(w.as_ptr()) == DRIVE_FIXED }
    }

    /// Online-only cloud files take no local space, and system files aren't the user's to delete.
    pub fn skip_file(meta: &std::fs::Metadata) -> bool {
        const SYSTEM: u32 = 0x4;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        meta.file_attributes() & (SYSTEM | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }

    pub fn prefers_hungarian() -> bool {
        // SAFETY: takes no arguments and only reads a setting.
        let lang = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        lang & 0x3ff == 0x0e
    }

    /// Opens a file, program or link the way Explorer would, including any admin prompt.
    pub fn shell_open(target: &str, args: &str) -> Result<(), String> {
        let (verb, file, params) = (wide("open"), wide(target), wide(args));
        // SAFETY: all strings are null-terminated and outlive the call.
        let code = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                if args.is_empty() { std::ptr::null() } else { params.as_ptr() },
                std::ptr::null(),
                1,
            )
        } as isize;
        if code > 32 { Ok(()) } else { Err(format!("ShellExecute {code}")) }
    }

    pub fn show_in_folder(path: &Path) {
        use std::os::windows::process::CommandExt;
        // Explorer wants the quotes around the path only, so the argument is passed raw.
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }

    pub fn recycle_bin_size() -> u64 {
        // SAFETY: an all-zero SHQUERYRBINFO is valid, and cbSize tells the call how big it is.
        unsafe {
            let mut info: SHQUERYRBINFO = std::mem::zeroed();
            info.cbSize = size_of::<SHQUERYRBINFO>() as u32;
            if SHQueryRecycleBinW(std::ptr::null(), &mut info) == 0 { info.i64Size.max(0) as u64 } else { 0 }
        }
    }

    pub fn empty_recycle_bin() -> Result<(), String> {
        const QUIET: u32 = 0x1 | 0x2 | 0x4;
        // SAFETY: null window and null path mean "no owner" and "all drives".
        let hr = unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), QUIET) };
        if hr == 0 { Ok(()) } else { Err(format!("{:#010x}", hr as u32)) }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn is_fixed(root: &Path) -> bool {
        !["/boot", "/snap", "/etc", "/run"].iter().any(|p| root.starts_with(p))
    }

    pub fn skip_file(_meta: &std::fs::Metadata) -> bool {
        false
    }

    pub fn prefers_hungarian() -> bool {
        std::env::var("LANG").is_ok_and(|l| l.starts_with("hu"))
    }

    pub fn shell_open(target: &str, _args: &str) -> Result<(), String> {
        std::process::Command::new("xdg-open").arg(target).spawn().map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn show_in_folder(path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }

    pub fn recycle_bin_size() -> u64 {
        0
    }

    pub fn empty_recycle_bin() -> Result<(), String> {
        Err("only on Windows".into())
    }
}

pub use imp::*;
