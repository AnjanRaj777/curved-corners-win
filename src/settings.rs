use std::mem::size_of;
use std::sync::Once;

use windows::core::{w, PCWSTR, Result};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, FillRect, FrameRect,
    GetSysColorBrush, InvalidateRect, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_WINDOW,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT,
};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_BAR_CLASSES, TBM_SETPOS, TBM_SETRANGE, TBM_SETTICFREQ,
    TBS_AUTOTICKS, TBS_HORZ, TB_ENDTRACK, TB_LINEDOWN, TB_LINEUP, TB_PAGEDOWN, TB_PAGEUP,
    TB_THUMBPOSITION, TB_THUMBTRACK, TRACKBAR_CLASSW,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, RegisterClassExW,
    SendMessageW, SetForegroundWindow, SetWindowTextW, ShowWindow, BM_GETCHECK, BM_SETCHECK,
    BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, BS_GROUPBOX, BS_PUSHBUTTON, CW_USEDEFAULT, HMENU,
    IDCANCEL, SW_RESTORE, SW_SHOW, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORSTATIC, WM_SETFONT,
    WM_USER, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_GROUP, WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE,
};

const TBM_GETPOS: u32 = WM_USER;

use crate::config::{format_hex_color, AppConfig, MAX_RADIUS_PX, MIN_RADIUS_PX};
use crate::render::CurveShape;
use crate::tray::{COLOR_BLACK, COLOR_DARK_GRAY, COLOR_WHITE};

const SETTINGS_CLASS_NAME: PCWSTR = w!("CurvedCornersSettings");

pub const IDC_RADIUS_SLIDER: usize = 2001;
pub const IDC_OPACITY_SLIDER: usize = 2002;
pub const IDC_SHAPE_CIRCLE: usize = 2010;
pub const IDC_SHAPE_SQUIRCLE: usize = 2011;
pub const IDC_CORNER_TL: usize = 2020;
pub const IDC_CORNER_TR: usize = 2021;
pub const IDC_CORNER_BL: usize = 2022;
pub const IDC_CORNER_BR: usize = 2023;
pub const IDC_COLOR_BLACK: usize = 2030;
pub const IDC_COLOR_DARK_GRAY: usize = 2031;
pub const IDC_COLOR_WHITE: usize = 2032;
pub const IDC_COLOR_CUSTOM: usize = 2033;
pub const IDC_HIDE_FULLSCREEN: usize = 2040;
pub const IDC_AUTOSTART: usize = 2041;
pub const IDC_RESET: usize = 2050;
pub const IDC_CLOSE: usize = 2051;

const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

pub struct SettingsWindow {
    pub hwnd: HWND,
    scale: f64,
    font: HFONT,
    bold_font: HFONT,
    radius_label: HWND,
    radius_slider: HWND,
    opacity_label: HWND,
    opacity_slider: HWND,
    shape_circle: HWND,
    shape_squircle: HWND,
    corner_tl: HWND,
    corner_tr: HWND,
    corner_bl: HWND,
    corner_br: HWND,
    color_hex_label: HWND,
    hide_fullscreen_cb: HWND,
    autostart_cb: HWND,
    swatch_color: (u8, u8, u8),
    syncing: bool,
}

