//! faithfulvi_title.dll: VODKA mod (VODKA loads it from the mods folder beside vodka.exe; PlayGTAVI.exe puts it there).
//! Subclasses the game window inside vodka.exe so every title change becomes "Grand Theft Auto VI" before Windows
//! applies it (no flicker), and sets the VI logo built into this DLL. Any icon reset is swapped back to ours.
#![allow(non_snake_case)]
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::System::Threading::{CreateThread, GetCurrentProcessId};
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TITLE: &[u16] = &utf16::<20>("Grand Theft Auto VI");  // 19 chars + NUL
static ORIG: AtomicIsize = AtomicIsize::new(0);
static SELF: AtomicIsize = AtomicIsize::new(0);
static BIG: AtomicIsize = AtomicIsize::new(0);
static SMALL: AtomicIsize = AtomicIsize::new(0);

const fn utf16<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    let mut out = [0u16; N];
    let mut i = 0;
    while i < b.len() { out[i] = b[i] as u16; i += 1; }  // ASCII only; out[N-1] stays 0
    out
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, mut l: LPARAM) -> LRESULT {
    if m == WM_SETTEXT { l = TITLE.as_ptr() as LPARAM; }  // VODKA writes "Americas | larp 30 fps ..." here
    if m == WM_SETICON && BIG.load(Relaxed) != 0 {
        l = if w as u32 == ICON_BIG { BIG.load(Relaxed) } else { SMALL.load(Relaxed) };
    }
    CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(ORIG.load(Relaxed)), h, m, w, l)
}

unsafe extern "system" fn find_game_window(h: HWND, out: LPARAM) -> BOOL {
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    let mut cls = [0u16; 64];
    let n = GetClassNameW(h, cls.as_mut_ptr(), 64) as usize;
    if pid == GetCurrentProcessId() && String::from_utf16_lossy(&cls[..n]) == "sgaWindowClass" {
        *(out as *mut HWND) = h;
        return FALSE;
    }
    TRUE
}

unsafe extern "system" fn run(_: *mut core::ffi::c_void) -> u32 {
    let inst = SELF.load(Relaxed) as HINSTANCE;
    let load = |cx, cy| LoadImageW(inst, 1 as _, IMAGE_ICON, GetSystemMetrics(cx), GetSystemMetrics(cy), 0) as isize;
    BIG.store(load(SM_CXICON, SM_CYICON), Relaxed);
    SMALL.store(load(SM_CXSMICON, SM_CYSMICON), Relaxed);
    // Mods load before the game makes its window: wait for it
    let mut h: HWND = std::ptr::null_mut();
    while h.is_null() {
        EnumWindows(Some(find_game_window), &mut h as *mut HWND as LPARAM);
        if h.is_null() { windows_sys::Win32::System::Threading::Sleep(100); }
    }
    // Store the original before swapping: the game thread can call proc the moment it's installed
    ORIG.store(GetWindowLongPtrW(h, GWLP_WNDPROC), Relaxed);
    SetWindowLongPtrW(h, GWLP_WNDPROC, proc as *const () as isize);
    SetWindowTextW(h, TITLE.as_ptr());
    if BIG.load(Relaxed) != 0 {
        SendMessageW(h, WM_SETICON, ICON_BIG as WPARAM, BIG.load(Relaxed));
        SendMessageW(h, WM_SETICON, ICON_SMALL as WPARAM, SMALL.load(Relaxed));
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(inst: HINSTANCE, reason: u32, _: *mut core::ffi::c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        DisableThreadLibraryCalls(inst);
        SELF.store(inst as isize, Relaxed);
        let t = CreateThread(std::ptr::null(), 0, Some(run), std::ptr::null(), 0, std::ptr::null_mut());
        if !t.is_null() { CloseHandle(t); }
    }
    TRUE
}
