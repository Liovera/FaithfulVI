//! FaithfulVI setup: puts PlayGTAVI.exe and the title mod (mods\faithfulvi_title.dll) into the GTA VI
//! game folder, and makes "Grand Theft Auto VI" shortcuts to PlayGTAVI.exe. Per-user install, no admin needed.
//! The uninstaller copy lives in %LOCALAPPDATA%\Programs\FaithfulVI, to keep the game folder clean.
//!   setup.exe              install
//!   setup.exe /uninstall   remove (registered in Apps & features as "Grand Theft Auto VI")
//!   setup.exe /test <dir>  headless install with <dir> as the game folder, shortcut there too, no registry
//!   /<code>                force a language from lang\<code>.lang, e.g. /tr or /en (default: the Windows display language)
#![windows_subsystem = "windows"]
use common::{t, Settings, DEFAULT_VODKA, GAME_NAME, PRODUCT, VERSION};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

slint::include_modules!();

type R<T> = Result<T, Box<dyn std::error::Error>>;

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\GTAVI-VodkaLauncher";
const GAME_EXE: &str = "game_scarlett_master.exe";
const MOD_FILE: &str = "faithfulvi_title.dll";
const VODKA_EXE: &str = "vodka-launcher.exe";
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

fn do_uninstall(wipe_game: bool) -> R<()> {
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
        // only a folder that still holds the game, so a stale registry path can't wipe something else; never a whole drive
        if wipe_game && game_dir.parent().is_some() && game_dir.join(GAME_EXE).exists() { std::fs::remove_dir_all(&game_dir)?; }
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
    Ok(())
}

/// Setup.exe can't delete itself while running: cmd removes it and its folder once we have exited
fn remove_uninstaller() {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/c timeout /t 2 /nobreak >nul & rd /s /q \"{}\"", uninstaller_dir().display()))
        .creation_flags(0x0800_0000)  // CREATE_NO_WINDOW
        .spawn();
}

/// The game folder VODKA is set up with, or our last install's, if it still holds the game
fn find_game_dir() -> Option<PathBuf> {
    let prev = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL_KEY).and_then(|k| k.get_value::<String, _>("InstallLocation")).ok();
    common::vodka_setting("gameDir").into_iter().chain(prev).map(PathBuf::from).find(|d| d.join(GAME_EXE).exists())
}

/// The VODKA launcher from our settings, beside VODKA's vodka.exe, or at its default install path
fn find_vodka() -> Option<PathBuf> {
    let beside_larp = common::vodka_setting("larpExe").and_then(|e| Some(Path::new(&e).parent()?.join(VODKA_EXE)));
    [Some(PathBuf::from(Settings::load().vodka_launcher)), beside_larp, Some(PathBuf::from(DEFAULT_VODKA))]
        .into_iter().flatten().find(|p| p.exists())
}

/// Breadth-first walk of the fixed drives for these file names (shallowest hit wins); stops once all are found.
/// Skips Windows, $Recycle.Bin and links (junctions loop). shortcut: 7 folders deep, raise it if games sit deeper.
fn search_drives(names: &[&str]) -> Vec<Option<PathBuf>> {
    let mut found = vec![None; names.len()];
    let mut level: Vec<PathBuf> = (b'A'..=b'Z').map(|c| format!("{}:\\", c as char))
        .filter(|d| unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&windows::core::HSTRING::from(d.as_str())) } == 3)  // DRIVE_FIXED
        .map(PathBuf::from).collect();
    for _ in 0..7 {
        let mut next = Vec::new();
        for dir in &level {
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            for e in rd.flatten() {
                let (Ok(ft), name) = (e.file_type(), e.file_name()) else { continue };
                let name = name.to_string_lossy();
                if ft.is_dir() {
                    if !name.starts_with('$') && !name.eq_ignore_ascii_case("Windows") && name != "System Volume Information" { next.push(e.path()); }
                } else if ft.is_file() {
                    for (i, want) in names.iter().enumerate() {
                        if found[i].is_none() && name.eq_ignore_ascii_case(want) { found[i] = Some(e.path()); }
                    }
                }
            }
            if found.iter().all(Option::is_some) { return found; }
        }
        level = next;
    }
    found
}

