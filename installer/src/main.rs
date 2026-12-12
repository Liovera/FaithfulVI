//! FaithfulVI setup: puts PlayGTAVI.exe and the title mod (mods\faithfulvi_title.dll) into the GTA VI
//! game folder, and makes "Grand Theft Auto VI" shortcuts to PlayGTAVI.exe. Per-user install, no admin needed.
//! The uninstaller copy lives in %LOCALAPPDATA%\Programs\FaithfulVI, to keep the game folder clean.
//!   setup.exe              install
//!   setup.exe /uninstall   remove (registered in Apps & features as "Grand Theft Auto VI")
//!   setup.exe /test <dir>  headless install with <dir> as the game folder, shortcut there too, no registry
//!   /tr or /en             force Turkish or English (default: the Windows display language)
#![windows_subsystem = "windows"]
use common::{t, Settings, DEFAULT_VODKA, GAME_NAME, PRODUCT, VERSION};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

slint::include_modules!();

type R<T> = Result<T, Box<dyn std::error::Error>>;

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\GTAVI-VodkaLauncher";
const GAME_EXE: &str = "game_scarlett_master.exe";
const MOD_FILE: &str = "faithfulvi_title.dll";
/// What we put in the game folder (path, contents); uninstall removes these again
const FILES: [(&str, &[u8]); 2] = [
    ("PlayGTAVI.exe", include_bytes!("../../target/release/PlayGTAVI.exe")),
    (r"mods\faithfulvi_title.dll", include_bytes!("../../target/release/faithfulvi_title.dll")),
];
/// Left by older versions: 1.x's PowerShell script, and the mod's name before FaithfulVI
const LEGACY: [&str; 2] = ["discord_presence.ps1", r"mods\liovera_title.dll"];
const OLD_PRODUCT: &str = "Liovera GTA VI Launcher";

fn uninstaller_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs").join(PRODUCT)
}
fn desktop_lnk() -> PathBuf { shell::known_folder(&windows::Win32::UI::Shell::FOLDERID_Desktop).join(format!("{GAME_NAME}.lnk")) }
fn start_lnk() -> PathBuf { shell::known_folder(&windows::Win32::UI::Shell::FOLDERID_Programs).join(format!("{GAME_NAME}.lnk")) }

/// Deleting something that's already gone is fine
fn remove(p: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(p) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e), _ => Ok(()) }
}

// ---------- install / uninstall ----------

fn do_install(game_dir: &Path, vodka: &str, shortcuts: &[PathBuf], register: bool) -> R<()> {
    std::fs::create_dir_all(game_dir.join("mods"))?;
    for (name, bytes) in FILES { std::fs::write(game_dir.join(name), bytes)?; }
    for name in LEGACY { remove(&game_dir.join(name))?; }
    // PlayGTAVI.exe finds this PC's VODKA launcher here
    let mut s = Settings::load();
    s.vodka_launcher = vodka.to_string();
    s.save()?;

    let play = game_dir.join("PlayGTAVI.exe");
    for lnk in shortcuts { shell::make_shortcut(lnk, &play, game_dir)?; }

    if register {
        let _ = std::fs::remove_dir_all(uninstaller_dir().with_file_name(OLD_PRODUCT));  // uninstaller from before the rename
        std::fs::create_dir_all(uninstaller_dir())?;
        let exe = uninstaller_dir().join("Setup.exe");
        let me = std::env::current_exe()?;
        if !me.to_string_lossy().eq_ignore_ascii_case(&exe.to_string_lossy()) { std::fs::copy(&me, &exe)?; }
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(UNINSTALL_KEY)?;
        k.set_value("DisplayName", &GAME_NAME)?;  // matches the shortcuts: "Grand Theft Auto VI" in Apps & features
        k.set_value("DisplayVersion", &VERSION)?;
        k.set_value("DisplayIcon", &play.to_string_lossy().as_ref())?;
        k.set_value("InstallLocation", &game_dir.to_string_lossy().as_ref())?;
        k.set_value("UninstallString", &format!("\"{}\" /uninstall", exe.display()))?;
        k.set_value("Publisher", &"Liovera")?;
        k.set_value("NoModify", &1u32)?;
        k.set_value("NoRepair", &1u32)?;
    }
    Ok(())
}

