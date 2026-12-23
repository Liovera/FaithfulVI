//! Gives VODKA's launcher a VI look: VI logo for the wordmark, pink accent, no promo cards.
//! The launcher is a Tauri (WebView2) app with its page built into the exe, so nothing is patched on disk:
//! we start it with WebView2's DevTools port open and inject a style over that port. Any failure leaves the launcher as it is.
//! It also adds an "FVI Settings" tab to the launcher's rail; its toggles come back to us through a DevTools binding.
use common::net::{h, H};
use common::{t, wide, Settings};
use serde_json::{json, Value};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinHttp::*;

const LOGO: &[u8] = include_bytes!("../../assets/vi_logo_outline.png");
const DBK: &[u8] = include_bytes!("../../assets/dbk_logo_outline.svg");

/// Default (ember) theme turns pink, the Fluxer/Ko-fi cards go, and the VI logo, centered, replaces the wordmark and the start-up splash logo.
/// Selectors are VODKA's own markup (checked on 0.8.1: top bar with .brand and .nav; 0.7.6: side rail with .wordmark and .rail-nav); if VODKA renames them, the launcher just looks like stock VODKA.
const CSS: &str = ":root[data-theme=\"ember\"]{--accent:#ff1a9c;--accent-fg:#1a0010}\
.rail-links{display:none!important}\
.brand>*{display:none!important}\
.brand::before{content:\"\";width:64px;height:44px;background:var(--fvi-logo) center/contain no-repeat;filter:drop-shadow(0 2px 6px rgba(0,0,0,.5))}\
.boot-splash-lockup>*{display:none!important}\
.boot-splash-lockup::before{content:\"\";width:240px;height:160px;background:var(--fvi-logo) center/contain no-repeat}\
#tab-FVI.nv{white-space:nowrap}\
:root.fvi-on #section-tabs{display:none!important}\
:root.fvi-on #canvas .canvas-inner{padding:24px var(--gutter,28px) 30px!important}\
.wordmark{padding:18px 10px!important}\
.wordmark>*{display:none!important}\
.wordmark::before{content:\"\";align-self:stretch;height:64px;background:var(--fvi-logo) center/contain no-repeat;filter:drop-shadow(0 2px 6px rgba(0,0,0,.5))}\
.fvi-ico{width:16px;height:16px;flex:none;background:var(--fvi-logo) center/contain no-repeat}\
#fvi-pane{display:none}:root.fvi-on #fvi-pane{display:flex;flex-direction:column;gap:16px}\
:root.fvi-on .canvas-inner>:not(#fvi-pane,.notice,.launch-notices){display:none!important}\
#fvi-pane .select-wrap{width:110px}#fvi-pane .select-native{background:var(--raise,var(--surface))}";

/// The FVI Settings tab. It has no data-tab, so VODKA's own tab code ignores it; while it's open, VODKA's content is hidden
/// (not replaced) and any VODKA tab click brings it back. Rows reuse VODKA's .setting-row, .switch and .select-native markup.
const TAB_JS: &str = r#"(()=>{const D=__FVI__;
const esc=s=>String(s).replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'})[c]);
const tabs=()=>document.querySelectorAll(':is(.rail-nav,.nav) [role="tab"][data-tab]');
let last;const off=t=>{if(t.getAttribute('aria-selected')==='true')last=t;t.setAttribute('aria-selected','false');t.tabIndex=-1};
// VODKA's sliding highlight, moved as VODKA does it, to whichever tab is selected (ours too)
const slide=()=>{const s=document.querySelector('.nav>.slab'),t=s?.parentElement.querySelector('[aria-selected="true"]');if(t){s.style.setProperty('--x',t.offsetLeft+'px');s.style.setProperty('--w',t.offsetWidth+'px')}};
const row=(k,l,d)=>`<div class="setting-row"><div class="setting-info"><div class="setting-label-row"><label class="setting-label" for="fvi-${k}">${esc(l)}</label></div><p class="setting-desc">${esc(d)}</p></div><div class="setting-control-cell"><span class="switch"><input type="checkbox" role="switch" id="fvi-${k}" data-fvi="${k}"><span class="switch-track" aria-hidden="true"></span></span></div></div>`;
const show=on=>{const b=document.getElementById('tab-FVI'),was=document.documentElement.classList.contains('fvi-on');document.documentElement.classList.toggle('fvi-on',on);
 if(b){b.setAttribute('aria-selected',String(on));b.tabIndex=on?0:-1}
 if(on){for(const t of tabs())off(t);window.fviSettings?.('{}')}
 else if(was&&last){last.setAttribute('aria-selected','true');last.tabIndex=0}
 slide()};
