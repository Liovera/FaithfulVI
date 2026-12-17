//! Update check against this repo's GitHub releases (tags vX.Y.Z), over WinHTTP: no curl.exe or extra crates.
use common::{t, wide};
use serde_json::Value;
use slint::ComponentHandle;
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows_sys::Win32::Networking::WinHttp::*;

/// Closes a WinHTTP handle when dropped
pub struct H(pub *mut c_void);
impl Drop for H {
    fn drop(&mut self) { unsafe { WinHttpCloseHandle(self.0) }; }
}
pub fn h(p: *mut c_void) -> Option<H> { (!p.is_null()).then_some(H(p)) }

/// HTTPS GET into `out`, following redirects (GitHub asset links redirect). None on any failure or non-2xx.
/// `timeout_ms` bounds each step (resolve, connect, each read), so a stalled transfer fails instead of hanging.
fn get(url: &str, headers: &str, timeout_ms: i32, out: &mut impl Write) -> Option<()> {
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    let agent = format!("FaithfulVI/{}", common::VERSION);  // GitHub's API rejects requests without a User-Agent
    unsafe {
        let session = h(WinHttpOpen(wide(&agent).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0))?;
        WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
        let conn = h(WinHttpConnect(session.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let req = h(WinHttpOpenRequest(conn.0, wide("GET").as_ptr(), wide(&format!("/{path}")).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        let hdr = wide(headers);
        let (hdr_ptr, hdr_len) = if headers.is_empty() { (std::ptr::null(), 0) } else { (hdr.as_ptr(), u32::MAX /* null-terminated */) };
        if WinHttpSendRequest(req.0, hdr_ptr, hdr_len, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0 {
            return None;
        }
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut status as *mut u32 as _, &mut len, std::ptr::null_mut());
        if !(200..300).contains(&status) { return None; }
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) == 0 { return None; }
            if n == 0 { return Some(()); }
            out.write_all(&buf[..n as usize]).ok()?;
        }
    }
}

/// "v2.1.0" or "v2.1.0-beta" -> (2, 1, 0)
fn version(tag: &str) -> Option<(u32, u32, u32)> {
    let mut p = tag.trim_start_matches('v').split('-').next()?.split('.').map(|x| x.parse().ok());
    Some((p.next()??, p.next()??, p.next()??))
}

struct Update { url: String, file: String, size: u64 }

/// VODKA's GitHub repo and the release asset that holds its files (unpacked over its folder)
const VODKA_REPO: &str = "skuza-oss/vodka";
const VODKA_ZIP: &str = "vodka-win64.zip";

/// The newest release of `repo` newer than `current` with an asset `pick` accepts, if any (gives up after 4 s per step, e.g. offline)
fn latest(repo: &str, current: &str, pick: fn(&str) -> bool) -> Option<Update> {
    let api = format!("https://api.github.com/repos/{repo}/releases?per_page=30");
    let mut body = Vec::new();
    get(&api, "Accept: application/vnd.github+json", 4000, &mut body)?;
    let list: Value = serde_json::from_slice(&body).ok()?;
    list.as_array()?
        .iter()
        .filter(|r| r["draft"] != true && r["prerelease"] != true)
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let asset = r["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(pick))?;
            Some((version(tag)?, Update {
                url: asset["browser_download_url"].as_str()?.to_string(),
                file: asset["name"].as_str()?.to_string(),
                size: asset["size"].as_u64().unwrap_or(0),
            }))
        })
        .filter(|(v, _)| Some(*v) > version(current))
        .max_by_key(|(v, _)| *v)
        .map(|(_, u)| u)
}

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
        .and_then(|file| get(&u.url, "", 30_000, &mut Progress { file, done: 0, total: u.size, win })).is_some();
    if !ok { let _ = std::fs::remove_file(&path); }  // don't leave a half-downloaded file behind
    ok.then_some(path)
}

