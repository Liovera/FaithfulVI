//! Update check against this repo's GitHub releases (tags vX.Y.Z), and VODKA's: the window and its progress bar.
use common::net::{get, intact, latest, latest_vodka, unzip, Update};
use common::{t, wide};
use slint::ComponentHandle;
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// "0.7.6" from an exe's version resource
fn file_version(exe: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::*;
    let p = wide(&exe.to_string_lossy());
    unsafe {
        let n = GetFileVersionInfoSizeW(p.as_ptr(), std::ptr::null_mut());
        if n == 0 { return None; }
        let mut buf = vec![0u8; n as usize];
        if GetFileVersionInfoW(p.as_ptr(), 0, n, buf.as_mut_ptr() as _) == 0 { return None; }
        let (mut info, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
        if VerQueryValueW(buf.as_ptr() as _, wide("\\").as_ptr(), &mut info, &mut len) == 0 || len == 0 { return None; }
        let f = &*(info as *const VS_FIXEDFILEINFO);
        Some(format!("{}.{}.{}", f.dwFileVersionMS >> 16, f.dwFileVersionMS & 0xffff, f.dwFileVersionLS >> 16))
    }
}

/// Downloads `u` to the temp folder with the progress bar. None (and nothing left behind) on failure or cancel.
fn download(u: &Update, win: &Win) -> Option<PathBuf> {
    win.updating();
    let path = std::env::temp_dir().join(&u.file);
    // Streamed straight to disk; the file is closed before it's used
    let ok = std::fs::File::create(&path).ok()
        .and_then(|file| get(&u.url, "", 30_000, &mut Progress { file, done: 0, total: u.size, win })).is_some()
        && std::fs::metadata(&path).is_ok_and(|m| u.size == 0 || m.len() == u.size);  // a cut-off download must not be run
    if !ok { let _ = std::fs::remove_file(&path); }  // don't leave a half-downloaded file behind
    ok.then_some(path)
}

/// Shows "Connecting to FaithfulVI Services" while it looks for newer releases. A newer VODKA is downloaded and unpacked
/// over its folder; a newer FaithfulVI setup is downloaded ("Updating FaithfulVI Launcher..." with progress, for both) and
/// started with /update, which installs silently into our folder and starts PlayGTAVI again.
/// `self_update: false` (just updated) looks for VODKA only, so a release that reports an old version can't loop.
/// True when PlayGTAVI should quit so the setup can replace it.
pub fn offer(hold: std::time::Duration, self_update: bool) -> bool {
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) else { return false };
    // The setup that installed this version, left in the temp folder by our last update
    let _ = std::fs::remove_file(std::env::temp_dir().join(format!("FaithfulVI.Setup.{}.exe", common::VERSION)));
    let vodka = PathBuf::from(common::Settings::load().vodka_launcher);
    let got = show(move |win| {
        let start = std::time::Instant::now();
        // VODKA first: our own update restarts us with /updated, which runs this again for VODKA only
        let theirs = vodka.parent().zip(file_version(&vodka)).and_then(|(d, v)| Some((d, latest_vodka(&v)?)));
        let vodka_ok = theirs.map(|(d, u)| download(&u, win).is_some_and(|zip| {
            let ok = !win.cancelled() && intact(&u, &zip) && unzip(&zip, d);
            let _ = std::fs::remove_file(&zip);
            ok
        }));
        if win.cancelled() { return (vodka_ok, None); }
        let Some(u) = self_update.then(|| latest(&format!("https://api.github.com/repos/{}", common::REPO), common::VERSION, |n| n.ends_with(".exe"))).flatten() else {
            // Nothing done: keep "Connecting..." up for `hold` so it doesn't just flash (X still closes it at once)
            while vodka_ok.is_none() && start.elapsed() < hold && !win.cancelled() { std::thread::sleep(std::time::Duration::from_millis(50)); }
            return (vodka_ok, None);
        };
        if win.cancelled() { return (vodka_ok, None); }
        (vodka_ok, Some(download(&u, win)))
    });
    let Some((vodka_ok, ours)) = got else { return false };  // the user closed the window
    let mut failed = vodka_ok == Some(false);
    match ours {
        Some(Some(path)) => {
            if Command::new(&path).arg("/update").arg(&dir).spawn().is_ok() { return true; }
            let _ = std::fs::remove_file(&path);
            failed = true;
        }
        Some(None) => failed = true,
        None => {}  // no update of ours
    }
    if failed { common::message(t("update.failed"), 0x30); }
    false
}