const pick=(k,l,d)=>`<div class="setting-row"><div class="setting-info"><div class="setting-label-row"><label class="setting-label" for="fvi-${k}">${esc(l)}</label></div><p class="setting-desc">${esc(d)}</p></div><div class="setting-control-cell"><span class="select-wrap"><select id="fvi-${k}" class="select-native" data-fvi="${k}"><option>VI</option><option>DBK</option></select><span class="select-chevron" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="m4 6 4 4 4-4"/></svg></span></span></div></div>`;
const val=i=>i.type==='checkbox'?i.checked:i.value==='DBK';
window.fviShow=s=>{document.documentElement.classList.toggle('fvi-dbk',!!s.dbk);for(const i of document.querySelectorAll('[data-fvi]'))if(i.type==='checkbox')i.checked=!!s[i.dataset.fvi];else i.value=s[i.dataset.fvi]?'DBK':'VI'};
const ensure=()=>{let made;const nav=document.querySelector('.rail-nav,.top .nav'),c=document.querySelector('.canvas-inner');
 if(document.documentElement?.classList.contains('fvi-on'))for(const t of tabs())if(t.getAttribute('aria-selected')==='true'){off(t);slide()}
 if(nav&&!document.getElementById('tab-FVI')){const b=document.createElement('button');b.type='button';b.className=nav.matches('.nav')?'nv':'nav-item';b.id='tab-FVI';b.title=D.tab;
  b.setAttribute('role','tab');b.setAttribute('aria-controls','fvi-pane');b.setAttribute('aria-selected','false');b.tabIndex=-1;
  b.innerHTML=b.className==='nv'?esc(D.tab):`<span class="fvi-ico" aria-hidden="true"></span><span class="nav-label">${esc(D.tab)}</span>`;b.onclick=()=>show(true);nav.appendChild(b);made=1;window.dispatchEvent(new Event('resize'))}
 if(c&&!document.getElementById('fvi-pane')){const p=document.createElement('div');p.id='fvi-pane';p.setAttribute('role','tabpanel');p.setAttribute('aria-labelledby','tab-FVI');
  p.innerHTML=`<header class="page-head"><h1 class="page-title">${esc(D.tab)}</h1></header><section class="card">${row('discord',D.discord,D.discord2)}${row('tray',D.tray,D.tray2)}${pick('dbk',D.logo,D.logo2)}</section><p class="setting-desc">FaithfulVI ${esc(D.version)}</p>`;
  p.addEventListener('change',()=>{const s={};for(const i of p.querySelectorAll('[data-fvi]'))s[i.dataset.fvi]=val(i);document.documentElement.classList.toggle('fvi-dbk',s.dbk);window.fviSettings?.(JSON.stringify(s))});c.appendChild(p);made=1}
 if(made&&document.documentElement.classList.contains('fvi-on'))show(true)};
document.addEventListener('click',e=>{if(e.target.closest?.('[data-tab],[data-jump-settings],[data-settings-tab],[data-action="rail-status"],[data-action^="notice-open"],[data-action="view-crash"]'))show(false)},true);
// VODKA's shortcuts that switch tab or find a setting reach its code without a click
document.addEventListener('keydown',e=>{if((e.ctrlKey||e.metaKey)&&/^[1-4kf]$/i.test(e.key)&&document.documentElement.classList.contains('fvi-on'))show(false)},true);
new MutationObserver(ensure).observe(document,{childList:true,subtree:true,attributes:true,attributeFilter:['aria-selected']});ensure();window.fviSettings?.('{}')})()"#;

/// Opens the DevTools port on the launcher's WebView2 and returns it. Keeps Tauri's own default flags, which this variable replaces.
pub fn prepare(cmd: &mut Command) -> Option<u16> {
    let port = TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port();
    cmd.env("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", format!("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"));
    Some(port)
}

/// Waits (in the background) for the launcher's page and puts the logo in; with `play` (until when to try), then presses its Play button,
/// so the game starts with exactly the settings picked in VODKA. FVI Settings tab changes go to `on_change(discord, tray, dbk)`.
pub fn spawn(port: u16, play: Option<Instant>, on_change: impl Fn(bool, bool, bool) + Send + 'static) {
    std::thread::spawn(move || { let _ = apply(port, play, &on_change); });
}

