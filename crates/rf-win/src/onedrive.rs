//! Whether OneDrive looks after a folder right now. Its files carry their last state even while the program is closed, so nothing in
//! a listing says that new files are not being uploaded (seen on 2026-12-28: closed for two months, unnoticed).

use std::path::{Path, PathBuf};

/// The OneDrive program, when `dir` is in its folder and it is not running. Reads the registry and the process list: not for the
/// interface's thread.
pub fn closed_for(dir: &Path) -> Option<PathBuf> {
    let roots: Vec<PathBuf> = crate::syncroots::list().into_iter().filter(|r| r.provider.eq_ignore_ascii_case("OneDrive")).map(|r| r.path).collect();
    if !crate::listing::inside_sync_root(dir, &roots) || running() {
        return None;
    }
    let exe = PathBuf::from(windows_registry::CURRENT_USER.open(r"Software\Microsoft\OneDrive").ok()?.get_string("OneDriveTrigger").ok()?);
    exe.is_file().then_some(exe)
}

fn running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    // SAFETY: the snapshot handle is used and closed here; `dwSize` is set as the API asks.
    unsafe {
        // (not known: said to run, so that no false warning is shown)
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return true };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        let mut found = false;
        while more && !found {
            found = crate::wide::from_wide(&e.szExeFile).eq_ignore_ascii_case("OneDrive.exe");
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}