fn do_uninstall() -> R<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(game_dir) = hkcu.open_subkey(UNINSTALL_KEY).and_then(|k| k.get_value::<String, _>("InstallLocation")) {
        let game_dir = PathBuf::from(game_dir);
        let play = game_dir.join("PlayGTAVI.exe");
        for lnk in [desktop_lnk(), start_lnk()] {
            // leave shortcuts the user repointed
            if lnk.exists() && shell::shortcut_target(&lnk).is_some_and(|t| t.eq_ignore_ascii_case(&play.to_string_lossy())) { remove(&lnk)?; }
        }
        for (name, _) in FILES { remove(&game_dir.join(name))?; }
        for name in LEGACY { remove(&game_dir.join(name))?; }
        let _ = std::fs::remove_dir(game_dir.join("mods"));  // only if empty
    }
    // PlayGTAVI.exe also copies the title mod into VODKA's own mods folder (VODKA 0.7.0+)
    if let Some(dir) = common::vodka_mods_dir() {
        for f in [MOD_FILE, "liovera_title.dll"] {
            remove(&dir.join(f))?;
            remove(&dir.join(format!("{f}.disabled")))?;
        }
    }
    let _ = std::fs::remove_dir_all(common::settings_dir());
    let _ = std::fs::remove_dir_all(common::old_settings_dir());
    let _ = hkcu.delete_subkey_all(UNINSTALL_KEY);
    // Setup.exe can't delete itself while running: cmd removes it and its folder after we exit
    use std::os::windows::process::CommandExt;
    std::process::Command::new("cmd.exe")
        .raw_arg(format!("/c timeout /t 2 /nobreak >nul & rd /s /q \"{}\"", uninstaller_dir().display()))
        .creation_flags(0x0800_0000)  // CREATE_NO_WINDOW
        .spawn()?;
    Ok(())
}

/// The game folder VODKA is set up with, if it still holds the game
fn find_game_dir() -> Option<PathBuf> {
    common::vodka_setting("gameDir").map(PathBuf::from).filter(|d| d.join(GAME_EXE).exists())
}

// ---------- UI ----------

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "/tr") { common::force_tr(true); }
    if args.iter().any(|a| a == "/en") { common::force_tr(false); }
    args.retain(|a| a != "/tr" && a != "/en");

    if args.len() > 1 && args[0] == "/test" {
        let dir = PathBuf::from(&args[1]);
        if let Err(e) = do_install(&dir, DEFAULT_VODKA, &[dir.join(format!("{GAME_NAME}.lnk"))], false) {
            let _ = std::fs::write(dir.join("error.txt"), e.to_string());
            std::process::exit(1);
        }
        return;
    }
    let ui = SetupWindow::new().unwrap();
    ui.set_dark(common::dark_mode());
    ui.set_window_title(t("FaithfulVI Setup", "FaithfulVI Kurulumu").into());
    ui.set_secondary_text(t("Cancel", "İptal").into());
    ui.on_secondary({ let w = ui.as_weak(); move || { let _ = w.unwrap().hide(); } });
    if args.first().map(String::as_str) == Some("/uninstall") { uninstall_page(&ui) } else { install_page(&ui) }

    // Mica, once Slint has made the native window
    let _ = ui.show();
    let w = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(30), move || {
        let ui = w.unwrap();
        if let Some(h) = common::hwnd(ui.window()) {
            ui.set_backdrop(common::backdrop(h, 2, false));
            // Fixed-size dialog: no maximize button or resize border
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            unsafe {
                let st = GetWindowLongPtrW(h, GWL_STYLE);
                SetWindowLongPtrW(h, GWL_STYLE, st & !((WS_MAXIMIZEBOX | WS_THICKFRAME) as isize));
                SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
            }
        }
    });
    let _ = slint::run_event_loop();
}

