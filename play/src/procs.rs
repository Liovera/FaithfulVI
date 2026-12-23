//! Finding and stopping processes and windows
use windows_sys::Wdk::System::Threading::NtQueryInformationProcess;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const GAME_EXE: &str = "game_scarlett_master";

/// An open handle to a running process
pub struct Proc { pub pid: u32, handle: HANDLE }

impl Proc {
    pub fn open(pid: u32) -> Option<Proc> {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, FALSE, pid) };
        (!h.is_null()).then(|| Proc { pid, handle: h })
    }
    pub fn exited(&self) -> bool { unsafe { WaitForSingleObject(self.handle, 0) == WAIT_OBJECT_0 } }
    /// When the game started, for Discord's play timer
    pub fn started_unix(&self) -> i64 {
        let (mut c, mut x, mut k, mut u) = unsafe { std::mem::zeroed() };
        unsafe { GetProcessTimes(self.handle, &mut c, &mut x, &mut k, &mut u) };
        let t = ((c.dwHighDateTime as i64) << 32) | c.dwLowDateTime as i64;
        (t - 116_444_736_000_000_000) / 10_000_000
    }
    fn command_line(&self) -> String {
        // ProcessCommandLineInformation (60): a UNICODE_STRING followed by its text
        // u64s so the UNICODE_STRING is aligned; 64 KiB + header fits the longest possible command line (32767 chars)
        let mut buf = vec![0u64; 8200];
        let mut len = 0u32;
        let st = unsafe { NtQueryInformationProcess(self.handle, 60, buf.as_mut_ptr() as _, (buf.len() * 8) as u32, &mut len) };
        if st < 0 { return String::new(); }
        let us = unsafe { &*(buf.as_ptr() as *const windows_sys::Win32::Foundation::UNICODE_STRING) };
        let s = unsafe { std::slice::from_raw_parts(us.Buffer, us.Length as usize / 2) };
        String::from_utf16_lossy(s)
    }
}

impl Drop for Proc {
    fn drop(&mut self) { unsafe { CloseHandle(self.handle); } }
}

/// Pids of running processes with this exe name
pub fn find(exe: &str) -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE { return out; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(exe) { out.push(e.th32ProcessID); }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

/// VODKA maps the game inside vodka.exe, so match the vodka.exe launched with the game's exe
/// (VODKA also runs vodka.exe for other jobs, like shader preparation)
pub fn find_game() -> Option<Proc> {
    find("vodka.exe").into_iter().filter_map(Proc::open).find(|p| p.command_line().contains(GAME_EXE))
}

/// A top-level window of this process with this class, or null
pub fn find_window(pid: u32, class: &str) -> HWND {
    struct Q<'a> { pid: u32, class: &'a str, found: HWND }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let q = &mut *(l as *mut Q);
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, cls.as_mut_ptr(), 64) as usize;
        if pid == q.pid && String::from_utf16_lossy(&cls[..n]) == q.class { q.found = h; return FALSE; }
        TRUE
    }
    let mut q = Q { pid, class, found: std::ptr::null_mut() };
    unsafe { EnumWindows(Some(each), &mut q as *mut Q as LPARAM) };
    q.found
}

/// Ask each window to close first so VODKA can shut down cleanly; force the process only if it hangs for 8 s.
/// Runs in the background so the tray stays responsive.
pub fn stop_gracefully(targets: Vec<(u32, HWND)>) {
    let targets: Vec<(u32, isize)> = targets.into_iter().map(|(p, h)| (p, h as isize)).collect();
    std::thread::spawn(move || {
        // Open them all first: an open handle keeps Windows from giving the pid to another process while we wait
        let open: Vec<HANDLE> = targets.iter().map(|&(pid, _)| unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, FALSE, pid) }).collect();
        for &(_, h) in &targets {
            if h != 0 { unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) }; }
        }
        for h in open {
            if h.is_null() { continue; }
            unsafe {
                if WaitForSingleObject(h, 8000) != WAIT_OBJECT_0 { TerminateProcess(h, 1); }
                CloseHandle(h);
            }
        }
    });
}
