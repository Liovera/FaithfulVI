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

static TR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
/// Turkish when Windows' display language is Turkish
pub fn is_tr() -> bool {
    *TR.get_or_init(|| unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF == 0x1F)
}
/// Force a language (the setup's /tr and /en); only before the first t()
pub fn force_tr(tr: bool) { let _ = TR.set(tr); }
pub fn t<'a>(en: &'a str, tr: &'a str) -> &'a str { if is_tr() { tr } else { en } }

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
pub struct Settings { pub discord: bool, pub tray_launcher: bool, pub vodka_launcher: String, /** update the user said No to */ pub skip_update: String }

impl Settings {
    pub fn load() -> Settings {
        let v: Value = std::fs::read_to_string(settings_file())
            .or_else(|_| std::fs::read_to_string(old_settings_dir().join("settings.json")))
            .ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
        Settings {
            discord: v["discord"].as_bool().unwrap_or(true),
            tray_launcher: v["trayLauncher"].as_bool().unwrap_or(true),
            vodka_launcher: v["vodkaLauncher"].as_str().unwrap_or(DEFAULT_VODKA).to_string(),
            skip_update: v["skipUpdate"].as_str().unwrap_or_default().to_string(),
        }
    }
    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(settings_dir())?;
        let v = json!({ "discord": self.discord, "trayLauncher": self.tray_launcher, "vodkaLauncher": self.vodka_launcher, "skipUpdate": self.skip_update });
        std::fs::write(settings_file(), serde_json::to_string_pretty(&v).unwrap())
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
