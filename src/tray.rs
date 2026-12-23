use std::cell::RefCell;
use std::mem::size_of;
use std::ptr;

use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::UI::Controls::Dialogs::{
    ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, PostMessageW,
    SetForegroundWindow, SetMenuDefaultItem, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
    WM_APP, WM_NULL,
};

use crate::config::AppConfig;
use crate::render::CurveShape;

pub const WM_TRAYICON: u32 = WM_APP + 1;

pub const IDM_SETTINGS: usize = 1001;
pub const IDM_CORNER_TL: usize = 1010;
pub const IDM_CORNER_TR: usize = 1011;
pub const IDM_CORNER_BL: usize = 1012;
pub const IDM_CORNER_BR: usize = 1013;

pub const IDM_RADIUS_8: usize = 1020;
pub const IDM_RADIUS_12: usize = 1021;
pub const IDM_RADIUS_16: usize = 1022;
pub const IDM_RADIUS_24: usize = 1023;
pub const IDM_RADIUS_32: usize = 1024;
pub const IDM_RADIUS_48: usize = 1025;

pub const IDM_SHAPE_CIRCLE: usize = 1030;
pub const IDM_SHAPE_SQUIRCLE: usize = 1031;

pub const IDM_COLOR_BLACK: usize = 1040;
pub const IDM_COLOR_DARK_GRAY: usize = 1041;
pub const IDM_COLOR_WHITE: usize = 1042;
pub const IDM_COLOR_CUSTOM: usize = 1043;

pub const IDM_OPACITY_100: usize = 1050;
pub const IDM_OPACITY_90: usize = 1051;
pub const IDM_OPACITY_75: usize = 1052;
pub const IDM_OPACITY_50: usize = 1053;
pub const IDM_OPACITY_25: usize = 1054;

pub const IDM_HIDE_FULLSCREEN: usize = 1060;
pub const IDM_AUTOSTART: usize = 1061;
pub const IDM_EXIT: usize = 1099;

pub const COLOR_BLACK: (u8, u8, u8) = (0, 0, 0);
pub const COLOR_DARK_GRAY: (u8, u8, u8) = (32, 32, 32);
pub const COLOR_WHITE: (u8, u8, u8) = (255, 255, 255);

thread_local! {
    static CUSTOM_COLORS: RefCell<[COLORREF; 16]> = const { RefCell::new([COLORREF(0x0000_0000); 16]) };
}

pub struct TrayIcon {
    hwnd: HWND,
    hicon: HICON,
    nid: NOTIFYICONDATAW,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let hicon = create_corner_icon()?;
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: hicon,
            ..Default::default()
        };

        let tip: Vec<u16> = "Curved Corners".encode_utf16().collect();
        let len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..len].copy_from_slice(&tip[..len]);

        let tray = Self { hwnd, hicon, nid };
        tray.restore();
        Ok(tray)
    }

    /// Adds (or re-adds after Explorer restart) the tray icon.
    pub fn restore(&self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &self.nid);
        }
    }

    pub fn show_context_menu(&self, cfg: &AppConfig, autostart_enabled: bool) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };

            let _ = AppendMenuW(menu, MF_STRING, IDM_SETTINGS, w!("Settings..."));
            let _ = SetMenuDefaultItem(menu, IDM_SETTINGS as u32, 0);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);

            // Corners submenu
            if let Ok(sub) = CreatePopupMenu() {
                let c = cfg.style.enabled_corners;
                let _ = AppendMenuW(sub, check_flag(c.top_left), IDM_CORNER_TL, w!("Top-Left"));
                let _ = AppendMenuW(sub, check_flag(c.top_right), IDM_CORNER_TR, w!("Top-Right"));
                let _ = AppendMenuW(
                    sub,
                    check_flag(c.bottom_left),
                    IDM_CORNER_BL,
                    w!("Bottom-Left"),
                );
                let _ = AppendMenuW(
                    sub,
                    check_flag(c.bottom_right),
                    IDM_CORNER_BR,
                    w!("Bottom-Right"),
                );
                if AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Corners")).is_err() {
                    let _ = DestroyMenu(sub);
                }
            }

            // Radius submenu
            if let Ok(sub) = CreatePopupMenu() {
                let r = cfg.style.logical_radius;
                for (id, px, label) in [
                    (IDM_RADIUS_8, 8, w!("8 px")),
                    (IDM_RADIUS_12, 12, w!("12 px")),
                    (IDM_RADIUS_16, 16, w!("16 px")),
                    (IDM_RADIUS_24, 24, w!("24 px (Default)")),
                    (IDM_RADIUS_32, 32, w!("32 px")),
                    (IDM_RADIUS_48, 48, w!("48 px")),
                ] {
                    let _ = AppendMenuW(sub, check_flag(r == px), id, label);
                }
                if AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Radius")).is_err() {
                    let _ = DestroyMenu(sub);
                }
            }

            // Shape submenu
            if let Ok(sub) = CreatePopupMenu() {
                let _ = AppendMenuW(
                    sub,
                    check_flag(cfg.style.shape == CurveShape::Circle),
                    IDM_SHAPE_CIRCLE,
                    w!("Circle"),
                );
                let _ = AppendMenuW(
                    sub,
                    check_flag(cfg.style.shape == CurveShape::Squircle),
                    IDM_SHAPE_SQUIRCLE,
                    w!("Squircle"),
                );
                if AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Shape")).is_err() {
                    let _ = DestroyMenu(sub);
                }
            }

            // Color submenu
            if let Ok(sub) = CreatePopupMenu() {
                let col = cfg.style.color;
                let _ = AppendMenuW(
                    sub,
                    check_flag(col == COLOR_BLACK),
                    IDM_COLOR_BLACK,
                    w!("Black"),
                );
                let _ = AppendMenuW(
                    sub,
                    check_flag(col == COLOR_DARK_GRAY),
                    IDM_COLOR_DARK_GRAY,
                    w!("Dark Gray"),
                );
                let _ = AppendMenuW(
                    sub,
                    check_flag(col == COLOR_WHITE),
                    IDM_COLOR_WHITE,
                    w!("White"),
                );
                let _ = AppendMenuW(sub, MF_SEPARATOR, 0, None);
                let _ = AppendMenuW(sub, MF_STRING, IDM_COLOR_CUSTOM, w!("Custom..."));
                if AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Color")).is_err() {
                    let _ = DestroyMenu(sub);
                }
            }

            // Opacity submenu
            if let Ok(sub) = CreatePopupMenu() {
                let op = cfg.style.opacity;
                for (id, val, label) in [
                    (IDM_OPACITY_100, 255u8, w!("100%")),
                    (IDM_OPACITY_90, 230u8, w!("90%")),
                    (IDM_OPACITY_75, 191u8, w!("75%")),
                    (IDM_OPACITY_50, 128u8, w!("50%")),
                    (IDM_OPACITY_25, 64u8, w!("25%")),
                ] {
                    let _ = AppendMenuW(
                        sub,
                        check_flag(op.abs_diff(val) <= 2),
                        id,
                        label,
                    );
                }
                if AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Opacity")).is_err() {
                    let _ = DestroyMenu(sub);
                }
            }

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                check_flag(cfg.hide_in_fullscreen),
                IDM_HIDE_FULLSCREEN,
                w!("Hide in Fullscreen"),
            );
            let _ = AppendMenuW(
                menu,
                check_flag(autostart_enabled),
                IDM_AUTOSTART,
                w!("Launch at Startup"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, w!("Exit"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            let _ = DestroyIcon(self.hicon);
        }
    }
}