/// PlayGTAVI.exe /update-ui: the window connecting for 1.5 s, then a pretend 4 s download, for checking it
pub fn preview() {
    show(|win| {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        win.updating();
        (0..=200).all(|i| { std::thread::sleep(std::time::Duration::from_millis(20)); win.progress(i as f32 / 200.0) })
    });
}

/// The update window, as the worker thread sees it
struct Win { w: slint::Weak<crate::Updater>, cancel: Arc<AtomicBool> }
impl Win {
    fn cancelled(&self) -> bool { self.cancel.load(Ordering::Relaxed) }
    /// From "connecting" to "updating", with the progress bar
    fn updating(&self) { let _ = self.w.upgrade_in_event_loop(|u| { u.set_text(t("update.updating").into()); u.set_updating(true); }); }
    /// False once the user closed the window
    fn progress(&self, f: f32) -> bool { let _ = self.w.upgrade_in_event_loop(move |u| u.set_progress(f)); !self.cancelled() }
}

/// Shows the update window while `job` runs on a thread. None when the user closed it, else the job's result.
fn show<T: Send + 'static>(job: impl FnOnce(&Win) -> T + Send + 'static) -> Option<T> {
    let ui = crate::Updater::new().unwrap();
    ui.set_text(t("update.connecting").into());
    ui.set_dbk(common::Settings::load().dbk_logo);
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    ui.on_close_clicked(move || { c.store(true, Ordering::Relaxed); let _ = slint::quit_event_loop(); });
    let c = cancel.clone();
    ui.window().on_close_requested(move || { c.store(true, Ordering::Relaxed); let _ = slint::quit_event_loop(); slint::CloseRequestResponse::HideWindow });
    let win = Win { w: ui.as_weak(), cancel: cancel.clone() };
    let c = cancel.clone();
    let worker = std::thread::spawn(move || {
        let r = job(&win);
        // Closed by the user: that loop has already ended, and this would end main's next one instead
        let _ = slint::invoke_from_event_loop(move || if !c.load(Ordering::Relaxed) { let _ = slint::quit_event_loop(); });
        r
    });
    show_centered(&ui);
    // Slint sets only the small icon, so the taskbar would show the exe's: give it the outline logo at both sizes
    let w = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
        if let Some(h) = w.upgrade().and_then(|u| common::hwnd(u.window())) { crate::outline_icon(h as _) }
    });
    let _ = slint::run_event_loop_until_quit();
    let _ = ui.hide();
    let r = worker.join().ok();
    if cancel.load(Ordering::Relaxed) { None } else { r }
}

/// Shows a frameless window centred on the work area, with Windows 11's rounded corners and border
pub fn show_centered<C: ComponentHandle + 'static>(c: &C) {
    c.window().set_position(slint::PhysicalPosition::new(-10000, -10000));  // off screen until placed
    let _ = c.show();
    place_centered(c.as_weak(), 0);
}

/// Slint makes the native window on a later event loop turn (later still if the loop isn't running yet):
/// retry until it exists, so the window never stays parked off screen
fn place_centered<C: ComponentHandle + 'static>(w: slint::Weak<C>, tries: u32) {
    slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
        let Some(c) = w.upgrade() else { return };
        if !c.window().is_visible() { return }  // hidden meanwhile
        let h = common::hwnd(c.window());
        if h.is_none() && tries < 100 { return place_centered(w, tries + 1) }
        // ~3 s and still no handle: center it anyway, unstyled, rather than leave it off screen
        if let Some(h) = h { common::backdrop(h, 1, true); }  // we paint our own background
        let mut area: windows_sys::Win32::Foundation::RECT = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(windows_sys::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA, 0, &mut area as *mut _ as _, 0) };
        let size = c.window().size();
        c.window().set_position(slint::PhysicalPosition::new((area.left + area.right - size.width as i32) / 2, (area.top + area.bottom - size.height as i32) / 2));
    });
}

/// Counts what is written for the progress bar; fails the write (so the download stops) once cancelled
struct Progress<'a> { file: std::fs::File, done: u64, total: u64, win: &'a Win }
impl Write for Progress<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.file.write_all(b)?;
        self.done += b.len() as u64;
        let f = if self.total > 0 { self.done as f32 / self.total as f32 } else { 0.0 };
        if self.win.progress(f) { Ok(b.len()) } else { Err(std::io::ErrorKind::Other.into()) }
    }
    fn flush(&mut self) -> std::io::Result<()> { self.file.flush() }
}