// ---------- UI ----------

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    args.retain(|a| !a.strip_prefix('/').is_some_and(common::force_lang));  // /tr, /en...: a lang file's code

    if args.len() > 1 && args[0] == "/test" {
        let dir = PathBuf::from(&args[1]);
        if let Err(e) = do_install(&dir, DEFAULT_VODKA, &[dir.join(format!("{GAME_NAME}.lnk"))], false) {
            let _ = std::fs::write(dir.join("error.txt"), e.to_string());
            std::process::exit(1);
        }
        return;
    }
    // /update <game folder>: PlayGTAVI's auto-update. Silent reinstall over the old files, then start it again.
    if args.len() > 1 && args[0] == "/update" {
        let dir = PathBuf::from(&args[1]);
        let vodka = Settings::load().vodka_launcher;
        // PlayGTAVI.exe quits right after starting us: retry until its exe is free to overwrite
        let mut r = do_install(&dir, &vodka, &[], true);
        for _ in 0..30 {
            if r.is_ok() { break; }
            std::thread::sleep(Duration::from_millis(500));
            r = do_install(&dir, &vodka, &[], true);
        }
        if let Err(e) = r { common::message(&format!("{}\n\n{e}", t("update.install_failed")), 0x30); }
        let _ = std::process::Command::new(dir.join("PlayGTAVI.exe")).arg("/updated").current_dir(&dir).spawn();
        return;
    }
    let ui = SetupWindow::new().unwrap();
    ui.set_dark(common::dark_mode());
    ui.set_window_title(t("setup.title").into());
    ui.set_secondary_text(t("setup.cancel").into());
    ui.on_secondary({ let w = ui.as_weak(); move || { let _ = w.unwrap().hide(); } });
    // anywhere in args: a /code with no lang file stays there
    let removed = std::rc::Rc::new(std::cell::Cell::new(false));
    if args.iter().any(|a| a == "/uninstall") { uninstall_page(&ui, removed.clone()) } else { install_page(&ui) }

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
    if removed.get() { remove_uninstaller(); }
}

fn finish(ui: &SetupWindow, heading: &str, icon: &str, msg: &str) {
    ui.set_heading(heading.into());
    ui.set_install_page(false);
    ui.set_t_wipe("".into());
    ui.set_error("".into());
    ui.set_msg_icon(icon.into());
    ui.set_msg(msg.into());
    ui.set_primary_text(t("setup.close").into());
    ui.set_secondary_visible(false);
    let w = ui.as_weak();
    ui.on_primary(move || { let _ = w.unwrap().hide(); });
}

fn uninstall_page(ui: &SetupWindow, removed: std::rc::Rc<std::cell::Cell<bool>>) {
    ui.set_heading(t("uninstall.heading").into());
    ui.set_sub(GAME_NAME.into());
    ui.set_install_page(false);
    ui.set_msg_icon("\u{E74D}".into());
    ui.set_msg(t("uninstall.body").into());
    ui.set_primary_text(t("uninstall.button").into());
    ui.set_t_wipe(t("uninstall.wipe_game").into());
    ui.set_t_wipe_warn(t("uninstall.wipe_game_warn").into());
    let w = ui.as_weak();
    ui.on_primary(move || {
        let ui = w.unwrap();
        match do_uninstall(ui.get_wipe()) {
            Ok(()) => { removed.set(true); finish(&ui, t("uninstall.done_heading"), "\u{E73E}", t("uninstall.done")) }
            Err(e) => ui.set_error(e.to_string().into()),
        }
    });
}

