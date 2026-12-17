//! PlayGTAVI.exe: opens the VODKA launcher, and while VODKA runs the game:
//!  - hides the launcher in the tray ("Grand Theft Auto VI" icon; left click opens the settings flyout)
//!  - tray menu: show launcher, stop game, exit game and launcher, settings flyout
//!  - Discord activity "Grand Theft Auto VI"
//! It also gives the launcher the VI logo and a pink theme (skin.rs), and puts the title mod (faithfulvi_title.dll) into VODKA's mods folder before each launch.
//! Quits once the launcher is closed and no game runs.
#![windows_subsystem = "windows"]
use common::{t, wide, Settings, GAME_NAME};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod discord;
mod procs;
mod skin;
mod update;

slint::include_modules!();

const MOD_FILE: &str = "faithfulvi_title.dll";

thread_local! {
    /// When the flyout last closed itself on losing focus
    static FLYOUT_CLOSED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// Shared with the Discord thread
pub struct Shared { pub game: Option<(u32, i64)>, pub discord: bool }

struct Playing {
    game: procs::Proc,
    launcher_hwnd: HWND,
    launcher_shown: bool,
    _tray: TrayIcon,
    show_item: MenuItem,
    ids: [tray_icon::menu::MenuId; 4],
}

fn main() {
    // PlayGTAVI.exe /settings: just the settings flyout (for checking it without starting the game)
    if std::env::args().any(|a| a.eq_ignore_ascii_case("/settings")) {
        let s = Settings::load();
        let shared = Arc::new(Mutex::new(Shared { game: None, discord: s.discord }));
        let flyout = Flyout::new().unwrap();
        setup_flyout(&flyout, &Rc::new(RefCell::new(s)), &shared, &Rc::default());
        show_flyout(&flyout, procs::find_game().is_some());
        let _ = slint::run_event_loop();  // ends when the flyout closes
        return;
    }
    // VODKA runs the game inside vodka.exe, so any vodka.exe means the game is up
    if !procs::find("vodka.exe").is_empty() {
        common::message(t("play.already_running"), 0x40);
        return;
    }
    // A newer release? Its setup replaces this exe, so quit for it
    if update::offer() { return; }
    let settings = Settings::load();
    place_title_mod();
    let vodka = PathBuf::from(&settings.vodka_launcher);
    let mut cmd = std::process::Command::new(&vodka);
    cmd.current_dir(vodka.parent().unwrap_or(Path::new(".")));
    let skin_port = skin::prepare(&mut cmd);
    let launcher = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            common::message(&format!("{}\n{}\n\n{e}", t("play.vodka_open_failed"), vodka.display()), 0x10);
            return;
        }
    };
    let launcher = Rc::new(RefCell::new(launcher));
    // VODKA may restart itself (update) or hand over to an already open launcher: any copy still running counts
    let launcher_exe = vodka.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    let shared = Arc::new(Mutex::new(Shared { game: None, discord: settings.discord }));
    discord::spawn(shared.clone());

    let flyout = Flyout::new().unwrap();
    let playing: Rc<RefCell<Option<Playing>>> = Rc::default();
    let settings_rc = Rc::new(RefCell::new(settings.clone()));
    setup_flyout(&flyout, &settings_rc, &shared, &playing);
    // The launcher's FVI Settings tab changes settings just as the flyout's toggles do
    if let Some(port) = skin_port {
        let fw = flyout.as_weak();
        skin::spawn(port, move |discord, tray| {
            let _ = fw.upgrade_in_event_loop(move |f| { f.set_discord(discord); f.set_tray(tray); f.invoke_changed(); });
        });
    }

    let timer = slint::Timer::default();
    let mut next_scan = Instant::now();
    let fw = flyout.as_weak();
    let st = settings_rc.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(200), move || {
        let mut p = playing.borrow_mut();
        // Not playing: look for the game every second, quit once the launcher is gone too
        if p.is_none() {
            if Instant::now() < next_scan { return; }
            next_scan = Instant::now() + Duration::from_secs(1);
            match procs::find_game() {
                Some(game) => {
                    shared.lock().unwrap().game = Some((game.pid, game.started_unix()));
                    *p = Some(start_playing(game));
                }
                None if launcher.borrow_mut().try_wait().map(|s| s.is_some()).unwrap_or(true) && procs::find(&launcher_exe).is_empty() => {
                    let _ = slint::quit_event_loop();
                }
                None => {}
            }
            return;
        }
        let pl = p.as_mut().unwrap();
        if pl.game.exited() {
            shared.lock().unwrap().game = None;
            if let Some(f) = fw.upgrade() { let _ = f.hide(); }
            if !pl.launcher_hwnd.is_null() && unsafe { IsWindow(pl.launcher_hwnd) } != 0 {
                unsafe { ShowWindow(pl.launcher_hwnd, SW_RESTORE); }  // game closed: bring the launcher back
            }
            *p = None;
            return;
        }
        // VODKA restarted itself (update): follow its new window
        if pl.launcher_hwnd.is_null() || unsafe { IsWindow(pl.launcher_hwnd) } == 0 { pl.launcher_hwnd = launcher_window(); }
        // Keep re-hiding: VODKA's own auto-minimize would otherwise make it visible again
        if st.borrow().tray_launcher && !pl.launcher_shown && !pl.launcher_hwnd.is_null() && unsafe { IsWindowVisible(pl.launcher_hwnd) } != 0 {
            unsafe { ShowWindow(pl.launcher_hwnd, SW_HIDE); }
        }
        while let Ok(e) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let Some(f) = fw.upgrade() else { continue };
                // Clicking the icon takes focus from an open flyout, which then closes itself: that click means close
                let just_closed = FLYOUT_CLOSED.get().is_some_and(|t| t.elapsed() < Duration::from_millis(400));
                if f.window().is_visible() { let _ = f.hide(); } else if !just_closed { show_flyout(&f, true); }
            }
        }
        while let Ok(e) = MenuEvent::receiver().try_recv() {
            match pl.ids.iter().position(|id| *id == e.id) {
                Some(0) => {
                    pl.launcher_shown = !pl.launcher_shown;
                    if pl.launcher_shown { show_launcher(pl); } else if !pl.launcher_hwnd.is_null() { unsafe { ShowWindow(pl.launcher_hwnd, SW_HIDE); } }
                    pl.show_item.set_text(if pl.launcher_shown { t("tray.hide_launcher") } else { t("tray.show_launcher") });
                }
                Some(1) => {
                    if common::message(t("confirm.stop_game"), 0x134) == IDYES {
                        procs::stop_gracefully(vec![(pl.game.pid, procs::find_window(pl.game.pid, "sgaWindowClass"))]);
                    }
                }
                Some(2) => {
                    if common::message(t("confirm.exit_all"), 0x134) == IDYES {
                        let mut targets = vec![(pl.game.pid, procs::find_window(pl.game.pid, "sgaWindowClass"))];
                        targets.extend(procs::find("vodka-launcher.exe").into_iter().map(|pid| (pid, pl.launcher_hwnd)));
                        procs::stop_gracefully(targets);
                    }
                }
                Some(3) => { if let Some(f) = fw.upgrade() { show_flyout(&f, true); } }
                _ => {}
            }
        }
    });

    slint::run_event_loop_until_quit().unwrap();
}

