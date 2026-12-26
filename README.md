<p align="center"><img src="docs/images/banner.webp" width="100%" alt="Windows Soul floating bar over wallpapers: adaptive glass islands and central dynamic pill"></p>
<h1 align="center">Windows Soul</h1>
<p align="center">A hand-crafted native Windows 11 desktop shell: floating glass islands, custom glass backglow, deep Win11 control, and a 50-widget <code>Win+W</code> Glass Board.</p>

![Dark theme: quick settings, home panel and Start above the bar](docs/images/dark.jpg)

**Windows Soul** replaces the Windows 11 taskbar, Start menu, Alt+Tab, Quick Settings, Clipboard overlay, and Widgets Board with a single native Rust binary drawn directly by Windows' own DirectComposition + Direct2D compositor. Zero browser engine, zero DLL injection, zero elevation, zero background bloat — and your Windows taskbar always comes back cleanly.

> **Version 0.6.0.** Run `windows-soul.exe --try` to test beside the normal Windows taskbar without changing anything.

## Highlights

- **Floating Glass Bar, Curated Materials & Custom Backglow** — 6 physical glass material presets (*Adaptive*, *Obsidian*, *Quartz*, *Liquid*, *Hearth*, *Midnight*), GPU-composited custom-color **Glass Backglow**, deterministic optical micro-grain, top specular rim sheen, unified interface scale (70–135%), and diagonal hover safe-corridor geometry.
- **Native `Win+W` Glass Widgets Board + 50-Widget Gallery** — Responsive 3-column bento glass grid (`Compact`, `Wide`, `Large`) with layout customization, searchable Gallery across 6 categories (*System*, *Windows*, *Productivity*, *Media*, *Home*, *Dev & AI*), and 1-click Bar Island pinning.
- **Windows 11 Daily Pain-Point Killers** — **Floating Drop Shelf** (`Win+Shift+D`, drag-all & 1-click pure-Rust ZIP), **Spacebar QuickLook Preview** in File Explorer, **Per-App Audio Output Routing** (`IAudioPolicyConfigFactory`), **Multi-Monitor Window Rescue + DDC/CI Monitor Input Switching**, **Annoyance Shield** with Windows Update Drift Guard (`Settings → Windows`), **Global Paste as Plain Text (`Win+Shift+V`) & Quick Snippets**, **Soul Beam** zero-app local Wi-Fi AirDrop with vector QR code, **WinGet App Updater & Startup Tamer**, **DPAPI-Encrypted Local 2FA Vault** + silent OTP auto-clear, and **Everything-Speed Local File Search**.
- **Deep Windows 11 Native Control** — Per-monitor Refresh Rate & **HDR** switching (`DisplayConfig`), native **Night Light** toggle, **Keep-Awake ("Caffeine")** timer, safe **USB Eject** & **Recycle Bin** manager, **Virtual Desktops** switcher, **Window Workspace Layouts**, **Always-on-Top** pinning, and **Magnetic Snap Zones** (`Win+Alt+Arrows/C/T/PgUp/PgDn`).
- **Supercharged Start Launcher (`Win`)** — Frecency-ranked apps, unit/temperature/base conversions (`72f to c`, `0xff to bin`), live `#hex`/`rgb()` swatch cards, custom search bangs, and instant OS commands (`note ...`, `save layout ...`, `rain`, `flush dns`, `empty bin`, `snap left`).
- **Offline OCR & Smart Clipboard (`Win+V`)** — Native `Windows.Media.Ocr` text extraction on screenshots & images, contextual smart transforms (*Format JSON*, *URL decode*, *Base64 decode*, *Plain*, *UPPER/lower/Title Case*), live word/char/line stats, and WCAG contrast badges on color swatches.
- **Oriel Alt+Tab (`Alt+Tab`)** — Theme-native glass switcher with rounded live DWM thumbnails, `~` same-app filter, `P` Always-on-Top pin, `M` minimize, `Del` close, and instant type-to-filter.
- **Native Hardware & Dev Telemetry** — DXGI GPU/VRAM island, CPU/RAM/Disks/Network sparklines, live latency (`1.1.1.1`) & native `DnsFlushResolverCache`, **Localhost Dev Ports Radar**, **Git Repo Status**, **AI Usage Budgets** (Claude Code, Codex, Gemini, T3 Code), and **Antigravity / AI Agents Mission Control**.
- **Native WASAPI Procedural Focus Soundscape** — Zero-file real-time Rust audio synth (*Rain*, *Brown Noise*, *Pink Noise*, *Fireplace*) with smooth fade and zero idle CPU when stopped.
- **Interactive Hearth Family Hub & Multi-League Game Day** — Live dinner plan, interactive chore check-offs with offline rollback, quick-add groceries, family chat reply, and NFL/NBA/MLB/NHL live scoreboards.
- **Diagnostics & Live Hot-Reload** — `Settings → Diagnostics` live working-set RAM, cache, monitors/DPI, timestamped backup export, Auto-Quiet apps (Zoom/Teams/OBS), and automatic `config.toml` hot-reload.

