#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod monitor;
mod overlay;
mod render;
mod settings;
mod tray;
mod z_order;

use std::cell::RefCell;
use std::env;
use std::mem::size_of;

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    IsDialogMessageW, IsWindowVisible, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, TranslateMessage, EVENT_SYSTEM_FOREGROUND, MSG,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HSCROLL, WM_LBUTTONDBLCLK, WM_PAINT, WM_POWERBROADCAST,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSEXW, WS_POPUP,
};

use config::{parse_hex_color, AppConfig, MAX_RADIUS_PX, MIN_RADIUS_PX};
use overlay::OverlayManager;
use render::{CornerMask, CurveShape};
use settings::{
    default_settings_wnd_proc, handle_settings_misc, is_escape_cancel, is_live_scroll_code,
    preset_color_for_id, should_save_scroll_code, SettingsWindow, IDC_AUTOSTART, IDC_CLOSE,
    IDC_COLOR_CUSTOM, IDC_CORNER_BL, IDC_CORNER_BR, IDC_CORNER_TL, IDC_CORNER_TR,
    IDC_HIDE_FULLSCREEN, IDC_RESET, IDC_SHAPE_CIRCLE, IDC_SHAPE_SQUIRCLE,
};
use tray::{
    pick_custom_color, TrayIcon, COLOR_BLACK, COLOR_DARK_GRAY, COLOR_WHITE, IDM_AUTOSTART,
    IDM_COLOR_BLACK, IDM_COLOR_CUSTOM, IDM_COLOR_DARK_GRAY, IDM_COLOR_WHITE, IDM_CORNER_BL,
    IDM_CORNER_BR, IDM_CORNER_TL, IDM_CORNER_TR, IDM_EXIT, IDM_HIDE_FULLSCREEN, IDM_OPACITY_100,
    IDM_OPACITY_25, IDM_OPACITY_50, IDM_OPACITY_75, IDM_OPACITY_90, IDM_RADIUS_12, IDM_RADIUS_16,
    IDM_RADIUS_24, IDM_RADIUS_32, IDM_RADIUS_48, IDM_RADIUS_8, IDM_SETTINGS, IDM_SHAPE_CIRCLE,
    IDM_SHAPE_SQUIRCLE, WM_TRAYICON,
};
#[cfg(debug_assertions)]
use z_order::window_class_name;
use z_order::{install_foreground_hook, remove_hook};

const CONTROLLER_CLASS_NAME: PCWSTR = w!("CurvedCornersController");
const WM_CLOSE_SETTINGS: u32 = WM_APP + 2;

struct AppState {
    hinstance: HINSTANCE,
    controller_hwnd: HWND,
    config: AppConfig,
    overlays: OverlayManager,
    tray: TrayIcon,
    // Lazily created only when opened and destroyed on close to minimize idle RAM & GDI usage.
    settings: Option<SettingsWindow>,
    taskbar_created_msg: u32,
}

impl AppState {
    fn apply_config(&mut self, save_to_disk: bool) {
        self.overlays.set_style(self.config.style);
        if let Some(settings) = self.settings.as_mut() {
            settings.sync(&self.config, autostart::is_enabled());
        }
        if save_to_disk {
            if let Err(e) = config::save(&self.config) {
                eprintln!("Failed to save config: {e}");
            }
        }
    }
}

