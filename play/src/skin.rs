//! Gives VODKA's launcher a VI look: VI logo for the wordmark, pink accent, no promo cards.
//! The launcher is a Tauri (WebView2) app with its page built into the exe, so nothing is patched on disk:
//! we start it with WebView2's DevTools port open and inject a style over that port. Any failure leaves the launcher as it is.
use crate::update::{h, H};
use common::wide;
use serde_json::{json, Value};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinHttp::*;

const LOGO: &[u8] = include_bytes!("../../assets/vi_logo.svg");

/// Default (ember) theme turns pink, the Fluxer/Ko-fi cards go, and the VI logo, centered, replaces the wordmark.
/// Selectors are VODKA's own markup (checked on 0.7.6); if VODKA renames them, the launcher just looks like stock VODKA.
const CSS: &str = ":root[data-theme=\"ember\"]{--accent:#ff1a9c;--accent-fg:#1a0010}\
.rail-links{display:none!important}\
.wordmark{padding:18px 10px!important}\
.wordmark>*{display:none!important}\
.wordmark::before{content:\"\";align-self:stretch;height:88px;background:var(--fvi-logo) center/contain no-repeat;filter:drop-shadow(0 2px 6px rgba(0,0,0,.5))}";

/// Opens the DevTools port on the launcher's WebView2 and returns it. Keeps Tauri's own default flags, which this variable replaces.
pub fn prepare(cmd: &mut Command) -> Option<u16> {
    let port = TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port();
    cmd.env("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", format!("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"));
    Some(port)
}

/// Waits (in the background) for the launcher's page and puts the logo in
pub fn spawn(port: u16) {
    std::thread::spawn(move || { let _ = apply(port); });
}

/// The script that adds our style once the page has a <head>
fn script() -> String {
    format!(
        "(()=>{{const add=()=>{{if(document.getElementById('faithfulvi-skin'))return;\
const u=URL.createObjectURL(new Blob([new Uint8Array({bytes})],{{type:'image/svg+xml'}}));\
const s=document.createElement('style');s.id='faithfulvi-skin';s.textContent=`:root{{--fvi-logo:url(${{u}})}}`+{css};document.head.appendChild(s)}};\
document.head?add():document.addEventListener('DOMContentLoaded',add)}})()",
        bytes = serde_json::to_string(LOGO).unwrap(),
        css = serde_json::to_string(CSS).unwrap()
    )
}

fn apply(port: u16) -> Option<()> {
    // The launcher needs a few seconds to open its page; it never opens one if it handed over to a launcher already running
    let deadline = Instant::now() + Duration::from_secs(20);
    let path = loop {
        if let Some(p) = page_path(port) { break p; }
        if Instant::now() > deadline { return None; }
        std::thread::sleep(Duration::from_millis(250));
    };
    let ws = WebSocket::open(port, &path)?;
    // The launcher's CSP blocks images that aren't its own: bypass it, then reload so the new page loads without it
    ws.call(1, "Page.enable", json!({}))?;
    ws.call(2, "Page.setBypassCSP", json!({ "enabled": true }))?;
    ws.call(3, "Page.addScriptToEvaluateOnNewDocument", json!({ "source": script() }))?;
    ws.call(4, "Page.reload", json!({}))?;
    // Stay attached until the reloaded page has run our script; the page keeps the style after we leave
    while ws.recv()?["method"] != "Page.loadEventFired" {}
    Some(())
}

/// "/devtools/page/<id>" of the launcher's page, from the DevTools port's /json list
fn page_path(port: u16) -> Option<String> {
    let [req, _conn, _session] = request(port, "/json", false)?;
    let (mut body, mut buf) = (Vec::new(), vec![0u8; 16 * 1024]);
    loop {
        let mut n = 0u32;
        if unsafe { WinHttpReadData(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) } == 0 { return None; }
        if n == 0 { break; }
        body.extend_from_slice(&buf[..n as usize]);
    }
    let list: Value = serde_json::from_slice(&body).ok()?;
    let url = list.as_array()?.iter().find(|p| p["type"] == "page")?["webSocketDebuggerUrl"].as_str()?;
    Some(url.split_once(&format!(":{port}"))?.1.to_string())
}

/// A GET to the DevTools port, answered; returns [request, connection, session] (drop in that order).
/// DevTools' HTTP server doesn't answer a bare HTTP/1.0 request, so this goes through WinHTTP too.
fn request(port: u16, path: &str, websocket: bool) -> Option<[H; 3]> {
    unsafe {
        let session = h(WinHttpOpen(wide("FaithfulVI").as_ptr(), WINHTTP_ACCESS_TYPE_NO_PROXY, std::ptr::null(), std::ptr::null(), 0))?;
        WinHttpSetTimeouts(session.0, 3000, 3000, 3000, 15000);
        let conn = h(WinHttpConnect(session.0, wide("127.0.0.1").as_ptr(), port, 0))?;
        let req = h(WinHttpOpenRequest(conn.0, wide("GET").as_ptr(), wide(path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0))?;
        if (websocket && WinHttpSetOption(req.0, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, std::ptr::null(), 0) == 0)
            || WinHttpSendRequest(req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        Some([req, conn, session])
    }
}

/// A WinHTTP WebSocket to the DevTools port (fields drop in order: socket, request, connection, session)
struct WebSocket { ws: H, _handles: [H; 3] }

impl WebSocket {
    fn open(port: u16, path: &str) -> Option<Self> {
        let handles = request(port, path, true)?;
        let ws = h(unsafe { WinHttpWebSocketCompleteUpgrade(handles[0].0, 0) })?;
        Some(WebSocket { ws, _handles: handles })
    }

    fn send(&self, msg: &str) -> Option<()> {
        let r = unsafe { WinHttpWebSocketSend(self.ws.0, WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE, msg.as_ptr() as _, msg.len() as u32) };
        (r == 0).then_some(())
    }

    /// The next whole message (DevTools sends events between replies)
    fn recv(&self) -> Option<Value> {
        let (mut msg, mut buf) = (Vec::new(), vec![0u8; 64 * 1024]);
        loop {
            let (mut n, mut kind) = (0u32, 0);
            if unsafe { WinHttpWebSocketReceive(self.ws.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n, &mut kind) } != 0 { return None; }
            msg.extend_from_slice(&buf[..n as usize]);
            match kind {
                WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE => continue,
                WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE => return serde_json::from_slice(&msg).ok(),
                _ => return None,  // closed
            }
        }
    }

    /// Sends a DevTools command and waits for its reply; None if it failed
    fn call(&self, id: u32, method: &str, params: Value) -> Option<Value> {
        self.send(&json!({ "id": id, "method": method, "params": params }).to_string())?;
        loop {
            let m = self.recv()?;
            if m["id"] == id { return m.get("error").is_none().then_some(m); }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn script_embeds_logo_and_style() {
        let s = super::script();
        assert!(s.starts_with("(()=>{") && s.contains("new Uint8Array([60,63,120,109") && s.contains(".wordmark>*"));
    }

    /// Needs a launcher started with the DevTools port: FVI_PORT=<port> cargo test -p PlayGTAVI -- --ignored skin
    #[test]
    #[ignore]
    fn skins_running_launcher() {
        let port: u16 = std::env::var("FVI_PORT").unwrap().parse().unwrap();
        let path = super::page_path(port).expect("page list");
        let ws = super::WebSocket::open(port, &path).expect("websocket");
        assert!(ws.call(1, "Runtime.evaluate", serde_json::json!({ "expression": "1+1" })).is_some(), "call");
        assert!(super::apply(port).is_some(), "apply");
    }
}