/// The launcher's MainWindowHandle is a Tao helper window, so find the real Tauri one (null if none)
fn launcher_window() -> HWND { unsafe { FindWindowW(wide("Tauri Window").as_ptr(), wide("VODKA").as_ptr()) } }

fn start_playing(game: procs::Proc) -> Playing {
    let launcher_hwnd = launcher_window();
    let items = [
        MenuItem::new(t("tray.show_launcher"), true, None),
        MenuItem::new(t("tray.stop_game"), true, None),
        MenuItem::new(t("tray.exit_all"), true, None),
        MenuItem::new(t("tray.settings"), true, None),
    ];
    let menu = Menu::new();
    let _ = menu.append_items(&[&items[0], &items[1], &items[2], &PredefinedMenuItem::separator(), &items[3]]);
    let tray = TrayIconBuilder::new()
        .with_icon(tray_icon::Icon::from_resource(1, None).expect("icon resource"))
        .with_tooltip(GAME_NAME)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)  // left click opens the settings flyout; right click opens the menu
        .build()
        .expect("tray icon");
    let show_item = items[0].clone();
    Playing { game, launcher_hwnd, launcher_shown: false, _tray: tray, show_item, ids: items.map(|i| i.id().clone()) }
}

fn show_launcher(pl: &Playing) {
    if !pl.launcher_hwnd.is_null() {
        unsafe { ShowWindow(pl.launcher_hwnd, SW_RESTORE); SetForegroundWindow(pl.launcher_hwnd); }
    }
}

// ---------- settings flyout ----------