impl SettingsWindow {
    pub fn create(
        hinstance: HINSTANCE,
        wnd_proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        cfg: &AppConfig,
        autostart_enabled: bool,
    ) -> Result<Self> {
        static INIT_ONCE: Once = Once::new();
        INIT_ONCE.call_once(|| unsafe {
            let icc = windows::Win32::UI::Controls::INITCOMMONCONTROLSEX {
                dwSize: size_of::<windows::Win32::UI::Controls::INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES,
            };
            let _ = InitCommonControlsEx(&icc);

            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance,
                hbrBackground: GetSysColorBrush(COLOR_WINDOW),
                lpszClassName: SETTINGS_CLASS_NAME,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        });

        let dpi = unsafe { GetDpiForSystem() }.max(96) as f64;
        let scale = dpi / 96.0;
        let s = |v: i32| ((v as f64) * scale).round() as i32;

        let win_w = s(386);
        let win_h = s(510);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                SETTINGS_CLASS_NAME,
                w!("Curved Corners — Settings"),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                win_w,
                win_h,
                HWND::default(),
                None,
                hinstance,
                None,
            )?
        };

        let font = create_ui_font(s(14), FW_NORMAL.0 as i32);
        let bold_font = create_ui_font(s(14), FW_SEMIBOLD.0 as i32);

        let make_ctrl = |class: PCWSTR,
                         text: PCWSTR,
                         ctrl_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
                         x: i32,
                         y: i32,
                         w_: i32,
                         h_: i32,
                         id: usize,
                         fnt: HFONT|
         -> HWND {
            let h = unsafe {
                CreateWindowExW(
                    Default::default(),
                    class,
                    text,
                    WS_CHILD | WS_VISIBLE | ctrl_style,
                    s(x),
                    s(y),
                    s(w_),
                    s(h_),
                    hwnd,
                    HMENU(id as *mut _),
                    hinstance,
                    None,
                )
                .unwrap_or_default()
            };
            unsafe {
                if !h.is_invalid() {
                    SendMessageW(h, WM_SETFONT, WPARAM(fnt.0 as usize), LPARAM(1));
                }
            }
            h
        };

        // --- Geometry / Curve section ---
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("Corner Appearance"),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_GROUPBOX as u32),
            16,
            12,
            340,
            188,
            0,
            bold_font,
        );

        let radius_label = make_ctrl(
            w!("STATIC"),
            w!("Radius: 24 px"),
            Default::default(),
            30,
            36,
            180,
            20,
            0,
            font,
        );

        let radius_slider = make_ctrl(
            TRACKBAR_CLASSW,
            w!(""),
            WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(TBS_HORZ | TBS_AUTOTICKS),
            26,
            58,
            316,
            28,
            IDC_RADIUS_SLIDER,
            font,
        );
        unsafe {
            let range = ((MAX_RADIUS_PX as usize) << 16) | (MIN_RADIUS_PX as usize);
            SendMessageW(radius_slider, TBM_SETRANGE, WPARAM(1), LPARAM(range as isize));
            SendMessageW(radius_slider, TBM_SETTICFREQ, WPARAM(16), LPARAM(0));
        }

        let opacity_label = make_ctrl(
            w!("STATIC"),
            w!("Opacity: 100%"),
            Default::default(),
            30,
            92,
            180,
            20,
            0,
            font,
        );

        let opacity_slider = make_ctrl(
            TRACKBAR_CLASSW,
            w!(""),
            WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(TBS_HORZ | TBS_AUTOTICKS),
            26,
            114,
            316,
            28,
            IDC_OPACITY_SLIDER,
            font,
        );
        unsafe {
            let range = 100usize << 16;
            SendMessageW(opacity_slider, TBM_SETRANGE, WPARAM(1), LPARAM(range as isize));
            SendMessageW(opacity_slider, TBM_SETTICFREQ, WPARAM(10), LPARAM(0));
        }

        let _ = make_ctrl(
            w!("STATIC"),
            w!("Shape:"),
            Default::default(),
            30,
            156,
            54,
            20,
            0,
            font,
        );
        let shape_circle = make_ctrl(
            w!("BUTTON"),
            w!("Circle"),
            WS_GROUP
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
            92,
            154,
            80,
            24,
            IDC_SHAPE_CIRCLE,
            font,
        );
        let shape_squircle = make_ctrl(
            w!("BUTTON"),
            w!("Squircle"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
            182,
            154,
            100,
            24,
            IDC_SHAPE_SQUIRCLE,
            font,
        );

        // --- Corners section ---
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("Active Corners"),
            WS_GROUP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_GROUPBOX as u32),
            16,
            210,
            340,
            78,
            0,
            bold_font,
        );
        let corner_tl = make_ctrl(
            w!("BUTTON"),
            w!("Top-Left"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            34,
            232,
            120,
            22,
            IDC_CORNER_TL,
            font,
        );
        let corner_tr = make_ctrl(
            w!("BUTTON"),
            w!("Top-Right"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            190,
            232,
            120,
            22,
            IDC_CORNER_TR,
            font,
        );
        let corner_bl = make_ctrl(
            w!("BUTTON"),
            w!("Bottom-Left"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            34,
            258,
            120,
            22,
            IDC_CORNER_BL,
            font,
        );
        let corner_br = make_ctrl(
            w!("BUTTON"),
            w!("Bottom-Right"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            190,
            258,
            120,
            22,
            IDC_CORNER_BR,
            font,
        );

        // --- Color section ---
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("Color"),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_GROUPBOX as u32),
            16,
            298,
            340,
            70,
            0,
            bold_font,
        );
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("Black"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            30,
            324,
            60,
            28,
            IDC_COLOR_BLACK,
            font,
        );
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("Gray"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            96,
            324,
            58,
            28,
            IDC_COLOR_DARK_GRAY,
            font,
        );
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("White"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            160,
            324,
            58,
            28,
            IDC_COLOR_WHITE,
            font,
        );
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("Custom..."),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            224,
            324,
            72,
            28,
            IDC_COLOR_CUSTOM,
            font,
        );
        let color_hex_label = make_ctrl(
            w!("STATIC"),
            w!("#000000"),
            Default::default(),
            302,
            346,
            52,
            16,
            0,
            font,
        );

        // --- Behavior section ---
        let hide_fullscreen_cb = make_ctrl(
            w!("BUTTON"),
            w!("Hide in fullscreen apps"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            22,
            378,
            280,
            22,
            IDC_HIDE_FULLSCREEN,
            font,
        );
        let autostart_cb = make_ctrl(
            w!("BUTTON"),
            w!("Launch at startup"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            22,
            402,
            280,
            22,
            IDC_AUTOSTART,
            font,
        );

        // --- Footer buttons ---
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("Reset Defaults"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            16,
            428,
            118,
            28,
            IDC_RESET,
            font,
        );
        let _ = make_ctrl(
            w!("BUTTON"),
            w!("Close"),
            WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            268,
            428,
            88,
            28,
            IDC_CLOSE,
            font,
        );

        let mut win = Self {
            hwnd,
            scale,
            font,
            bold_font,
            radius_label,
            radius_slider,
            opacity_label,
            opacity_slider,
            shape_circle,
            shape_squircle,
            corner_tl,
            corner_tr,
            corner_bl,
            corner_br,
            color_hex_label,
            hide_fullscreen_cb,
            autostart_cb,
            swatch_color: cfg.style.color,
            syncing: false,
        };
        win.sync(cfg, autostart_enabled);
        Ok(win)
    }

    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn is_syncing(&self) -> bool {
        self.syncing
    }

    pub fn sync(&mut self, cfg: &AppConfig, autostart_enabled: bool) {
        self.syncing = true;
        let radius = cfg.style.logical_radius.clamp(MIN_RADIUS_PX, MAX_RADIUS_PX);
        let opacity_pct = opacity_to_percent(cfg.style.opacity);

        set_text(self.radius_label, &format!("Radius: {radius} px"));
        set_text(self.opacity_label, &format!("Opacity: {opacity_pct}%"));
        set_text(self.color_hex_label, &format_hex_color(cfg.style.color));

        unsafe {
            SendMessageW(self.radius_slider, TBM_SETPOS, WPARAM(1), LPARAM(radius as isize));
            SendMessageW(
                self.opacity_slider,
                TBM_SETPOS,
                WPARAM(1),
                LPARAM(opacity_pct as isize),
            );
            set_check(self.shape_circle, cfg.style.shape == CurveShape::Circle);
            set_check(self.shape_squircle, cfg.style.shape == CurveShape::Squircle);
            set_check(self.corner_tl, cfg.style.enabled_corners.top_left);
            set_check(self.corner_tr, cfg.style.enabled_corners.top_right);
            set_check(self.corner_bl, cfg.style.enabled_corners.bottom_left);
            set_check(self.corner_br, cfg.style.enabled_corners.bottom_right);
            set_check(self.hide_fullscreen_cb, cfg.hide_in_fullscreen);
            set_check(self.autostart_cb, autostart_enabled);
        }

        if self.swatch_color != cfg.style.color {
            self.swatch_color = cfg.style.color;
            let swatch_rect = self.swatch_rect();
            unsafe {
                let _ = InvalidateRect(self.hwnd, Some(&swatch_rect), false);
            }
        }
        self.syncing = false;
    }

    pub fn read_radius(&self) -> i32 {
        let pos = unsafe { SendMessageW(self.radius_slider, TBM_GETPOS, WPARAM(0), LPARAM(0)).0 };
        (pos as i32).clamp(MIN_RADIUS_PX, MAX_RADIUS_PX)
    }

    pub fn read_opacity(&self) -> u8 {
        let pos = unsafe { SendMessageW(self.opacity_slider, TBM_GETPOS, WPARAM(0), LPARAM(0)).0 };
        percent_to_opacity(pos as i32)
    }

    pub fn is_checked(&self, ctrl_id: usize) -> bool {
        let h = match ctrl_id {
            IDC_CORNER_TL => self.corner_tl,
            IDC_CORNER_TR => self.corner_tr,
            IDC_CORNER_BL => self.corner_bl,
            IDC_CORNER_BR => self.corner_br,
            IDC_HIDE_FULLSCREEN => self.hide_fullscreen_cb,
            IDC_AUTOSTART => self.autostart_cb,
            _ => return false,
        };
        unsafe { SendMessageW(h, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as usize == BST_CHECKED }
    }

    pub fn is_radius_slider(&self, slider: HWND) -> bool {
        slider == self.radius_slider
    }

    pub fn is_opacity_slider(&self, slider: HWND) -> bool {
        slider == self.opacity_slider
    }

    fn swatch_rect(&self) -> RECT {
        let s = |v: i32| ((v as f64) * self.scale).round() as i32;
        RECT {
            left: s(304),
            top: s(320),
            right: s(344),
            bottom: s(343),
        }
    }

    pub fn paint_swatch(&self, hwnd: HWND) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc: HDC = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);

            let rect = self.swatch_rect();
            let (r, g, b) = self.swatch_color;
            let fill = CreateSolidBrush(COLORREF(
                (r as u32) | ((g as u32) << 8) | ((b as u32) << 16),
            ));
            let border = CreateSolidBrush(COLORREF(0x0088_8888));
            if !fill.is_invalid() {
                FillRect(hdc, &rect, fill);
                let _ = DeleteObject(HGDIOBJ(fill.0));
            }
            if !border.is_invalid() {
                FrameRect(hdc, &rect, border);
                let _ = DeleteObject(HGDIOBJ(border.0));
            }

            let _ = EndPaint(hwnd, &ps);
        }
    }

    pub fn update_labels_only(&self, radius: i32, opacity: u8) {
        set_text(self.radius_label, &format!("Radius: {radius} px"));
        set_text(
            self.opacity_label,
            &format!("Opacity: {}%", opacity_to_percent(opacity)),
        );
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font.0));
            }
            if !self.bold_font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.bold_font.0));
            }
        }
    }
}