## Keyboard Shortcuts

| Keys | Action |
|---|---|
| <kbd>Win</kbd> | Start and power launcher |
| <kbd>Win</kbd>+<kbd>W</kbd> | Glass Widgets Board & 50-widget gallery |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> | Strip formatting & paste plain text anywhere |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> | Floating Drop Shelf for parked files |
| <kbd>Space</kbd> *(Explorer)* | Instant QuickLook file preview |
| <kbd>Win</kbd>+<kbd>N</kbd> | Notifications drawer |
| <kbd>Win</kbd>+<kbd>X</kbd> | Native Power User menu |
| <kbd>Win</kbd>+<kbd>A</kbd> | Quick settings, Display & HDR, Action Profiles |
| <kbd>Win</kbd>+<kbd>B</kbd> | Focus notification-area tray icons |
| <kbd>Win</kbd>+<kbd>V</kbd> | Clipboard vault with OCR & smart transforms |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>M</kbd> | Global microphone mute toggle |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | Screen colour picker & Color Studio history |
| <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>←/→/↑/↓</kbd> | Snap active window to half/quadrant |
| <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>C</kbd> / <kbd>T</kbd> | Center Focus / Toggle Always-on-Top |
| <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>PgUp</kbd> / <kbd>PgDn</kbd> | Move active window across monitors |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | Switch to app on bar (<kbd>+Shift</kbd> for new window) |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | Oriel window switcher (`~` same app, `P` pin, `M` minimize, `Del` close) |

Every shortcut can be individually toggled in *Settings → Shortcuts*.

## Your Taskbar Always Comes Back

- Current taskbar state is persisted **before** hiding.
- An independent guard process restores the taskbar immediately if Windows Soul exits, crashes, or has its process tree killed.
- Zero system files modified, zero DLL injection, no administrator elevation required.
- Emergency restore at any time: `windows-soul.exe --restore`.

## Getting Started

Download `windows-soul.exe` from the [latest release](https://github.com/KRAZYsoulzz/windows-soul/releases/latest):

```powershell
windows-soul.exe --try        # Run beside Windows taskbar, no keys taken
windows-soul.exe              # Full floating shell
windows-soul.exe --install    # Install to %LOCALAPPDATA%\Programs\Windows Soul
windows-soul.exe --quit       # Quit cleanly and restore Windows taskbar
windows-soul.exe --uninstall  # Uninstall cleanly
```

Build from source on Windows 11 x64 with Rust 1.90+:

```powershell
cargo build --release -p soul-shell
# Output: target\release\windows-soul.exe
```

Configuration and user data live in `%LOCALAPPDATA%\Windows Soul` (overridable via `SOUL_HOME`). Hand-editing `config.toml` hot-reloads live.

## License

Free software under the GPL-3.0-only license (with `soul-shapes`, `soul-motion`, and `soul-compose` dual-licensed MIT / Apache-2.0). Based on upstream work credited in `LICENSE`. Windows Soul is an independent project, not affiliated with or endorsed by Microsoft.
