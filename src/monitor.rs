use std::mem::size_of;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorInfo {
    /// Absolute monitor bounds (rcMonitor), never work area (rcWork).
    pub rect: RECT,
    pub dpi: u32,
}

impl MonitorInfo {
    pub fn scaled_radius(&self, logical_px: i32) -> i32 {
        ((logical_px as f64 * self.dpi as f64) / 96.0)
            .round()
            .max(1.0) as i32
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    let ptr = &mut monitors as *mut Vec<MonitorInfo> as isize;

    unsafe {
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(enum_monitor_proc), LPARAM(ptr));
    }

    // Sort deterministically so monitor layout diffs are stable across notifications.
    monitors.sort_by_key(|m| (m.rect.left, m.rect.top, m.rect.right, m.rect.bottom, m.dpi));
    monitors
}

unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _clip_rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let monitors = &mut *(data.0 as *mut Vec<MonitorInfo>);

    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    if GetMonitorInfoW(hmonitor, &mut mi).as_bool() {
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        if GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_err()
            || dpi_x == 0
        {
            dpi_x = 96;
        }

        monitors.push(MonitorInfo {
            rect: mi.rcMonitor,
            dpi: dpi_x,
        });
    }

    BOOL(1)
}
