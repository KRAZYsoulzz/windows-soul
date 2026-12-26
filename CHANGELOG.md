# Changes

What is under a version here becomes the text of its release, and what Windows Soul shows before it updates.

## 0.5.0

### New

- **Complete Windows Soul Rebrand** — Renamed binary (`windows-soul.exe`), workspace crates (`soul-*`), data paths (`%LOCALAPPDATA%\Windows Soul`), custom studio prism emblem, and seamless live handover from older versions.
- **Native `Win+W` Glass Widgets Board & 42-Widget Catalog** — Customizable 3-column bento glass grid (`Compact`, `Wide`, `Large`), searchable Gallery across 6 categories (*System*, *Windows*, *Productivity*, *Media*, *Home*, *Dev & AI*), and 1-click Bar Island pinning.
- **Deep Windows 11 Native Control** — Per-monitor Refresh Rate & HDR toggles, native Night Light toggle, Keep-Awake ("Caffeine") timer, safe USB drive eject, Recycle Bin manager, Virtual Desktops switcher, Window Workspace Layouts, Always-on-Top pinning, and `Win+Alt` keyboard window tiling hotkeys.
- **Native Offline OCR & Smart Clipboard** — Extract text from screenshots and clipboard images offline via `Windows.Media.Ocr`, plus contextual Format JSON, URL decode, Base64 decode, case transforms, text stats, and WCAG contrast badges on colour clips.
- **Native WASAPI Procedural Focus Soundscape** — Real-time Rain, Brown Noise, Pink Noise, and Fireplace synthesizer with zero external audio files and zero idle CPU when stopped.
- **DXGI GPU & VRAM Island + Clickable Top Processes** — Live GPU utilization sparkline, VRAM bar, adapter info, and interactive process list with click-to-focus and right-click menu.
- **Antigravity & AI Agents Mission Control** — Live local Antigravity and T3 Code session tracker with waiting/approval alerts and focus-aware toast suppression.
- **Interactive Hearth Hub & Multi-League Game Day** — Dynamic scrollable Hearth panel (dinner plan, interactive chore toggle with offline rollback, quick-add groceries, live family board reply, in-app setup) plus NFL/NBA/MLB/NHL scoreboard island.
- **Elevated Glass Materials & Media Polish** — 6 hand-curated Material presets (*Adaptive*, *Obsidian*, *Quartz*, *Liquid*, *Hearth*, *Midnight*) with optical micro-grain, 4 compositor audio visualizer styles (*Bars*, *Wave*, *Pulse*, *Minimal*), harmonic dual-tone gradients, unified interface scale, and diagonal hover safe-corridor.
- **Diagnostics, Auto-Quiet & Hot-Reload** — `Settings → Diagnostics` live memory/cache/monitor inspector with config backup export, Auto-Quiet app rules (Zoom/Teams/OBS), Action Profiles (*Default*, *Work*, *Gaming*, *Chill*), and automatic `config.toml` hot-reload.

### Better

- Restored rounded-corner live DWM window previews with automatic minimized fallback, plus theme-native Oriel `Alt+Tab` with `~` same-app filter, `P` pin, and `M` minimize.
- Supercharged Start launcher with unit/temperature/base conversions, live `#hex`/`rgb()` swatch cards, persistent frecency ranking, custom search bangs, sticky notes, habits, and workspace commands.
- Clickable Bluetooth connect/disconnect, 1-click Microphone Mute (`Win+Shift+M`) with live Mic/Cam Privacy Guard, live latency (`1.1.1.1`) sparkline, and native zero-popup DNS flush.

## 0.4.1

### Fixed

- Maximized windows end where the bar begins. The space for the bar was not kept before, so it covered their edge.
- Pinned programs like Steam and Proton VPN have their icon back, and open with a click.
- Icons of programs in the background stay in the list. Some of them, Proton VPN for one, were gone after a moment.
- Windows of programs that run as administrator come back when you click them on the bar.
- Pins keep the order they have on the Windows taskbar, also when some of the programs are open already.
- Smooth no longer closes right after its start on some versions of Windows when there are a few notifications.
- The bar no longer waits for the Windows taskbar to answer. That could make it hang, most of all on older versions of Windows 11.
- Events that repeat every month show all their dates, and "the second Tuesday" or "the last working day" are understood.

### Better

- Win+B goes to the icons of programs in the background. The arrow keys move between them, and Shift+F10 or the menu key opens their
  menu.

Most of this comes from people who found the cause or sent the fix. Thank you @sakazux, @sh-ayu, @pyrosensei, @pabloescobar-reborn,
@sivasaiboggu and @MortezaFp!

## 0.4.0

### New

- Win+V opens what you copied: texts, links, colours, files, and pictures large enough to see. Type to search, and Enter puts it
  right where you were typing. What you need often can be kept for good.
- A screenshot flies into the pill and waits there for a few seconds. Drag it into a chat or a folder, or point at it for a closer
  look and draw on it. It goes away by itself and stays in the list. If you would rather not see it, there is a switch under
  *Settings → Notifications*.
- Everything in the list can be dragged out into any program.

### Better

- The bar no longer comes out over a game or a video in full screen when the pointer gets to the edge of the screen.

## 0.3.1

### Better

- A program started from Start, from search or from the bar has the keyboard at once. Before, you often had to click into it first,
  most of all with browsers.

## 0.3.0

### New

- The menu of an app in Start and in search opens the location of its file, and uninstalls it after a question. Apps from the Store
  also have a way to their settings there.
- The menu of an app on the bar opens the location of its file too.

### Better

- Menus over a panel are frosted, so that the text under them no longer shines through.

## 0.2.0

The first version to download, and the first that can replace itself with the next one.

### New

- Smooth looks for new versions. The pill says when there is one, a click shows what is new, and one more click brings it. If the
  new version does not start, the old one takes its place again.
- Windows can be moved by dragging their preview out of the bar, also to another screen.
- The agents of T3 Code can speak up in the pill when they need an answer. It is off until you switch it on under Notifications.
- Apps found by searching can be pinned to Start.

### Better

- Alt+Tab lays windows out wider than tall, so two or three of them are next to each other.
- A bar that hides comes back faster, and spreads out from where the pointer is.
- AI limits take less room: small rings on the bar, everything else after a click.