/// Advises Windows to release cold startup/dialog pages from the working set.
/// Safe here because the app is idle and event-driven outside occasional foreground hooks.
fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn request_close_settings() {
    let controller = APP_STATE.with(|slot| {
        slot.try_borrow()
            .ok()
            .and_then(|s| s.as_ref().map(|app| app.controller_hwnd))
    });
    if let Some(hwnd) = controller {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE_SETTINGS, WPARAM(0), LPARAM(0));
        }
    }
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn main() -> Result<()> {
    // Belt-and-suspenders DPI awareness in addition to app.manifest.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Prevent multiple instances from stacking duplicate corner windows.
    let _mutex = unsafe { CreateMutexW(None, false, w!("Local\\CurvedCornersMutex"))? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        eprintln!("Curved Corners is already running.");
        return Ok(());
    }

    let mut cfg = config::load();
    let open_settings_on_start = apply_cli_overrides(&mut cfg);

    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None)?.into() };

    let mut overlays = OverlayManager::new(hinstance, cfg.style)?;
    overlays.force_rebuild();

    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let controller_hwnd = create_controller_window(hinstance)?;
    let tray = TrayIcon::new(controller_hwnd)?;
    let settings = if open_settings_on_start {
        match SettingsWindow::create(
            hinstance,
            settings_wnd_proc,
            &cfg,
            autostart::is_enabled(),
        ) {
            Ok(win) => {
                win.show();
                Some(win)
            }
            Err(e) => {
                eprintln!("Failed to create settings window: {e}");
                None
            }
        }
    } else {
        None
    };

    #[cfg(debug_assertions)]
    {
        println!(
            "Running: {} corner window(s), shape={:?}, radius={}px (DPI-scaled), TaskbarCreated msg={taskbar_created_msg:#x}",
            overlays.corner_count(),
            overlays.style().shape,
            overlays.style().logical_radius
        );
        if let Some(path) = config::config_path() {
            println!("Config: {}", path.display());
        }
        println!("Use the system tray icon (double-click or right-click -> Settings...) to customize.\n");
    }

    APP_STATE.with(|slot| {
        *slot.borrow_mut() = Some(AppState {
            hinstance,
            controller_hwnd,
            config: cfg,
            overlays,
            tray,
            settings,
            taskbar_created_msg,
        });
    });

    if !open_settings_on_start {
        trim_working_set();
    }

    let hook = install_foreground_hook(Some(foreground_event_proc));
    if hook.is_invalid() {
        eprintln!("Warning: SetWinEventHook(EVENT_SYSTEM_FOREGROUND) failed.");
    }

    run_message_loop();

    remove_hook(hook);
    APP_STATE.with(|slot| {
        slot.borrow_mut().take();
    });
    unsafe {
        let _ = DestroyWindow(controller_hwnd);
    }

    Ok(())
}

/// Optional CLI overrides on top of saved config (`--settings` opens the UI immediately).
fn apply_cli_overrides(cfg: &mut AppConfig) -> bool {
    let mut open_settings = false;
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--settings" => open_settings = true,
            "--shape" => {
                if let Some(val) = args.next() {
                    cfg.style.shape = match val.to_ascii_lowercase().as_str() {
                        "squircle" => CurveShape::Squircle,
                        "circle" => CurveShape::Circle,
                        _ => cfg.style.shape,
                    };
                }
            }
            "--radius" => {
                if let Some(val) = args.next() {
                    if let Ok(r) = val.parse::<i32>() {
                        cfg.style.logical_radius = r.clamp(MIN_RADIUS_PX, MAX_RADIUS_PX);
                    }
                }
            }
            "--color" => {
                if let Some(val) = args.next() {
                    if let Some(rgb) = parse_hex_color(&val) {
                        cfg.style.color = rgb;
                    }
                }
            }
            "--opacity" => {
                if let Some(val) = args.next() {
                    if let Ok(op) = val.parse::<u8>() {
                        cfg.style.opacity = op;
                    }
                }
            }
            "--corners" => {
                if let Some(val) = args.next() {
                    let mut mask = CornerMask {
                        top_left: false,
                        top_right: false,
                        bottom_left: false,
                        bottom_right: false,
                    };
                    for token in val.split(',') {
                        match token.trim().to_ascii_lowercase().as_str() {
                            "tl" => mask.top_left = true,
                            "tr" => mask.top_right = true,
                            "bl" => mask.bottom_left = true,
                            "br" => mask.bottom_right = true,
                            "all" => mask = CornerMask::default(),
                            _ => {}
                        }
                    }
                    cfg.style.enabled_corners = mask;
                }
            }
            _ => {}
        }
    }

    open_settings
}

fn create_controller_window(hinstance: HINSTANCE) -> Result<HWND> {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(controller_wnd_proc),
        hInstance: hinstance,
        lpszClassName: CONTROLLER_CLASS_NAME,
        ..Default::default()
    };

    if unsafe { RegisterClassExW(&wc) } == 0 {
        return Err(windows::core::Error::from_win32());
    }

    // Must be a hidden top-level window (NOT HWND_MESSAGE) so it receives
    // broadcasts like TaskbarCreated, WM_DISPLAYCHANGE, and WM_POWERBROADCAST.
    unsafe {
        CreateWindowExW(
            Default::default(),
            CONTROLLER_CLASS_NAME,
            w!("CurvedCornersController"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinstance,
            None,
        )
    }
}