/// Clicks VODKA's Play (#topbar-launch, checked on 0.8.1) once the page has it enabled; true if clicked within __WAIT__ ms.
/// While a game or shader job runs, the same button (.is-running) stops it: never click that.
/// On a retry (__RETRY__), Prepare & play being off means VODKA is installing runtimes for the first click: pressing again would cut that short.
const PLAY: &str = "new Promise(r=>{const t0=Date.now();if(__RETRY__&&document.getElementById('prepare-play')?.disabled)return r(false);const f=()=>{const b=document.getElementById('topbar-launch');\
if(b&&!b.disabled&&!b.classList.contains('is-running')){b.click();r(true)}else if(Date.now()-t0>__WAIT__)r(false);else setTimeout(f,200)};f()})";

/// Presses Play until the game runs (3 tries, until `deadline`: then main.rs shows the launcher and it's the user's turn). The launcher runs vodka.exe for its own checks as it opens, and
/// refuses Play ("already in use") while one runs: so each try first waits for 2 s without any vodka.exe.
fn play(ws: &WebSocket, deadline: Instant) -> Option<()> {
    for id in 1..4 {
        let mut quiet = Instant::now();
        while quiet.elapsed() < Duration::from_secs(2) {
            if Instant::now() > deadline { return None; }
            if !crate::procs::find("vodka.exe").is_empty() { quiet = Instant::now(); }
            std::thread::sleep(Duration::from_millis(200));
        }
        let r = ws.call(id, "Runtime.evaluate", json!({ "expression": PLAY.replace("__RETRY__", if id > 1 { "true" } else { "false" }).replace("__WAIT__", &deadline.saturating_duration_since(Instant::now()).as_millis().min(20_000).to_string()), "awaitPromise": true, "returnByValue": true }))?;
        if r["result"]["result"]["value"] != true { return None; }
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if crate::procs::find_game().is_some() { return Some(()); }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    None
}

/// The script that adds our style once the page has a <head> (in time for the splash), and again after VODKA's own, so ours wins; the root's fvi-dbk class picks the DBK logo
fn script() -> String {
    format!(
        "(()=>{{const add=()=>{{if(document.getElementById('faithfulvi-skin'))return;\
const u=URL.createObjectURL(new Blob([new Uint8Array({bytes})],{{type:'image/png'}})),k=URL.createObjectURL(new Blob([{dbk}],{{type:'image/svg+xml'}}));\
const s=document.createElement('style');s.id='faithfulvi-skin';s.textContent=`:root{{--fvi-logo:url(${{u}})}}:root.fvi-dbk{{--fvi-logo:url(${{k}})}}`+{css};document.head.appendChild(s);\
document.documentElement.classList.toggle('fvi-dbk',{is_dbk});document.addEventListener('DOMContentLoaded',()=>document.head.appendChild(s))}};\
document.head?add():new MutationObserver((_,o)=>{{if(document.head){{o.disconnect();add()}}}}).observe(document,{{childList:true,subtree:true}})}})();{tab}",
        bytes = serde_json::to_string(LOGO).unwrap(),
        is_dbk = Settings::load().dbk_logo,
        dbk = serde_json::to_string(std::str::from_utf8(DBK).unwrap()).unwrap(),
        css = serde_json::to_string(CSS).unwrap(),
        tab = TAB_JS.replace("__FVI__", &json!({
            "tab": t("fvi.tab"), "version": common::VERSION,
            "discord": t("flyout.discord"), "discord2": t("flyout.discord_caption"),
            "tray": t("flyout.tray"), "tray2": t("flyout.tray_caption"),
            "logo": t("fvi.logo"), "logo2": t("fvi.logo_caption"),
        }).to_string())
    )
}

fn apply(port: u16, play: Option<Instant>, on_change: &dyn Fn(bool, bool, bool)) -> Option<()> {
    // The launcher needs a few seconds to open its page; it never opens one if it handed over to a launcher already running
    let deadline = Instant::now() + Duration::from_secs(20);
    let path = loop {
        if let Some(p) = page_path(port) { break p; }
        if Instant::now() > deadline { return None; }
        std::thread::sleep(Duration::from_millis(250));
    };
    let ws = WebSocket::open(port, &path)?;
    // Reloading while the launcher is still navigating to its page would cancel that and leave it blank: wait for it
    let loaded = json!({ "expression": "location.href.startsWith('http')&&document.readyState==='complete'", "returnByValue": true });
    for id in 100.. {
        if ws.call(id, "Runtime.evaluate", loaded.clone())?["result"]["result"]["value"] == true { break; }
        if Instant::now() > deadline + Duration::from_secs(20) { return None; }
        std::thread::sleep(Duration::from_millis(250));
    }
    // The launcher's CSP blocks images that aren't its own: bypass it, then reload so the new page loads without it
    ws.call(1, "Page.enable", json!({}))?;
    ws.call(2, "Page.setBypassCSP", json!({ "enabled": true }))?;
    // A binding reaches pages loaded later (the reload below) only with Runtime enabled
    ws.call(5, "Runtime.enable", json!({}))?;
    ws.call(6, "Runtime.addBinding", json!({ "name": "fviSettings" }))?;
    ws.call(3, "Page.addScriptToEvaluateOnNewDocument", json!({ "source": script() }))?;
    ws.send(&json!({ "id": 4, "method": "Page.reload" }).to_string())?;
    let mut play = play;
    // Stay attached while the launcher runs, for the FVI Settings tab: "{}" asks for the settings, {discord, tray, dbk} sets them
    loop {
        let m = ws.recv()?;
        // Play over a connection of its own: it waits for replies, and would miss the tab's messages on this one
        if m["method"] == "Page.loadEventFired" {
            if let Some(deadline) = play.take() {
                let path = path.clone();
                std::thread::spawn(move || WebSocket::open(port, &path).and_then(|ws| self::play(&ws, deadline)));
            }
        }
        if m["method"] != "Runtime.bindingCalled" || m["params"]["name"] != "fviSettings" { continue; }
        let Ok(v) = serde_json::from_str::<Value>(m["params"]["payload"].as_str().unwrap_or("")) else { continue };
        if let (Some(d), Some(tr), Some(k)) = (v["discord"].as_bool(), v["tray"].as_bool(), v["dbk"].as_bool()) {
            on_change(d, tr, k);
        } else {
            let s = Settings::load();
            let expr = format!("window.fviShow({})", json!({ "discord": s.discord, "tray": s.tray_launcher, "dbk": s.dbk_logo }));
            ws.send(&json!({ "id": 0, "method": "Runtime.evaluate", "params": { "expression": expr } }).to_string())?;
        }
    }
}

/// "/devtools/page/<id>" of the launcher's page, from the DevTools port's /json list
fn page_path(port: u16) -> Option<String> {
    let handles = request(port, "/json", false)?;
    let (mut body, mut buf) = (Vec::new(), vec![0u8; 16 * 1024]);
    loop {
        let mut n = 0u32;
        if unsafe { WinHttpReadData(handles[0].0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) } == 0 { return None; }
        if n == 0 { break; }
        body.extend_from_slice(&buf[..n as usize]);
    }
    let list: Value = serde_json::from_slice(&body).ok()?;
    // not the about:blank WebView2 shows first: reloading that would cancel the launcher loading its own page
    let url = list.as_array()?.iter().find(|p| p["type"] == "page" && p["url"] != "about:blank")?["webSocketDebuggerUrl"].as_str()?;
    Some(url.split_once(&format!(":{port}"))?.1.to_string())
}

/// A GET to the DevTools port, answered; returns [request, connection, session] (drop in that order).
/// DevTools' HTTP server doesn't answer a bare HTTP/1.0 request, so this goes through WinHTTP too.
fn request(port: u16, path: &str, websocket: bool) -> Option<[H; 3]> {
    unsafe {
        let session = h(WinHttpOpen(wide("FaithfulVI").as_ptr(), WINHTTP_ACCESS_TYPE_NO_PROXY, std::ptr::null(), std::ptr::null(), 0))?;
        WinHttpSetTimeouts(session.0, 3000, 3000, 3000, if websocket { 0 } else { 15000 });  // the socket idles while the launcher is open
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
        assert!(s.starts_with("(()=>{") && s.contains("new Uint8Array([137,80,78,71") && s.contains(".wordmark>*"));
        assert!(s.contains("const D={") && !s.contains("__FVI__") && s.contains("fviSettings") && s.contains("image/svg+xml"));
    }

    /// Needs a launcher started with the DevTools port: FVI_PORT=<port> cargo test -p PlayGTAVI -- --ignored skin
    #[test]
    #[ignore]
    fn skins_running_launcher() {
        let port: u16 = std::env::var("FVI_PORT").unwrap().parse().unwrap();
        let path = super::page_path(port).expect("page list");
        let ws = super::WebSocket::open(port, &path).expect("websocket");
        assert!(ws.call(1, "Runtime.evaluate", serde_json::json!({ "expression": "1+1" })).is_some(), "call");
        super::apply(port, None, &|d, t, k| println!("discord {d} tray {t} dbk {k}"));  // returns when the launcher closes
    }
}