fn finish(ui: &SetupWindow, heading: &str, icon: &str, msg: &str) {
    ui.set_heading(heading.into());
    ui.set_install_page(false);
    ui.set_error("".into());
    ui.set_msg_icon(icon.into());
    ui.set_msg(msg.into());
    ui.set_primary_text(t("Close", "Kapat").into());
    ui.set_secondary_visible(false);
    let w = ui.as_weak();
    ui.on_primary(move || { let _ = w.unwrap().hide(); });
}

fn uninstall_page(ui: &SetupWindow) {
    ui.set_heading(t("Remove launcher", "Başlatıcıyı kaldır").into());
    ui.set_sub(GAME_NAME.into());
    ui.set_install_page(false);
    ui.set_msg_icon("\u{E74D}".into());
    ui.set_msg(if common::is_tr() {
        format!("Bu işlem PlayGTAVI.exe'yi ve başlık modunu oyun klasöründen, {GAME_NAME} kısayollarını da kaldırır. VODKA ve oyun olduğu gibi kalır.")
    } else {
        format!("This removes PlayGTAVI.exe and the title mod from the game folder and the {GAME_NAME} shortcuts. VODKA and the game stay as they are.")
    }.into());
    ui.set_primary_text(t("Remove", "Kaldır").into());
    let w = ui.as_weak();
    ui.on_primary(move || {
        let ui = w.unwrap();
        match do_uninstall() {
            Ok(()) => finish(&ui, t("Removed", "Kaldırıldı"), "\u{E73E}", &format!("{PRODUCT} {}", t("has been removed.", "kaldırıldı."))),
            Err(e) => ui.set_error(e.to_string().into()),
        }
    });
}