fn check_flag(checked: bool) -> windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS {
    if checked {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    }
}

pub fn pick_custom_color(owner: HWND, current: (u8, u8, u8)) -> Option<(u8, u8, u8)> {
    let initial = COLORREF(
        (current.0 as u32) | ((current.1 as u32) << 8) | ((current.2 as u32) << 16),
    );

    CUSTOM_COLORS.with(|palette| {
        let mut custom = palette.borrow_mut();
        let mut cc = CHOOSECOLORW {
            lStructSize: size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: owner,
            rgbResult: initial,
            lpCustColors: custom.as_mut_ptr(),
            Flags: CC_FULLOPEN | CC_RGBINIT,
            ..Default::default()
        };

        let ok = unsafe { ChooseColorW(&mut cc).as_bool() };
        if ok {
            let val = cc.rgbResult.0;
            Some((
                (val & 0xFF) as u8,
                ((val >> 8) & 0xFF) as u8,
                ((val >> 16) & 0xFF) as u8,
            ))
        } else {
            None
        }
    })
}

/// Programmatically draws a crisp 32x32 ARGB rounded-corner tray icon so the binary
/// remains completely standalone without needing an external .ico file at runtime.
fn create_corner_icon() -> Result<HICON> {
    const SIZE: i32 = 32;
    let s = SIZE as usize;
    let mut pixels = vec![0u8; s * s * 4];

    for y in 0..s {
        for x in 0..s {
            let px = x as f64 + 0.5;
            let py = y as f64 + 0.5;
            // Draw a bold rounded square frame representing a rounded display bezel.
            let dx = (px - 16.0).abs() - 6.0;
            let dy = (py - 16.0).abs() - 6.0;
            let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
            let inside = dx.max(dy).min(0.0);
            let sdf_outer = outside + inside - 8.5; // outer rounded rect
            let sdf_inner = outside + inside - 4.0; // inner screen cutout

            let outer_cov = (0.5 - sdf_outer).clamp(0.0, 1.0);
            let inner_cov = (0.5 - sdf_inner).clamp(0.0, 1.0);
            let ring_cov = (outer_cov - inner_cov).clamp(0.0, 1.0);

            if outer_cov <= 0.0 {
                continue;
            }

            // Dark translucent center + crisp light-gray/white rounded bezel ring.
            let r = (24.0 * inner_cov + 245.0 * ring_cov).round().clamp(0.0, 255.0) as u8;
            let g = (24.0 * inner_cov + 245.0 * ring_cov).round().clamp(0.0, 255.0) as u8;
            let b = (28.0 * inner_cov + 250.0 * ring_cov).round().clamp(0.0, 255.0) as u8;
            let a = (200.0 * inner_cov + 255.0 * ring_cov).round().clamp(0.0, 255.0) as u8;

            let idx = (y * s + x) * 4;
            pixels[idx] = b;
            pixels[idx + 1] = g;
            pixels[idx + 2] = r;
            pixels[idx + 3] = a;
        }
    }

    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        let color_bmp: HBITMAP =
            CreateDIBSection(HDC::default(), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
        if !bits.is_null() {
            ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
        }

        let mask_bytes = vec![0u8; s * 4];
        let mask_bmp = CreateBitmap(SIZE, SIZE, 1, 1, Some(mask_bytes.as_ptr() as *const _));

        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };

        let hicon = windows::Win32::UI::WindowsAndMessaging::CreateIconIndirect(&info);
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        hicon
    }
}
