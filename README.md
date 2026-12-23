# Curved Corners

A lightweight, event-driven Windows utility written in Rust that draws four click-through rounded corners at the absolute edges of every monitor—staying on top of the taskbar, Start menu, and shell flyouts—with **0% idle CPU**, a single standalone `.exe`, and minimal RAM usage.

![Platform](https://img.shields.io/badge/platform-Windows-0078D6?logo=windows&logoColor=white)
![Language](https://img.shields.io/badge/language-Rust-DEA584?logo=rust&logoColor=black)
![License](https://img.shields.io/badge/license-MIT-green)

## Features

- **Ultra-lightweight footprint**: Standalone release binary (~216 KB, stripped with LTO) using ~0.1–0.2 MB working set (~72 KB private WS in Task Manager, ~1.5 MB private commit) and **0% CPU at idle**—purely event-driven with no polling timers.
- **Per-monitor corner windows**: Spawns four small `radius × radius` layered windows per display at absolute monitor bounds (`rcMonitor`), never full-screen overlays, avoiding unnecessary memory and overdraw.
- **Crisp anti-aliased rendering**: 8×8 supersampled premultiplied-BGRA curve masks supporting **Circle** and **Squircle** (superellipse, $n = 4$) shapes.
- **Click-through & non-intrusive**: Uses `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` so corners never intercept clicks, steal focus, or clutter Alt+Tab or the taskbar.
- **Multi-monitor & Per-Monitor DPI v2 aware**: Scales radius per display DPI and rebuilds cleanly on resolution, DPI, display topology, and sleep/resume changes.
- **Event-driven topmost retention**: Stays above the taskbar and shell surfaces using `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`, `TaskbarCreated` recovery after Explorer restarts, `WM_DISPLAYCHANGE`, `WM_DPICHANGED`, `WM_SETTINGCHANGE`, and `WM_POWERBROADCAST`.
- **Tray menu & lazy native Settings window**: Programmatically generated tray icon (no external `.ico` required) with quick submenus and a native Win32 Settings window that is created only when opened and destroyed on close to free GDI/USER resources and memory.
- **Customization & persistence**:
  - Radius (`2–128 px` slider; presets `8`, `12`, `16`, `24`, `32`, `48 px`)
  - Shape (`Circle` / `Squircle`)
  - Color (`Black`, `Dark Gray`, `White`, or `Custom...` via Win32 color picker)
  - Opacity (`0–100%` slider; presets `100%`, `90%`, `75%`, `50%`, `25%`)
  - Per-corner toggles (Top-Left, Top-Right, Bottom-Left, Bottom-Right)
  - Launch at startup toggle (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\CurvedCorners`)
  - Settings persisted atomically to `%APPDATA%\curved-corners\config.json`
- **Single-instance guard**: Named mutex (`Local\CurvedCornersMutex`) prevents duplicate corner overlays.

## Requirements

- Windows 10 or Windows 11
- To build from source: [Rust](https://rustup.rs/) with the MSVC toolchain (`x86_64-pc-windows-msvc` and Visual Studio C++ Build Tools)

## Building & Running

Always run the **release** build for daily use. Debug builds keep a console subsystem and spawn a `conhost.exe` window (~16 MB extra RAM), whereas release builds compile as a silent GUI binary (`windows_subsystem = "windows"`).

```powershell
git clone https://github.com/AnjanRaj777/curved-corners-win.git
cd curved-corners-win

# Run unit tests
cargo test

# Build optimized release binary
cargo build --release

# Launch
.\target\release\curved-corners.exe
```

The compiled executable is written to `target\release\curved-corners.exe`.

> **Tip**: If you move `curved-corners.exe` to a permanent folder (e.g., `C:\Tools\`), toggle **Launch at Startup** off and back on from the tray menu so the Registry Run entry points to the new path.

## Usage

### System Tray
- **Double-click** the tray icon or choose **Settings...** to open the Settings window.
- **Right-click** the tray icon for quick menus: **Corners**, **Radius**, **Shape**, **Color**, **Opacity**, **Hide in Fullscreen**, **Launch at Startup**, and **Exit**.

### Command-Line Flags

Optional overrides can be passed on top of your saved configuration:

| Flag | Description | Example |
| :--- | :--- | :--- |
| `--settings` | Open the Settings window immediately on launch | `--settings` |
| `--shape <circle\|squircle>` | Override curve shape | `--shape squircle` |
| `--radius <2-128>` | Override logical corner radius (px at 96 DPI) | `--radius 24` |
| `--color <#RRGGBB>` | Override corner color in hex | `--color #000000` |
| `--opacity <0-255>` | Override corner opacity (`255` = 100%) | `--opacity 230` |
| `--corners <list\|all>` | Comma-separated corners (`tl`, `tr`, `bl`, `br`, or `all`) | `--corners tl,tr` |

Example:

```powershell
.\target\release\curved-corners.exe --shape squircle --radius 20 --corners tl,tr
```

### Configuration File

Settings are saved automatically as flat JSON at:

```text
%APPDATA%\curved-corners\config.json
```

```json
{
  "radius": 24,
  "shape": "circle",
  "color": "#000000",
  "opacity": 255,
  "top_left": true,
  "top_right": true,
  "bottom_left": true,
  "bottom_right": true,
  "hide_in_fullscreen": false
}
```

## Project Structure

```text
curved-corners/
├── app.manifest          # Per-Monitor DPI v2 manifest
├── build.rs              # Embeds app manifest during build
├── Cargo.toml            # Dependencies (windows crate only) & release profile
├── plan.md               # Architecture & phased implementation plan
└── src/
    ├── main.rs           # Entry point, single-instance mutex, message loop, working-set trim
    ├── config.rs         # Dependency-free JSON config load/save with size guard
    ├── monitor.rs        # EnumDisplayMonitors, rcMonitor bounds, DPI scaling
    ├── overlay.rs        # Corner window lifecycle & UpdateLayeredWindow
    ├── render.rs         # 8x8 supersampled Circle & Squircle BGRA rendering
    ├── z_order.rs        # EVENT_SYSTEM_FOREGROUND hook & HWND_TOPMOST retention
    ├── tray.rs           # Shell_NotifyIconW, runtime icon generation, popup menu
    ├── settings.rs       # Lazy native Win32 Settings window (destroyed on close)
    └── autostart.rs      # HKCU Run registry key toggle
```

## Roadmap

- [ ] Implement per-monitor fullscreen detection (`fullscreen.rs`) — the **Hide in fullscreen** toggle is already wired into the UI and config file, with automatic hiding/restoring planned next. See [plan.md](plan.md) for details.

## License

This project is licensed under the [MIT License](LICENSE).