fn install_page(ui: &SetupWindow) {
    ui.set_heading(PRODUCT.into());
    ui.set_sub(t("Discord activity, the VI logo and a tidy tray for VODKA.", "VODKA için Discord etkinliği, VI logosu ve düzenli bir sistem tepsisi.").into());
    ui.set_t_gamedir(t("GTA VI game folder", "GTA VI oyun klasörü").into());
    ui.set_t_vodka(t("VODKA launcher", "VODKA başlatıcısı").into());
    ui.set_t_browse(t("Browse…", "Gözat…").into());
    ui.set_t_desk(t("Desktop shortcut", "Masaüstü kısayolu").into());
    ui.set_t_start(t("Start menu shortcut", "Başlat menüsü kısayolu").into());
    ui.set_primary_text(t("Install", "Yükle").into());

    struct Paths { game: Option<PathBuf>, vodka: Option<PathBuf> }
    let vodka = Some(PathBuf::from(Settings::load().vodka_launcher)).filter(|p| p.exists())
        .or_else(|| Some(PathBuf::from(DEFAULT_VODKA)).filter(|p| p.exists()));
    let paths = Rc::new(RefCell::new(Paths { game: find_game_dir(), vodka }));
    let update = {
        let (w, paths) = (ui.as_weak(), paths.clone());
        move || {
            let ui = w.unwrap();
            let p = paths.borrow();
            let missing = |what: &str| if common::is_tr() { format!("Bulunamadı. {what} dosyasını seçin") } else { format!("Not found. Choose {what}") };
            ui.set_game_dir(p.game.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| missing(GAME_EXE)).into());
            ui.set_vodka(p.vodka.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| missing("vodka-launcher.exe")).into());
            ui.set_primary_enabled(p.game.is_some() && p.vodka.is_some());
        }
    };
    update();

    // Pick a file by its exact name (the dialog can only filter by extension, so check it after)
    let pick = |ui: &SetupWindow, title: String, filter: &str, want: &str| -> Option<PathBuf> {
        let f = rfd::FileDialog::new().set_title(title).add_filter(filter, &["exe"]).set_file_name(want)
            .set_parent(&ui.window().window_handle()).pick_file()?;
        if f.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(want)) { ui.set_error("".into()); return Some(f); }
        ui.set_error(if common::is_tr() { format!("{want} dosyasını seçin.") } else { format!("Choose {want}.") }.into());
        None
    };
    ui.on_browse_game({
        let (w, paths, update) = (ui.as_weak(), paths.clone(), update.clone());
        move || {
            let ui = w.unwrap();
            let title = if common::is_tr() { format!("GTA VI oyununu bulun ({GAME_EXE})") } else { format!("Find the GTA VI game ({GAME_EXE})") };
            if let Some(f) = pick(&ui, title, t("GTA VI game", "GTA VI oyunu"), GAME_EXE) {
                paths.borrow_mut().game = f.parent().map(Path::to_path_buf);
                update();
            }
        }
    });
    ui.on_browse_vodka({
        let (w, paths, update) = (ui.as_weak(), paths.clone(), update.clone());
        move || {
            let ui = w.unwrap();
            if let Some(f) = pick(&ui, t("Find vodka-launcher.exe", "vodka-launcher.exe dosyasını bulun").into(), t("VODKA launcher", "VODKA başlatıcısı"), "vodka-launcher.exe") {
                paths.borrow_mut().vodka = Some(f);
                update();
            }
        }
    });
    let w = ui.as_weak();
    ui.on_primary(move || {
        let ui = w.unwrap();
        let p = paths.borrow();
        let (Some(game), Some(vodka)) = (&p.game, &p.vodka) else { return };
        let mut links = Vec::new();
        if ui.get_desk() { links.push(desktop_lnk()); }
        if ui.get_start() { links.push(start_lnk()); }
        if let Err(e) = do_install(game, &vodka.to_string_lossy(), &links, true) { ui.set_error(e.to_string().into()); return; }
        ui.set_sub(format!("{PRODUCT} {}", t("is installed.", "yüklendi.")).into());
        let place = match (ui.get_desk(), ui.get_start()) {
            (true, true) => t("desktop or Start menu", "masaüstünden veya Başlat menüsünden"),
            (true, false) => t("desktop", "masaüstünden"),
            _ => t("Start menu", "Başlat menüsünden"),
        };
        let msg = if links.is_empty() {
            t("No shortcuts were made. Start PlayGTAVI.exe in the game folder to play.",
              "Kısayol oluşturulmadı. Oynamak için oyun klasöründeki PlayGTAVI.exe dosyasını çalıştırın.").to_string()
        } else if common::is_tr() { format!("{GAME_NAME} kısayolunu {place} açın.") } else { format!("Open {GAME_NAME} from your {place}.") };
        finish(&ui, t("Ready to play", "Oynamaya hazır"), "\u{E73E}", &msg);
    });
}

mod shell {
    //! Shortcuts and known folders through the Windows shell (COM)
    use std::path::{Path, PathBuf};
    use windows::core::{Interface, GUID, HSTRING};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;

    fn link() -> windows::core::Result<IShellLinkW> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
        }
    }

    pub fn make_shortcut(lnk: &Path, target: &Path, dir: &Path) -> windows::core::Result<()> {
        unsafe {
            let l = link()?;
            l.SetPath(&HSTRING::from(target.as_os_str()))?;
            l.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            l.SetIconLocation(&HSTRING::from(target.as_os_str()), 0)?;
            l.SetDescription(&HSTRING::from(common::GAME_NAME))?;  // hover text on the desktop / Start menu
            l.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk.as_os_str()), true)
        }
    }

    pub fn shortcut_target(lnk: &Path) -> Option<String> {
        unsafe {
            let l = link().ok()?;
            l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).ok()?;
            let mut buf = [0u16; 520];
            l.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
            Some(String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)]))
        }
    }

    pub fn known_folder(id: &GUID) -> PathBuf {
        unsafe {
            match SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) {
                Ok(p) => { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); PathBuf::from(s) }
                Err(_) => PathBuf::new(),
            }
        }
    }
}