fn install_page(ui: &SetupWindow) {
    ui.set_heading(PRODUCT.into());
    ui.set_sub(t("install.sub").into());
    ui.set_t_gamedir(t("install.game_folder").into());
    ui.set_t_vodka(t("install.vodka").into());
    ui.set_t_browse(t("install.browse").into());
    ui.set_t_desk(t("install.desktop_shortcut").into());
    ui.set_t_start(t("install.start_shortcut").into());
    ui.set_primary_text(t("install.button").into());

    struct Paths { game: Option<PathBuf>, vodka: Option<PathBuf>, searching: bool }
    let (game, vodka) = (find_game_dir(), find_vodka());
    let searching = game.is_none() || vodka.is_none();
    let paths = Arc::new(Mutex::new(Paths { game, vodka, searching }));
    let update = {
        let (w, paths) = (ui.as_weak(), paths.clone());
        move || {
            let ui = w.unwrap();
            let p = paths.lock().unwrap();
            let missing = |what: &str| t(if p.searching { "install.searching" } else { "install.not_found" }).replace("{file}", what);
            ui.set_game_dir(p.game.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| missing(GAME_EXE)).into());
            // No VODKA once the search is done: Install puts it in its default folder
            let vodka = match &p.vodka {
                Some(f) => f.display().to_string(),
                None if p.searching => missing(VODKA_EXE),
                None => t("install.vodka_will_install").replace("{dir}", &vodka_default_dir().display().to_string()),
            };
            ui.set_vodka(vodka.into());
            ui.set_primary_enabled(p.game.is_some() && (p.vodka.is_some() || !p.searching));
        }
    };
    update();
    // Not where VODKA or a past install said: look on the drives without freezing the window
    if searching {
        let (paths, update) = (paths.clone(), update.clone());
        std::thread::spawn(move || {
            let mut hits = search_drives(&[GAME_EXE, VODKA_EXE]).into_iter();
            let (game, vodka) = (hits.next().flatten(), hits.next().flatten());
            let _ = slint::invoke_from_event_loop(move || {
                {
                    let mut p = paths.lock().unwrap();
                    p.searching = false;
                    // a folder the user browsed to meanwhile wins
                    if p.game.is_none() { p.game = game.and_then(|f| f.parent().map(Path::to_path_buf)); }
                    if p.vodka.is_none() { p.vodka = vodka; }
                }
                update();
            });
        });
    }

    // Pick a file by its exact name (the dialog can only filter by extension, so check it after)
    let pick = |ui: &SetupWindow, title: String, filter: &str, want: &str| -> Option<PathBuf> {
        let f = rfd::FileDialog::new().set_title(title).add_filter(filter, &["exe"]).set_file_name(want)
            .set_parent(&ui.window().window_handle()).pick_file()?;
        if f.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(want)) { ui.set_error("".into()); return Some(f); }
        ui.set_error(t("install.choose_file").replace("{file}", want).into());
        None
    };
    ui.on_browse_game({
        let (w, paths, update) = (ui.as_weak(), paths.clone(), update.clone());
        move || {
            let ui = w.unwrap();
            let title = t("install.find_game").replace("{file}", GAME_EXE);
            if let Some(f) = pick(&ui, title, t("install.game_filter"), GAME_EXE) {
                paths.lock().unwrap().game = f.parent().map(Path::to_path_buf);
                update();
            }
        }
    });
    ui.on_browse_vodka({
        let (w, paths, update) = (ui.as_weak(), paths.clone(), update.clone());
        move || {
            let ui = w.unwrap();
            if let Some(f) = pick(&ui, t("install.find_vodka").into(), t("install.vodka"), "vodka-launcher.exe") {
                paths.lock().unwrap().vodka = Some(f);
                update();
            }
        }
    });
    let w = ui.as_weak();
    ui.on_primary(move || {
        let ui = w.unwrap();
        let p = paths.lock().unwrap();
        let Some(game) = p.game.clone() else { return };
        if let Some(vodka) = &p.vodka { return install(&ui, &game, vodka); }
        // No VODKA: download its latest release into its default folder first, off the UI thread
        ui.set_primary_enabled(false);
        ui.set_error("".into());
        ui.set_sub(t("install.vodka_installing").into());
        let (w, paths) = (ui.as_weak(), paths.clone());
        std::thread::spawn(move || {
            let ok = install_vodka();
            let _ = slint::invoke_from_event_loop(move || {
                let ui = w.unwrap();
                ui.set_sub(t("install.sub").into());
                ui.set_primary_enabled(true);
                if !ok { ui.set_error(t("install.vodka_failed").into()); return; }
                let vodka = vodka_default_dir().join(VODKA_EXE);
                paths.lock().unwrap().vodka = Some(vodka.clone());
                ui.set_vodka(vodka.display().to_string().into());
                install(&ui, &game, &vodka);
            });
        });
    });
}

/// VODKA's default install folder, where the setup puts it when this PC has none
fn vodka_default_dir() -> PathBuf { Path::new(DEFAULT_VODKA).parent().unwrap().to_path_buf() }

/// Downloads VODKA's newest release zip and unpacks it into its default folder (UAC prompt for Program Files)
fn install_vodka() -> bool {
    use common::net::{get, latest, unzip, VODKA_REPO, VODKA_ZIP};
    let Some(u) = latest(VODKA_REPO, "0.0.0", |n| n == VODKA_ZIP) else { return false };
    let zip = std::env::temp_dir().join(&u.file);
    let ok = std::fs::File::create(&zip).ok().and_then(|mut f| get(&u.url, "", 30_000, &mut f)).is_some()
        && unzip(&zip, &vodka_default_dir())
        && vodka_default_dir().join(VODKA_EXE).exists();
    let _ = std::fs::remove_file(&zip);
    ok
}

/// Installs FaithfulVI into `game` with the chosen shortcuts, then shows the done page (or the error)
fn install(ui: &SetupWindow, game: &Path, vodka: &Path) {
    let mut links = Vec::new();
    if ui.get_desk() { links.push(desktop_lnk()); }
    if ui.get_start() { links.push(start_lnk()); }
    if let Err(e) = do_install(game, &vodka.to_string_lossy(), &links, true) { ui.set_error(e.to_string().into()); return; }
    ui.set_sub(t("install.done_sub").into());
    let place = match (ui.get_desk(), ui.get_start()) {
        (true, true) => t("install.place_both"),
        (true, false) => t("install.place_desktop"),
        _ => t("install.place_start"),
    };
    let msg = if links.is_empty() {
        t("install.no_shortcuts").to_string()
    } else { t("install.open_from").replace("{place}", place) };
    finish(ui, t("install.ready"), "\u{E73E}", &msg);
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
