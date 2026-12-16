//! Update check against this repo's GitHub releases (tags vX.Y.Z), over WinHTTP: no curl.exe or extra crates.
use common::{t, wide, Settings};
use serde_json::Value;
use std::ffi::c_void;
use std::io::Write;
use std::process::Command;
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

struct Update { version: String, url: String, file: String }

/// The newest release that is newer than us, if any (gives up after 4 s per step, e.g. offline)
fn latest() -> Option<Update> {
    let api = format!("https://api.github.com/repos/{}/releases?per_page=30", common::REPO);
    let mut body = Vec::new();
    get(&api, "Accept: application/vnd.github+json", 4000, &mut body)?;
    let list: Value = serde_json::from_slice(&body).ok()?;
    list.as_array()?
        .iter()
        .filter(|r| r["draft"] != true && r["prerelease"] != true)
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let setup = r["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(".exe")))?;
            Some((version(tag)?, Update {
                version: tag.trim_start_matches('v').to_string(),
                url: setup["browser_download_url"].as_str()?.to_string(),
                file: setup["name"].as_str()?.to_string(),
            }))
        })
        .filter(|(v, _)| Some(*v) > version(common::VERSION))
        .max_by_key(|(v, _)| *v)
        .map(|(_, u)| u)
}

/// Offers a newer release once per version; on yes downloads its setup and starts it.
/// True when PlayGTAVI should quit so the setup can replace it.
pub fn offer() -> bool {
    let Some(u) = latest() else { return false };
    let mut s = Settings::load();
    if s.skip_update == u.version { return false; }
    let ask = t("update.ask").replace("{new}", &u.version).replace("{current}", common::VERSION);
    if common::message(&ask, 0x24 /* MB_YESNO | MB_ICONQUESTION */) != 6 /* IDYES */ {
        s.skip_update = u.version;
        let _ = s.save();
        return false;
    }
    let path = std::env::temp_dir().join(&u.file);
    // Streamed straight to disk; the file is closed before the setup starts
    let got = std::fs::File::create(&path).ok().and_then(|mut f| get(&u.url, "", 30_000, &mut f)).is_some();
    if got && Command::new(&path).spawn().is_ok() { return true; }
    let _ = std::fs::remove_file(&path);  // don't leave a half-downloaded setup behind
    common::message(t("update.failed"), 0x30);
    false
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