/// Unpacks a zip over `dir` with Windows' own tar.exe; again with a UAC prompt if the folder needs admin (Program Files)
fn unzip(zip: &Path, dir: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\tar.exe");
    let run = |c: &mut Command| c.creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success());
    if run(Command::new(&tar).arg("-xf").arg(zip).arg("-C").arg(dir)) { return true; }
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");  // inside a PowerShell '...' string
    let ps = format!(
        "$p = Start-Process -FilePath '{}' -ArgumentList '-xf','\"{}\"','-C','\"{}\"' -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode",
        q(&tar), q(zip), q(dir)
    );
    run(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &ps]))
}

/// Shows "Connecting to FaithfulVI Services" while it looks for newer releases. A newer VODKA is downloaded and unpacked
/// over its folder; a newer FaithfulVI setup is downloaded ("Updating FaithfulVI Launcher..." with progress, for both) and
/// started with /update, which installs silently into our folder and starts PlayGTAVI again.
/// `self_update: false` (just updated) looks for VODKA only, so a release that reports an old version can't loop.
/// True when PlayGTAVI should quit so the setup can replace it.
pub fn offer(hold: std::time::Duration, self_update: bool) -> bool {
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) else { return false };
    let vodka = PathBuf::from(common::Settings::load().vodka_launcher);
    let got = show(move |win| {
        let start = std::time::Instant::now();
        // VODKA first: our own update restarts us with /updated, which runs this again for VODKA only
        let theirs = vodka.parent().zip(file_version(&vodka)).and_then(|(d, v)| Some((d, latest(VODKA_REPO, &v, |n| n == VODKA_ZIP)?)));
        let vodka_ok = theirs.map(|(d, u)| download(&u, win).is_some_and(|zip| {
            let ok = !win.cancelled() && unzip(&zip, d);
            let _ = std::fs::remove_file(&zip);
            ok
        }));
        if win.cancelled() { return (vodka_ok, None); }
        let Some(u) = self_update.then(|| latest(common::REPO, common::VERSION, |n| n.ends_with(".exe"))).flatten() else {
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
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    ui.on_close_clicked(move || { c.store(true, Ordering::Relaxed); let _ = slint::quit_event_loop(); });
    let c = cancel.clone();
    ui.window().on_close_requested(move || { c.store(true, Ordering::Relaxed); let _ = slint::quit_event_loop(); slint::CloseRequestResponse::HideWindow });
    let win = Win { w: ui.as_weak(), cancel: cancel.clone() };
    let worker = std::thread::spawn(move || {
        let r = job(&win);
        let _ = slint::invoke_from_event_loop(|| { let _ = slint::quit_event_loop(); });
        r
    });
    show_centered(&ui);
    let _ = slint::run_event_loop_until_quit();
    let _ = ui.hide();
    let r = worker.join().ok();
    if cancel.load(Ordering::Relaxed) { None } else { r }
}

/// Shows a frameless window centred on the work area, with Windows 11's rounded corners and border
pub fn show_centered<C: ComponentHandle + 'static>(c: &C) {
    c.window().set_position(slint::PhysicalPosition::new(-10000, -10000));  // off screen until placed
    let _ = c.show();
    // Slint makes the native window on the next event loop turn: style and center it then
    let w = c.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
        let Some(c) = w.upgrade() else { return };
        let Some(h) = common::hwnd(c.window()) else { return };
        common::backdrop(h, 1, true);  // we paint our own background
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

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert_eq!(super::version("v2.1.0-beta"), Some((2, 1, 0)));
        assert_eq!(super::version("v2.0.1"), Some((2, 0, 1)));
        assert_eq!(super::version("v2.x"), None);
        assert!(super::version("v2.0.10") > super::version("v2.0.9"));
    }

    /// Hits the network: cargo test -p PlayGTAVI -- --ignored
    #[test]
    #[ignore]
    fn fetches_releases() {
        let mut body = Vec::new();
        assert!(super::get("https://api.github.com/repos/Liovera/FaithfulVI/releases?per_page=1", "Accept: application/vnd.github+json", 4000, &mut body).is_some());
        assert!(serde_json::from_slice::<serde_json::Value>(&body).unwrap().is_array());
        assert!(super::get("https://api.github.com/repos/Liovera/FaithfulVI/no-such-path", "", 4000, &mut Vec::new()).is_none());
    }
}
