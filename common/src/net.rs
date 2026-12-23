//! GitHub (and Gitea) releases over WinHTTP (no curl.exe or extra crates), and unpacking their zips: for PlayGTAVI's updates and the setup's VODKA install.
use crate::wide;
use serde_json::Value;
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Networking::WinHttp::*;

/// Where VODKA's releases are: GTA Hub, the only place its own updater uses since 0.9.2 (a Gitea, whose API answers like
/// GitHub's), then GitHub, blocked as of December 2026 (HTTP 451)
const VODKA_APIS: [&str; 2] = ["https://git.gtahub.st/api/v1/repos/skuza/vodka", "https://api.github.com/repos/skuza-oss/vodka"];
/// The release asset that holds VODKA's files (unpacked into its folder), and the one with the assets' SHA-256
const VODKA_ZIP: &str = "vodka-win64.zip";
const SUMS: &str = "SHA256SUMS.txt";

/// Closes a WinHTTP handle when dropped
pub struct H(pub *mut c_void);
impl Drop for H {
    fn drop(&mut self) { unsafe { WinHttpCloseHandle(self.0) }; }
}
pub fn h(p: *mut c_void) -> Option<H> { (!p.is_null()).then_some(H(p)) }

/// HTTPS GET into `out`, following redirects (GitHub asset links redirect). None on any failure or non-2xx.
/// `timeout_ms` bounds each step (resolve, connect, each read), so a stalled transfer fails instead of hanging.
pub fn get(url: &str, headers: &str, timeout_ms: i32, out: &mut impl Write) -> Option<()> {
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    let agent = format!("FaithfulVI/{}", crate::VERSION);  // GitHub's API rejects requests without a User-Agent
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
pub fn version(tag: &str) -> Option<(u32, u32, u32)> {
    let mut p = tag.trim_start_matches('v').split('-').next()?.split('.').map(|x| x.parse().ok());
    Some((p.next()??, p.next()??, p.next()??))
}

pub struct Update { pub url: String, pub file: String, pub size: u64, /** its release's SHA256SUMS.txt */ sums: Option<String> }

/// The newest VODKA newer than `current` ("0.0.0" takes any), from the first place that has one. Check its zip with `intact`.
pub fn latest_vodka(current: &str) -> Option<Update> {
    VODKA_APIS.iter().find_map(|api| latest(api, current, |n| n == VODKA_ZIP))
}

/// Whether the downloaded file is the one its release's SHA256SUMS.txt names; false without one
pub fn intact(u: &Update, file: &Path) -> bool {
    let mut sums = Vec::new();
    let Some(()) = u.sums.as_ref().and_then(|url| get(url, "", 10_000, &mut sums)) else { return false };
    std::fs::read(file).is_ok_and(|data| listed(&String::from_utf8_lossy(&sums), &u.file, &sha256(&data)))
}

/// Whether a sha256sum list ("<hash>  <name>" lines, "*" before the name for binary) has `file` with `hash`
fn listed(sums: &str, file: &str, hash: &str) -> bool {
    sums.lines().filter_map(|l| l.split_once(' ')).any(|(h, n)| n.trim().trim_start_matches('*') == file && h.eq_ignore_ascii_case(hash))
}

fn sha256(data: &[u8]) -> String {
    use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) };
    if status != 0 { return String::new(); }  // matches no hash
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// The newest release of the repo at `api` (https://api.github.com/repos/...) newer than `current` with an asset `pick` accepts, if any (gives up after 4 s per step, e.g. offline).
/// `current` "0.0.0" takes any release.
pub fn latest(api: &str, current: &str, pick: fn(&str) -> bool) -> Option<Update> {
    let mut body = Vec::new();
    // per_page is GitHub's, limit Gitea's: all of its list, with the notes, takes too long on a slow connection
    get(&format!("{api}/releases?per_page=30&limit=10"), "Accept: application/json", 4000, &mut body)?;
    let list: Value = serde_json::from_slice(&body).ok()?;
    list.as_array()?
        .iter()
        .filter(|r| r["draft"] != true && r["prerelease"] != true)
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let asset = |pick: &dyn Fn(&str) -> bool| r["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(pick));
            let (sums, asset) = (asset(&|n| n == SUMS), asset(&pick)?);
            Some((version(tag)?, Update {
                url: asset["browser_download_url"].as_str()?.to_string(),
                file: asset["name"].as_str()?.to_string(),
                size: asset["size"].as_u64().unwrap_or(0),
                sums: sums.and_then(|a| Some(a["browser_download_url"].as_str()?.to_string())),
            }))
        })
        .filter(|(v, _)| Some(*v) > version(current))
        .max_by_key(|(v, _)| *v)
        .map(|(_, u)| u)
}