fn setup_flyout(f: &Flyout, settings: &Rc<RefCell<Settings>>, shared: &Arc<Mutex<Shared>>, playing: &Rc<RefCell<Option<Playing>>>) {
    f.set_dark(common::dark_mode());
    f.set_t_discord(t("flyout.discord").into());
    f.set_t_discord2(t("flyout.discord_caption").into());
    f.set_t_tray(t("flyout.tray").into());
    f.set_t_tray2(t("flyout.tray_caption").into());
    f.set_version(common::VERSION.into());
    let s = settings.borrow();
    f.set_discord(s.discord);
    f.set_tray(s.tray_launcher);

    let (w, st, sh, pl) = (f.as_weak(), settings.clone(), shared.clone(), playing.clone());
    f.on_changed(move || {
        let f = w.unwrap();
        let mut s = st.borrow_mut();
        s.discord = f.get_discord();
        s.tray_launcher = f.get_tray();
        let _ = s.save();
        sh.lock().unwrap().discord = s.discord;
        if !s.tray_launcher {
            // try_: the tray timer holds it mutably while a confirm box runs its own message loop
            if let Ok(p) = pl.try_borrow() { if let Some(p) = p.as_ref() { show_launcher(p); } }
        }
    });
    let w = f.as_weak();
    f.on_dismiss(move || { let _ = w.unwrap().hide(); });

    // Close when it loses focus, like Windows' own flyouts
    // (only once it has had focus: Windows may refuse focus to a process the user didn't just click)
    let w = f.as_weak();
    let had_focus = std::cell::Cell::new(false);
    let timer = Box::leak(Box::new(slint::Timer::default()));
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
        let Some(f) = w.upgrade() else { return };
        if !f.window().is_visible() { had_focus.set(false); return; }
        if let Some(h) = common::hwnd(f.window()) {
            let focused = unsafe { GetForegroundWindow() } == h;
            if focused { had_focus.set(true); } else if had_focus.get() { let _ = f.hide(); FLYOUT_CLOSED.set(Some(Instant::now())); }
        }
    });
}

fn show_flyout(f: &Flyout, running: bool) {
    f.set_running(running);
    f.set_status(if running { t("flyout.running") } else { t("flyout.not_running") }.into());
    f.window().set_position(slint::PhysicalPosition::new(-10000, -10000));  // off screen until measured
    let _ = f.show();
    // Slint makes the native window on the next event loop turn: place it then
    let w = f.as_weak();
    slint::Timer::single_shot(Duration::from_millis(30), move || { if let Some(f) = w.upgrade() { place_flyout(&f); } });
}

fn place_flyout(f: &Flyout) {
    let Some(h) = common::hwnd(f.window()) else { return };
    unsafe {
        // No taskbar button, like a flyout
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        if ex & WS_EX_TOOLWINDOW as isize == 0 {
            ShowWindow(h, SW_HIDE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_TOOLWINDOW as isize);
            ShowWindow(h, SW_SHOW);
        }
        f.set_backdrop(common::backdrop(h, 2, true));  // Mica, like the setup
        // Bottom right of the work area, above the tray
        let mut area: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area as *mut RECT as _, 0);
        let size = f.window().size();
        let margin = (12.0 * f.window().scale_factor()) as i32;
        f.window().set_position(slint::PhysicalPosition::new(area.right - size.width as i32 - margin, area.bottom - size.height as i32 - margin));
        SetForegroundWindow(h);
    }
}

// ---------- title mod ----------

/// VODKA 0.7.0+ starts the game with a clean environment, so the title mod goes into VODKA's documented mods
/// folder beside vodka.exe (also listed on its Mods page). Refreshed each launch so VODKA updates can't lose it.
fn place_title_mod() {
    let here = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_default();
    let ours = here.join("mods").join(MOD_FILE);
    std::env::set_var("LARP_MODS_DIR", here.join("mods"));  // VODKA before 0.7.0: inherited by the launcher and the game
    let Some(dir) = common::vodka_mods_dir() else { return };
    let dest = dir.join(MOD_FILE);
    // Before the FaithfulVI name the mod was liovera_title.dll: drop it, keeping it off if it was disabled on the Mods page
    let _ = std::fs::remove_file(dir.join("liovera_title.dll"));
    if std::fs::rename(dir.join("liovera_title.dll.disabled"), dir.join(format!("{MOD_FILE}.disabled"))).is_ok() { return; }
    let Ok(src) = std::fs::read(&ours) else { return };
    // Disabled on VODKA's Mods page (renamed to .disabled): respect that
    if dir.join(format!("{MOD_FILE}.disabled")).exists() || std::fs::read(&dest).ok().as_deref() == Some(&src[..]) { return; }
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&dest, &src);
}
