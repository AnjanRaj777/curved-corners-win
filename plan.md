# Curved Corners — Project Plan

A lightweight, event-driven Windows desktop utility in **Rust** that renders four click-through rounded corners at the absolute edges of every monitor—staying topmost over the taskbar, Start menu, and shell flyouts—with zero idle CPU and a tray-only interface.

---

## 1. Locked v1 Specification

| Dimension | Decision |
| :--- | :--- |
| **Language & Runtime** | Rust (native Win32 via `windows` crate), single standalone `.exe`, no runtime dependencies |
| **Positioning** | Full monitor bounds (`MONITORINFO.rcMonitor`), never `rcWork` (work area) |
| **Window Architecture** | 4 small `radius × radius` layered windows per monitor (top-left, top-right, bottom-left, bottom-right) rather than 1 full-screen window per monitor—minimizes memory, avoids full-screen overdraw, and makes per-corner toggling trivial |
| **Layering** | `HWND_TOPMOST`, reasserted via `SetWindowPos(..., SWP_NOMOVE \| SWP_NOSIZE \| SWP_NOACTIVATE)` on events |
| **Input & Focus** | `WS_EX_LAYERED \| WS_EX_TRANSPARENT \| WS_EX_TOPMOST \| WS_EX_TOOLWINDOW \| WS_EX_NOACTIVATE` — 100% click-through, never steals focus, hidden from Alt+Tab and taskbar |
| **Defaults** | All 4 corners enabled, `24px` radius, circular/squircle default, solid black (`#000000`, `100%` opacity) |
| **Fullscreen Behavior** | **Stay visible** by default (preserves physical-display illusion); optional **Hide in fullscreen** toggle in tray |
| **Controls (Tray Only)** | Radius, curve shape (Circle / Squircle), color, opacity, individual corner toggles (TL/TR/BL/BR), hide-in-fullscreen toggle, launch at startup, exit |
| **Idle Resource Target** | `0%` CPU at idle (purely event-driven Win32 message loop + hooks, no polling timers) |

---

## 2. Technical Architecture

### 2.1 Crate & Module Structure

```text
curved-corners/
├── Cargo.toml
├── build.rs                  # Embeds app manifest (Per-Monitor DPI v2) + icon resources
├── assets/
│   └── icon.ico              # Tray icon
└── src/
    ├── main.rs               # Entry point, single-instance mutex, Win32 message loop
    ├── config.rs             # Persistent JSON/TOML config in %APPDATA%\curved-corners\
    ├── render.rs             # Premultiplied-BGRA mask generation (Circle & Squircle + AA)
    ├── overlay.rs            # Per-monitor corner window lifecycle & UpdateLayeredWindow
    ├── z_order.rs            # Event-driven raise_over_taskbar, SetWinEventHook, TaskbarCreated
    ├── monitor.rs            # EnumDisplayMonitors, DPI scaling, work-area vs rcMonitor
    ├── fullscreen.rs         # Per-monitor fullscreen/borderless app detection
    ├── tray.rs               # Native Shell_NotifyIconW + Win32 popup context menu
    └── autostart.rs          # HKCU\Software\Microsoft\Windows\CurrentVersion\Run toggle
```

### 2.2 Key Technical Details

1. **DPI Awareness**:
   - Embed a Windows application manifest declaring `PerMonitorV2` DPI awareness so `rcMonitor` coordinates and corner pixel sizes are exact on mixed-DPI multi-monitor setups.
   - Scale logical radius (`24px` at 96 DPI / 100%) by each monitor's DPI factor, or allow exact pixel sizing—consistent physical size across monitors of different scaling is achieved via `GetDpiForMonitor`.

2. **Anti-Aliased Premultiplied Alpha Rendering (`render.rs`)**:
   - Each corner window uses `UpdateLayeredWindow` with a 32-bit `BI_RGB` DIB section containing **premultiplied BGRA** pixels (`color * alpha / 255`).
   - Compute signed-distance-field (SDF) or 4x4/8x8 supersampled coverage for:
     - **Circular arc**: $(x - r)^2 + (y - r)^2 \ge r^2$
     - **Squircle (superellipse)**: $|(x - r)/r|^n + |(y - r)/r|^n \ge 1$ (e.g., $n = 4$ or $n = 5$ for Apple-style continuous curvature)
   - Smooth 1px anti-aliasing along the inner curve edge so corners look crisp without jaggedness.

3. **Event-Driven Topmost Retention (`z_order.rs`)**:
   - **Startup**: Place corners and call `raise_over_taskbar` on all corner HWNDs.
   - **Foreground changes**: `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, ..., WINEVENT_OUTOFCONTEXT)` → re-raise corners on the affected monitor(s).
   - **Explorer restarts**: `RegisterWindowMessageW("TaskbarCreated")` handled in the hidden controller window's `WndProc` → re-register tray icon and re-raise all corners.
   - **Display & power changes**: Handle `WM_DISPLAYCHANGE`, `WM_DPICHANGED`, `WM_SETTINGCHANGE`, and `WM_POWERBROADCAST` (`PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND`) → re-enumerate monitors, recreate/reposition corner windows, and re-raise.
   - *Phase 0 check*: Verify whether Windows 11 Start menu / Calendar flyout / Tray overflow triggers `EVENT_SYSTEM_FOREGROUND` reliably or if `EVENT_SYSTEM_CAPTURESTART` / `EVENT_OBJECT_CREATE` on shell classes is also needed.