/// Unpacks a zip into `dir` (made if missing) with Windows' own tar.exe; again with a UAC prompt if the folder needs admin (Program Files)
pub fn unzip(zip: &Path, dir: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\tar.exe");
    let run = |c: &mut Command| c.creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success());
    if std::fs::create_dir_all(dir).is_ok() && run(Command::new(&tar).arg("-xf").arg(zip).arg("-C").arg(dir)) { return true; }
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");  // inside a PowerShell '...' string
    let (tar, zip, dir) = (q(&tar), q(zip), q(dir));
    let ps = format!(
        "$ErrorActionPreference = 'Stop'; $p = Start-Process -FilePath 'cmd.exe' -ArgumentList '/c (if not exist \"{dir}\" mkdir \"{dir}\") && \"{tar}\" -xf \"{zip}\" -C \"{dir}\"' -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode"
    );
    run(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &ps]))
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert_eq!(super::version("v2.1.0-beta"), Some((2, 1, 0)));
        assert_eq!(super::version("v2.0.1"), Some((2, 0, 1)));
        assert_eq!(super::version("v2.x"), None);
        assert!(super::version("v2.0.10") > super::version("v2.0.9"));
        assert!(super::version("v0.0.1") > super::version("0.0.0"));
    }

    #[test]
    fn sums() {
        let abc = super::sha256(b"abc");
        assert_eq!(abc, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let list = format!("{abc}  vodka-win64.zip\r\n{} *VODKA-Setup.exe\n", "0".repeat(64));
        assert!(super::listed(&list, "vodka-win64.zip", &abc));
        assert!(!super::listed(&list, "VODKA-Setup.exe", &abc) && !super::listed(&list, "win64.zip", &abc) && !super::listed("", "vodka-win64.zip", ""));
    }

    /// Hits the network, for some 30 MB: VODKA's newest zip arrives whole, and a changed one is refused
    #[test]
    #[ignore]
    fn fetches_vodka() {
        let u = super::latest_vodka("0.9.1").expect("a VODKA after 0.9.1");
        assert!(super::latest_vodka("999.0.0").is_none());
        let zip = std::env::temp_dir().join("fvi-test-vodka.zip");
        let got = super::get(&u.url, "", 30_000, &mut std::fs::File::create(&zip).unwrap()).is_some();
        let (size, whole) = (std::fs::metadata(&zip).unwrap().len(), super::intact(&u, &zip));
        std::fs::OpenOptions::new().append(true).open(&zip).and_then(|mut f| std::io::Write::write_all(&mut f, b"x")).unwrap();
        let changed = super::intact(&u, &zip);
        let _ = std::fs::remove_file(&zip);
        println!("{} {size}", u.url);
        assert!(got && whole && size == u.size && !changed);
    }

    /// Hits the network: cargo test -p common -- --ignored
    #[test]
    #[ignore]
    fn fetches_releases() {
        let mut body = Vec::new();
        assert!(super::get("https://api.github.com/repos/Liovera/FaithfulVI/releases?per_page=1", "Accept: application/vnd.github+json", 4000, &mut body).is_some());
        assert!(serde_json::from_slice::<serde_json::Value>(&body).unwrap().is_array());
        assert!(super::get("https://api.github.com/repos/Liovera/FaithfulVI/no-such-path", "", 4000, &mut Vec::new()).is_none());
    }
}