fn run_message_loop() {
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            let settings_hwnd = APP_STATE.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|s| s.as_ref().and_then(|app| app.settings.as_ref().map(|w| w.hwnd)))
            });

            if let Some(sh) = settings_hwnd {
                if !sh.is_invalid()
                    && IsWindowVisible(sh).as_bool()
                    && IsDialogMessageW(sh, &msg).as_bool()
                {
                    continue;
                }
            }

            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn foreground_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event != EVENT_SYSTEM_FOREGROUND {
        return;
    }

    #[cfg(debug_assertions)]
    {
        let class = window_class_name(hwnd);
        println!("[event] EVENT_SYSTEM_FOREGROUND -> hwnd={:?} class={class}", hwnd.0);
    }
    #[cfg(not(debug_assertions))]
    let _ = hwnd;

    APP_STATE.with(|slot| {
        if let Ok(state) = slot.try_borrow() {
            if let Some(app) = state.as_ref() {
                app.overlays.raise_all();
            }
        }
    });
}

fn open_custom_color_dialog(owner: HWND) {
    let current = APP_STATE.with(|slot| {
        slot.try_borrow()
            .ok()
            .and_then(|s| s.as_ref().map(|app| app.config.style.color))
    });
    let Some(current_rgb) = current else {
        return;
    };

    if let Some(new_rgb) = pick_custom_color(owner, current_rgb) {
        APP_STATE.with(|slot| {
            if let Ok(mut state) = slot.try_borrow_mut() {
                if let Some(app) = state.as_mut() {
                    app.config.style.color = new_rgb;
                    app.apply_config(true);
                }
            }
        });
    }
}

fn handle_tray_command(cmd: usize) {
    match cmd {
        IDM_SETTINGS => {
            APP_STATE.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    if let Some(app) = state.as_mut() {
                        let auto = autostart::is_enabled();
                        if let Some(settings) = app.settings.as_mut() {
                            settings.sync(&app.config, auto);
                            settings.show();
                        } else {
                            match SettingsWindow::create(
                                app.hinstance,
                                settings_wnd_proc,
                                &app.config,
                                auto,
                            ) {
                                Ok(win) => {
                                    win.show();
                                    app.settings = Some(win);
                                }
                                Err(e) => eprintln!("Failed to open settings: {e}"),
                            }
                        }
                    }
                }
            });
        }
        IDM_COLOR_CUSTOM => {
            let owner = APP_STATE.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|s| {
                        s.as_ref().map(|app| {
                            app.settings
                                .as_ref()
                                .map(|w| w.hwnd)
                                .unwrap_or(app.controller_hwnd)
                        })
                    })
                    .unwrap_or_default()
            });
            open_custom_color_dialog(owner);
        }
        IDM_EXIT => unsafe {
            PostQuitMessage(0);
        },
        _ => {
            APP_STATE.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    if let Some(app) = state.as_mut() {
                        let mut changed = true;
                        match cmd {
                            IDM_CORNER_TL => {
                                app.config.style.enabled_corners.top_left =
                                    !app.config.style.enabled_corners.top_left;
                            }
                            IDM_CORNER_TR => {
                                app.config.style.enabled_corners.top_right =
                                    !app.config.style.enabled_corners.top_right;
                            }
                            IDM_CORNER_BL => {
                                app.config.style.enabled_corners.bottom_left =
                                    !app.config.style.enabled_corners.bottom_left;
                            }
                            IDM_CORNER_BR => {
                                app.config.style.enabled_corners.bottom_right =
                                    !app.config.style.enabled_corners.bottom_right;
                            }
                            IDM_RADIUS_8 => app.config.style.logical_radius = 8,
                            IDM_RADIUS_12 => app.config.style.logical_radius = 12,
                            IDM_RADIUS_16 => app.config.style.logical_radius = 16,
                            IDM_RADIUS_24 => app.config.style.logical_radius = 24,
                            IDM_RADIUS_32 => app.config.style.logical_radius = 32,
                            IDM_RADIUS_48 => app.config.style.logical_radius = 48,
                            IDM_SHAPE_CIRCLE => app.config.style.shape = CurveShape::Circle,
                            IDM_SHAPE_SQUIRCLE => app.config.style.shape = CurveShape::Squircle,
                            IDM_COLOR_BLACK => app.config.style.color = COLOR_BLACK,
                            IDM_COLOR_DARK_GRAY => app.config.style.color = COLOR_DARK_GRAY,
                            IDM_COLOR_WHITE => app.config.style.color = COLOR_WHITE,
                            IDM_OPACITY_100 => app.config.style.opacity = 255,
                            IDM_OPACITY_90 => app.config.style.opacity = 230,
                            IDM_OPACITY_75 => app.config.style.opacity = 191,
                            IDM_OPACITY_50 => app.config.style.opacity = 128,
                            IDM_OPACITY_25 => app.config.style.opacity = 64,
                            IDM_HIDE_FULLSCREEN => {
                                app.config.hide_in_fullscreen = !app.config.hide_in_fullscreen;
                            }
                            IDM_AUTOSTART => {
                                let next = !autostart::is_enabled();
                                if let Err(e) = autostart::set_enabled(next) {
                                    eprintln!("Failed to update autostart: {e}");
                                }
                                if let Some(settings) = app.settings.as_mut() {
                                    settings.sync(&app.config, autostart::is_enabled());
                                }
                                changed = false;
                            }
                            _ => changed = false,
                        }

                        if changed {
                            app.apply_config(true);
                        }
                    }
                }
            });
        }
    }
}

unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_TRAYICON {
        let mouse_msg = lparam.0 as u32;
        if mouse_msg == WM_RBUTTONUP {
            // Copy state out so TrackPopupMenu runs without holding the RefCell borrow.
            let menu_state = APP_STATE.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|s| s.as_ref().map(|app| app.config))
            });
            if let Some(cfg) = menu_state {
                let auto = autostart::is_enabled();
                APP_STATE.with(|slot| {
                    if let Ok(state) = slot.try_borrow() {
                        if let Some(app) = state.as_ref() {
                            app.tray.show_context_menu(&cfg, auto);
                        }
                    }
                });
            }
            return LRESULT(0);
        } else if mouse_msg == WM_LBUTTONDBLCLK {
            handle_tray_command(IDM_SETTINGS);
            return LRESULT(0);
        }
    }

    if msg == WM_CLOSE_SETTINGS {
        let closed = APP_STATE.with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .and_then(|mut s| s.as_mut().and_then(|app| app.settings.take()))
        });
        drop(closed);
        trim_working_set();
        return LRESULT(0);
    }

    if msg == WM_COMMAND {
        handle_tray_command(wparam.0 & 0xFFFF);
        return LRESULT(0);
    }

    let mut handled = false;

    APP_STATE.with(|slot| {
        if let Ok(mut state) = slot.try_borrow_mut() {
            if let Some(app) = state.as_mut() {
                if app.taskbar_created_msg != 0 && msg == app.taskbar_created_msg {
                    #[cfg(debug_assertions)]
                    println!("[event] TaskbarCreated -> restoring tray icon & re-raising corners");
                    app.tray.restore();
                    app.overlays.raise_all();
                    handled = true;
                } else {
                    match msg {
                        WM_DISPLAYCHANGE | WM_DPICHANGED => {
                            let rebuilt = app.overlays.sync_monitors();
                            #[cfg(debug_assertions)]
                            println!(
                                "[event] Display/DPI change (msg={msg:#x}) -> {}",
                                if rebuilt { "rebuilt" } else { "unchanged, re-raised" }
                            );
                            let _ = rebuilt;
                        }
                        WM_SETTINGCHANGE => {
                            let rebuilt = app.overlays.sync_monitors();
                            #[cfg(debug_assertions)]
                            println!(
                                "[event] WM_SETTINGCHANGE -> {}",
                                if rebuilt { "rebuilt" } else { "re-raised" }
                            );
                            let _ = rebuilt;
                        }
                        WM_POWERBROADCAST
                            if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC
                                || wparam.0 as u32 == PBT_APMRESUMESUSPEND =>
                        {
                            #[cfg(debug_assertions)]
                            println!("[event] Wake from sleep -> rebuilding");
                            app.overlays.force_rebuild();
                        }
                        _ => {}
                    }
                }
            }
        }
    });

    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return LRESULT(0);
    }

    if handled {
        return LRESULT(0);
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(res) = handle_settings_misc(hwnd, msg, wparam, lparam) {
        return res;
    }

    if msg == WM_CLOSE {
        request_close_settings();
        return LRESULT(0);
    }

    if msg == WM_PAINT {
        let painted = APP_STATE.with(|slot| {
            if let Ok(state) = slot.try_borrow() {
                if let Some(app) = state.as_ref() {
                    if let Some(settings) = app.settings.as_ref() {
                        settings.paint_swatch(hwnd);
                        return true;
                    }
                }
            }
            false
        });
        if painted {
            return LRESULT(0);
        }
        return default_settings_wnd_proc(hwnd, msg, wparam, lparam);
    }

    if is_escape_cancel(msg, wparam) {
        request_close_settings();
        return LRESULT(0);
    }

    if msg == WM_HSCROLL {
        let code = (wparam.0 & 0xFFFF) as u32;
        if is_live_scroll_code(code) {
            let slider = HWND(lparam.0 as *mut _);
            let save = should_save_scroll_code(code);
            APP_STATE.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    if let Some(app) = state.as_mut() {
                        let Some(settings) = app.settings.as_ref() else {
                            return;
                        };
                        if settings.is_syncing() {
                            return;
                        }
                        if settings.is_radius_slider(slider) {
                            let r = settings.read_radius();
                            app.config.style.logical_radius = r;
                            settings.update_labels_only(r, app.config.style.opacity);
                            app.overlays.set_style(app.config.style);
                            if save {
                                if let Err(e) = config::save(&app.config) {
                                    eprintln!("Failed to save config: {e}");
                                }
                            }
                        } else if settings.is_opacity_slider(slider) {
                            let op = settings.read_opacity();
                            app.config.style.opacity = op;
                            settings.update_labels_only(app.config.style.logical_radius, op);
                            app.overlays.set_style(app.config.style);
                            if save {
                                if let Err(e) = config::save(&app.config) {
                                    eprintln!("Failed to save config: {e}");
                                }
                            }
                        }
                    }
                }
            });
        }
        return LRESULT(0);
    }

    if msg == WM_COMMAND {
        let id = wparam.0 & 0xFFFF;
        if id == IDC_COLOR_CUSTOM {
            open_custom_color_dialog(hwnd);
            return LRESULT(0);
        }
        if id == IDC_CLOSE {
            request_close_settings();
            return LRESULT(0);
        }

        APP_STATE.with(|slot| {
            if let Ok(mut state) = slot.try_borrow_mut() {
                if let Some(app) = state.as_mut() {
                    let Some(settings) = app.settings.as_ref() else {
                        return;
                    };
                    if settings.is_syncing() {
                        return;
                    }
                    let mut changed = true;
                    match id {
                        IDC_SHAPE_CIRCLE => app.config.style.shape = CurveShape::Circle,
                        IDC_SHAPE_SQUIRCLE => app.config.style.shape = CurveShape::Squircle,
                        IDC_CORNER_TL => {
                            app.config.style.enabled_corners.top_left =
                                settings.is_checked(IDC_CORNER_TL);
                        }
                        IDC_CORNER_TR => {
                            app.config.style.enabled_corners.top_right =
                                settings.is_checked(IDC_CORNER_TR);
                        }
                        IDC_CORNER_BL => {
                            app.config.style.enabled_corners.bottom_left =
                                settings.is_checked(IDC_CORNER_BL);
                        }
                        IDC_CORNER_BR => {
                            app.config.style.enabled_corners.bottom_right =
                                settings.is_checked(IDC_CORNER_BR);
                        }
                        IDC_HIDE_FULLSCREEN => {
                            app.config.hide_in_fullscreen =
                                settings.is_checked(IDC_HIDE_FULLSCREEN);
                        }
                        IDC_AUTOSTART => {
                            let enable = settings.is_checked(IDC_AUTOSTART);
                            if let Err(e) = autostart::set_enabled(enable) {
                                eprintln!("Failed to update autostart: {e}");
                            }
                            if let Some(settings) = app.settings.as_mut() {
                                settings.sync(&app.config, autostart::is_enabled());
                            }
                            changed = false;
                        }
                        IDC_RESET => {
                            app.config = AppConfig::default();
                        }
                        _ => {
                            if let Some(rgb) = preset_color_for_id(id) {
                                app.config.style.color = rgb;
                            } else {
                                changed = false;
                            }
                        }
                    }

                    if changed {
                        app.apply_config(true);
                    }
                }
            }
        });
        return LRESULT(0);
    }

    default_settings_wnd_proc(hwnd, msg, wparam, lparam)
}
