//! Shared by PlayGTAVI.exe and the setup: language, settings, VODKA's config, message boxes, Fluent backdrops.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;

pub const PRODUCT: &str = "FaithfulVI";
pub const GAME_NAME: &str = "Grand Theft Auto VI";
pub const DEFAULT_VODKA: &str = r"C:\Program Files\vodka-win64\vodka-launcher.exe";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// GitHub repo the update check reads releases from
pub const REPO: &str = "Liovera/FaithfulVI";

pub mod net;

// ---------- text: lang\<code>.lang, embedded by build.rs ----------

include!(concat!(env!("OUT_DIR"), "/langs.rs"));
type Strings = std::collections::HashMap<&'static str, String>;
static LANG: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The Windows display language's ISO 639-1 code ("tr" for tr-TR)
fn system_lang() -> String {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut buf = [0u16; 85];
    let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, buf.as_mut_ptr(), 85, 0) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]).split('-').next().unwrap_or_default().to_lowercase()
}
/// Force a language (the setup's /tr, /en...); only before the first t(). False if there is no such lang file.
pub fn force_lang(code: &str) -> bool {
    LANGS.iter().any(|(c, _)| *c == code) && LANG.set(code.to_string()).is_ok()
}

/// "key = value" lines; # comments, \n for a line break
fn parse(src: &'static str) -> Strings {
    src.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim().replace("\\n", "\n")))
        .collect()
}
fn lang_file(code: &str) -> Strings { LANGS.iter().find(|(c, _)| *c == code).map(|(_, s)| parse(s)).unwrap_or_default() }

/// The text for a key in the current language, else English, else the key itself (so a missing one shows, not crashes)
pub fn t(key: &str) -> &'static str {
    static MAPS: std::sync::OnceLock<[Strings; 2]> = std::sync::OnceLock::new();
    let [ours, en] = MAPS.get_or_init(|| [lang_file(LANG.get_or_init(system_lang)), lang_file("en")]);
    ours.get(key).or_else(|| en.get(key)).map(String::as_str).unwrap_or_else(|| Box::leak(key.into()))
}

#[cfg(test)]
mod tests {
    /// Every t("key") in the source exists in en.lang, and no lang file has a key English lacks (a typo)
    #[test]
    fn lang_keys() {
        let en = super::lang_file("en");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for f in ["play/src/main.rs", "play/src/update.rs", "play/src/skin.rs", "installer/src/main.rs"] {
            let src = std::fs::read_to_string(root.join(f)).unwrap();
            let calls = src.match_indices("t(\"").filter(|(i, _)| !src[..*i].ends_with(|c: char| c.is_alphanumeric() || c == '_'));
            for key in calls.map(|(i, _)| src[i + 3..].split('"').next().unwrap()) {
                assert!(en.contains_key(key), "{f}: {key} is not in en.lang");
            }
        }
        for (code, _) in super::LANGS {
            for (key, text) in super::lang_file(code) {
                let Some(en_text) = en.get(key) else { panic!("{code}.lang: {key} is not in en.lang") };
                // the code fills {file}, {place}...: a translation must keep every one
                for slot in en_text.split('{').skip(1).filter_map(|s| s.split_once('}')).map(|(n, _)| format!("{{{n}}}")) {
                    assert!(text.contains(&slot), "{code}.lang: {key} lacks {slot}");
                }
            }
        }
        assert_eq!(super::lang_file("tr").len(), en.len(), "tr.lang is incomplete");
    }
}

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

/// MB_ICONINFORMATION 0x40, MB_ICONERROR 0x10, MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2 0x134; returns the button id
pub fn message(text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(GAME_NAME).as_ptr(), flags | 0x40000 /* topmost */) }
}

fn appdata() -> PathBuf { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()) }

// ---------- our settings: %APPDATA%\FaithfulVI\settings.json ----------

