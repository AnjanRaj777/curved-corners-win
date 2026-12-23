use std::mem::size_of;
use std::ptr;

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, ShowWindow,
    UpdateLayeredWindow, HTTRANSPARENT, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_NCHITTEST, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::monitor::{enumerate_monitors, MonitorInfo};
use crate::render::{render_corner_bgra, CornerPosition, OverlayStyle};
use crate::z_order::raise_over_taskbar;

const OVERLAY_CLASS_NAME: PCWSTR = w!("CurvedCornersOverlay");

pub struct CornerWindow {
    pub hwnd: HWND,
    pub corner: CornerPosition,
    pub x: i32,
    pub y: i32,
    pub size: i32,
}

pub struct OverlayManager {
    hinstance: HINSTANCE,
    monitors: Vec<MonitorInfo>,
    corners: Vec<CornerWindow>,
    style: OverlayStyle,
}

impl OverlayManager {
    pub fn new(hinstance: HINSTANCE, style: OverlayStyle) -> Result<Self> {
        register_overlay_class(hinstance)?;
        Ok(Self {
            hinstance,
            monitors: Vec::new(),
            corners: Vec::new(),
            style,
        })
    }

    #[cfg(debug_assertions)]
    pub fn style(&self) -> OverlayStyle {
        self.style
    }

    /// Updates visual style without recreating windows when only shape, color, or opacity changed.
    #[allow(dead_code)]
    pub fn set_style(&mut self, next: OverlayStyle) {
        let prev = self.style;
        if prev == next {
            return;
        }
        self.style = next;

        if prev.logical_radius != next.logical_radius
            || prev.enabled_corners != next.enabled_corners
        {
            self.force_rebuild();
        } else {
            self.redraw_all();
        }
    }

    /// Rebuilds overlays only if monitor topology, bounds, or DPI actually changed.
    /// Otherwise just re-raises existing corner windows to avoid unnecessary flicker.
    pub fn sync_monitors(&mut self) -> bool {
        let latest = enumerate_monitors();
        if latest == self.monitors && !self.corners.is_empty() {
            self.raise_all();
            return false;
        }

        self.apply_monitors(latest);
        true
    }

    pub fn force_rebuild(&mut self) {
        let latest = enumerate_monitors();
        self.apply_monitors(latest);
    }

    fn apply_monitors(&mut self, monitors: Vec<MonitorInfo>) {
        self.clear();
        self.monitors = monitors;

        #[cfg(debug_assertions)]
        println!(
            "Building overlays for {} monitor(s) [shape={:?}, radius={}px, color=#{:02X}{:02X}{:02X}, opacity={}]:",
            self.monitors.len(),
            self.style.shape,
            self.style.logical_radius,
            self.style.color.0,
            self.style.color.1,
            self.style.color.2,
            self.style.opacity
        );

        for (i, monitor) in self.monitors.iter().enumerate() {
            let rc = monitor.rect;
            let max_dim = (rc.right - rc.left).min(rc.bottom - rc.top).max(2) / 2;
            let size = monitor.scaled_radius(self.style.logical_radius).clamp(1, max_dim);
            #[cfg(debug_assertions)]
            println!(
                "  Monitor {i}: rect=({}, {}, {}, {}), dpi={}, corner_px={size}",
                rc.left, rc.top, rc.right, rc.bottom, monitor.dpi
            );

            for corner in CornerPosition::ALL {
                if !self.style.enabled_corners.is_enabled(corner) {
                    continue;
                }
                match self.create_corner_window(monitor, corner, size) {
                    Ok(win) => self.corners.push(win),
                    Err(e) => eprintln!("Failed to create {corner:?} on monitor {i}: {e}"),
                }
            }
        }
    }

    pub fn redraw_all(&self) {
        for win in &self.corners {
            let bgra = render_corner_bgra(win.corner, win.size, &self.style);
            if let Err(e) = update_layered_bitmap(win.hwnd, win.x, win.y, win.size, &bgra) {
                eprintln!("Failed to redraw {:?}: {e}", win.corner);
            }
        }
    }

    pub fn raise_all(&self) {
        for win in &self.corners {
            raise_over_taskbar(win.hwnd);
        }
    }

    #[cfg(debug_assertions)]
    pub fn corner_count(&self) -> usize {
        self.corners.len()
    }

    pub fn clear(&mut self) {
        for win in self.corners.drain(..) {
            unsafe {
                let _ = DestroyWindow(win.hwnd);
            }
        }
    }

    fn create_corner_window(
        &self,
        monitor: &MonitorInfo,
        corner: CornerPosition,
        size: i32,
    ) -> Result<CornerWindow> {
        let rc = monitor.rect;
        let (x, y) = match corner {
            CornerPosition::TopLeft => (rc.left, rc.top),
            CornerPosition::TopRight => (rc.right - size, rc.top),
            CornerPosition::BottomLeft => (rc.left, rc.bottom - size),
            CornerPosition::BottomRight => (rc.right - size, rc.bottom - size),
        };

        let ex_style = WS_EX_LAYERED
            | WS_EX_TRANSPARENT
            | WS_EX_TOPMOST
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE;

        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                OVERLAY_CLASS_NAME,
                w!(""),
                WS_POPUP,
                x,
                y,
                size,
                size,
                HWND::default(),
                None,
                self.hinstance,
                None,
            )?
        };

        let bgra = render_corner_bgra(corner, size, &self.style);
        if let Err(e) = update_layered_bitmap(hwnd, x, y, size, &bgra) {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return Err(e);
        }

        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        raise_over_taskbar(hwnd);

        Ok(CornerWindow {
            hwnd,
            corner,
            x,
            y,
            size,
        })
    }
}

impl Drop for OverlayManager {
    fn drop(&mut self) {
        self.clear();
    }
}

fn register_overlay_class(hinstance: HINSTANCE) -> Result<()> {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(overlay_wnd_proc),
        hInstance: hinstance,
        lpszClassName: OVERLAY_CLASS_NAME,
        ..Default::default()
    };

    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        return Err(windows::core::Error::from_win32());
    }
    Ok(())
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn update_layered_bitmap(hwnd: HWND, x: i32, y: i32, size: i32, bgra: &[u8]) -> Result<()> {
    let expected_len = if size > 0 {
        (size as usize)
            .checked_mul(size as usize)
            .and_then(|px| px.checked_mul(4))
    } else {
        None
    };
    if expected_len != Some(bgra.len()) {
        return Err(windows::core::Error::new(
            windows::core::HRESULT(-2147024809), // E_INVALIDARG
            "corner bitmap buffer size mismatch",
        ));
    }

    unsafe {
        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return Err(windows::core::Error::from_win32());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(HWND::default(), screen_dc);
            return Err(windows::core::Error::from_win32());
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                // Negative height creates a top-down DIB matching render_corner_bgra row order.
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        let dib = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(h) => h,
            Err(e) => {
                let _ = DeleteDC(mem_dc);
                ReleaseDC(HWND::default(), screen_dc);
                return Err(e);
            }
        };

        if !bits.is_null() {
            ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
        }

        let old_obj = SelectObject(mem_dc, HGDIOBJ(dib.0));

        let dst_pos = POINT { x, y };
        let wnd_size = SIZE { cx: size, cy: size };
        let src_pos = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };

        let result = UpdateLayeredWindow(
            hwnd,
            screen_dc,
            Some(&dst_pos),
            Some(&wnd_size),
            mem_dc,
            Some(&src_pos),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );

        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND::default(), screen_dc);

        result
    }
}