4. **Hide-in-Fullscreen Detection (`fullscreen.rs`)**:
   - Only evaluated when the user enables **Hide in fullscreen** (zero overhead when off).
   - On `EVENT_SYSTEM_FOREGROUND` or `EVENT_OBJECT_LOCATIONCHANGE` (filtered to foreground window), check if the foreground window's `GetWindowRect` covers its monitor's `rcMonitor` and is not the desktop (`Progman`, `WorkerW`) or taskbar (`Shell_TrayWnd`, `Shell_SecondaryTrayWnd`).
   - Hide corners only on the monitor containing that fullscreen window; restore immediately when focus leaves or the window exits fullscreen.

---

## 3. Phased Implementation Plan

### Phase 0 — Core Proof-of-Concept (Layering & Input)
**Goal**: Prove the hardest Win32 mechanics before building UI or config.
- [x] Initialize Cargo project with `windows` crate (`Win32_Foundation`, `Win32_UI_WindowsAndMessaging`, `Win32_Graphics_Gdi`, `Win32_UI_HiDpi`, `Win32_System_Threading`).
- [x] Add `build.rs` + `PerMonitorV2` manifest.
- [x] Enumerate all monitors (`EnumDisplayMonitors`) and spawn 4 `24px` solid black circular corner windows at `rcMonitor` edges.
- [x] Implement `raise_over_taskbar` + `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` + `TaskbarCreated` + `WM_DISPLAYCHANGE` / `WM_POWERBROADCAST`.
- [x] **Execute Phase 0 Test List**:
  1. Open Start menu (corners clip Start's bottom/edge corners cleanly).
  2. Click the clock / calendar flyout (corners stay on top).
  3. Open tray overflow (corners stay on top).
  4. Enable auto-hide taskbar and hover to reveal/hide it.
  5. Restart `explorer.exe` via Task Manager (corners and tray icon recover automatically).
  6. Maximize an app (corners clip maximized window edges cleanly).
  7. Check second monitor's taskbar and corners.
  - **Exit Criteria**: Corners survive all 7 checks with zero flickering, zero click interception, and zero focus stealing.

### Phase 1 — Rendering Quality & Multi-Monitor Polish
**Goal**: Crisp anti-aliased curves, squircle support, and clean DPI/monitor hot-plug handling.
- [x] Implement SDF / supersampled alpha anti-aliasing in `render.rs`.
- [x] Add **Circle** and **Squircle** curve shapes.
- [x] Support custom **color** and **opacity** (premultiplied alpha).
- [x] Support **per-corner toggles** (TL, TR, BL, BR).
- [x] Handle monitor plug/unplug, resolution changes, and DPI scaling changes cleanly without orphaned windows.

### Phase 2 — Tray UI, Config Persistence & Autostart
**Goal**: Complete user controls via tray menu with zero-bloat UX.
- [x] Add native Win32 system tray icon (`Shell_NotifyIconW`) with `TaskbarCreated` recovery.
- [x] Build tray context menu:
  - **Corners** submenu: Top-Left, Top-Right, Bottom-Left, Bottom-Right (checkmarks)
  - **Radius** submenu: `8px`, `12px`, `16px`, `24px` (default), `32px`, `48px`
  - **Shape** submenu: `Circle`, `Squircle`
  - **Color** submenu: `Black` (default), `Dark Gray`, `White`, `Custom...` (Win32 `ChooseColorW` dialog)
  - **Opacity** submenu: `100%` (default), `90%`, `75%`, `50%`, `25%`
  - **Hide in Fullscreen** (checkmark toggle, default off)
  - **Launch at Startup** (checkmark toggle via `HKCU\...\Run`)
  - **Exit**
- [x] Add native Win32 **Settings window** (sliders for Radius/Opacity, Circle/Squircle radios, corner toggles, color presets + swatch + picker, reset defaults, live sync with tray menu).
- [x] Persist settings to `%APPDATA%\curved-corners\config.json` (atomic write) and load on startup.
- [x] Add single-instance named mutex so launching a second instance exits cleanly instead of duplicating corners.

### Phase 3 — Fullscreen Mode & Final Hardening
**Goal**: Reliable fullscreen toggle and release readiness.
- [ ] Implement per-monitor fullscreen detection (`fullscreen.rs`) when **Hide in fullscreen** is enabled.
- [ ] Test against borderless-windowed games, YouTube/browser fullscreen, and media players (VLC/mpv).
- [ ] Verify `0%` idle CPU and low memory footprint (< 5–10 MB RAM) in Task Manager / Process Explorer.
- [ ] Build release binary (`cargo build --release` with LTO + strip) and verify clean startup/shutdown.

---

## 4. Risks & Mitigations

| Risk | Mitigation |
| :--- | :--- |
| **Windows 11 Start/Flyout steals topmost without firing `EVENT_SYSTEM_FOREGROUND`** | Test immediately in Phase 0; if needed, also listen for `EVENT_SYSTEM_SWITCHEND` or `EVENT_OBJECT_FOCUS` filtered to shell window classes (`Windows.UI.Core.CoreWindow`, `XamlExplorerHostIslandWindow`). |
| **Flickering when Explorer or taskbar re-asserts topmost** | Only call `SetWindowPos` when needed, use `SWP_NOACTIVATE \| SWP_NOMOVE \| SWP_NOSIZE`, and avoid redrawing (`UpdateLayeredWindow`) unless radius/shape/color/opacity actually changed. |
| **Fullscreen detection false positives (e.g. Desktop or Wallpaper Engine)** | Explicitly ignore `Progman`, `WorkerW`, `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`, and cloaked (`DWMWA_CLOAKED`) windows. |
| **Rust toolchain not currently on PATH** | Install `rustup` + MSVC build tools (`Desktop development with C++` or `Build Tools for Visual Studio`) before Phase 0. |