pub fn settings_dir() -> PathBuf { appdata().join(PRODUCT) }
/// Where versions before the FaithfulVI name kept settings (read once, removed by uninstall)
pub fn old_settings_dir() -> PathBuf { appdata().join("Liovera GTA VI Launcher") }
fn settings_file() -> PathBuf { settings_dir().join("settings.json") }

#[derive(Clone, Debug, PartialEq)]
pub struct Settings { pub discord: bool, pub tray_launcher: bool, pub vodka_launcher: String, /** the game was started through PlayGTAVI once: start it directly from now on */ pub played: bool, /** the outline logo is DBK, not VI */ pub dbk_logo: bool }

impl Settings {
    pub fn load() -> Settings {
        let v: Value = std::fs::read_to_string(settings_file())
            .or_else(|_| std::fs::read_to_string(old_settings_dir().join("settings.json")))
            .ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
        Settings {
            discord: v["discord"].as_bool().unwrap_or(true),
            tray_launcher: v["trayLauncher"].as_bool().unwrap_or(true),
            vodka_launcher: v["vodkaLauncher"].as_str().unwrap_or(DEFAULT_VODKA).to_string(),
            played: v["played"].as_bool().unwrap_or(false),
            dbk_logo: v["logo"] == "DBK",
        }
    }
    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(settings_dir())?;
        let v = json!({ "discord": self.discord, "trayLauncher": self.tray_launcher, "vodkaLauncher": self.vodka_launcher, "played": self.played, "logo": if self.dbk_logo { "DBK" } else { "VI" } });
        // Whole or not at all: a half-written file would load as defaults
        let tmp = settings_dir().join("settings.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap())?;
        std::fs::rename(tmp, settings_file())
    }
}

// ---------- VODKA's launcher settings ----------

pub fn vodka_config_path() -> PathBuf { appdata().join(r"app.skuza.vodka\launcher-config.json") }

/// A path from VODKA's launcher settings ("gameDir", "larpExe", "modsDir"), wherever it sits in the file
pub fn vodka_setting(key: &str) -> Option<String> {
    fn find<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
        match v {
            Value::Object(m) => m.get(key).and_then(Value::as_str).or_else(|| m.values().find_map(|c| find(c, key))),
            _ => None,
        }
    }
    let v: Value = serde_json::from_str(&std::fs::read_to_string(vodka_config_path()).ok()?).ok()?;
    find(&v, key).filter(|s| !s.is_empty()).map(str::to_string)
}

/// VODKA's own mods folder, beside vodka.exe: the only place VODKA 0.7.0+ loads mods from
pub fn vodka_mods_dir() -> Option<PathBuf> {
    vodka_setting("larpExe").and_then(|e| Path::new(&e).parent().map(|p| p.join("mods")))
}

// ---------- Fluent window backdrops (Windows 11 22H2+) ----------

pub fn hwnd(w: &slint::Window) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn dark_mode() -> bool {
    let mut v = 1u32;
    let mut n = 4u32;
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    unsafe {
        windows_sys::Win32::System::Registry::RegGetValueW(
            windows_sys::Win32::System::Registry::HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(),
            windows_sys::Win32::System::Registry::RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut u32 as _, &mut n);
    }
    v == 0
}

/// Mica (2) for app windows, acrylic (3) for flyouts. True when the backdrop took, so the UI should draw transparent.
pub fn backdrop(h: HWND, kind: i32, rounded: bool) -> bool {
    unsafe {
        let set = |attr: u32, v: i32| DwmSetWindowAttribute(h, attr, &v as *const i32 as _, 4);
        set(20, dark_mode() as i32);  // dark frame
        if rounded {
            set(33, 2);  // rounded corners on a frameless window
            // A frameless window keeps WS_SYSMENU: with the frame extended below, DWM would draw a close button
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            let st = GetWindowLongPtrW(h, GWL_STYLE);
            SetWindowLongPtrW(h, GWL_STYLE, st & !((WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CAPTION) as isize));
        }
        if set(38, kind) != 0 { return false; }
        let m = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        DwmExtendFrameIntoClientArea(h, &m);
        true
    }
}