pub fn handle_settings_misc(_hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let brush: HBRUSH = unsafe { GetSysColorBrush(COLOR_WINDOW) };
            Some(LRESULT(brush.0 as isize))
        }
        _ => {
            let _ = (wparam, lparam);
            None
        }
    }
}

pub fn should_save_scroll_code(code: u32) -> bool {
    matches!(
        code,
        TB_ENDTRACK | TB_THUMBPOSITION | TB_LINEUP | TB_LINEDOWN | TB_PAGEUP | TB_PAGEDOWN
    )
}

pub fn is_live_scroll_code(code: u32) -> bool {
    matches!(
        code,
        TB_THUMBTRACK
            | TB_THUMBPOSITION
            | TB_ENDTRACK
            | TB_LINEUP
            | TB_LINEDOWN
            | TB_PAGEUP
            | TB_PAGEDOWN
    )
}

pub fn preset_color_for_id(id: usize) -> Option<(u8, u8, u8)> {
    match id {
        IDC_COLOR_BLACK => Some(COLOR_BLACK),
        IDC_COLOR_DARK_GRAY => Some(COLOR_DARK_GRAY),
        IDC_COLOR_WHITE => Some(COLOR_WHITE),
        _ => None,
    }
}

pub fn opacity_to_percent(opacity: u8) -> i32 {
    ((opacity as f64 / 255.0) * 100.0).round().clamp(0.0, 100.0) as i32
}

pub fn percent_to_opacity(pct: i32) -> u8 {
    ((pct.clamp(0, 100) as f64 / 100.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8
}

fn create_ui_font(height: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            w!("Segoe UI"),
        )
    }
}

unsafe fn set_check(hwnd: HWND, checked: bool) {
    SendMessageW(
        hwnd,
        BM_SETCHECK,
        WPARAM(if checked { BST_CHECKED } else { BST_UNCHECKED }),
        LPARAM(0),
    );
}

fn set_text(hwnd: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
    }
}

pub fn default_settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn is_escape_cancel(msg: u32, wparam: WPARAM) -> bool {
    msg == WM_COMMAND && (wparam.0 & 0xFFFF) == IDCANCEL.0 as usize
}
