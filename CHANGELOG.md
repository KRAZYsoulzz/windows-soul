# Changes

What is under a version here becomes the text of its release, and what Windows Soul shows before it updates.

## 0.6.7

### Fixed

- **Accurate Team Colors & Logos on Upcoming Games** — `nextEvent` lookups now pull `/team/color` from the root ESPN team payload and fall back to `/team/logos/0/href` when `/team/logo` is absent. Fallback colors are now keyed by `(league, abbr)` so Dallas Stars (`NHL:DAL`) display Victory Green (`#20864c`) instead of Cowboys blue.

## 0.6.6

### Fixed

- **Faster Live Sports Updates** — Active league tabs (`NFL`, `NBA`, `MLB`, `NHL`) now auto-refresh right alongside your favorite teams (including live NFL drive plays when expanded), live games poll every `15s` (down from `45s`), and scheduled games today poll every `60s` (down from `15m`). Hovering over the Sports tab also immediately cancels the old timer and avoids clearing scores on transient network hiccups.
- **Next Game for All Favorite Teams** — Teams not on today's ESPN scoreboard now automatically fall back to ESPN's `nextEvent` team endpoint (cached 10 min) so every selected favorite team shows its upcoming game in the Favs tab.

### Removed

- **Messenger Chat Heads** — Removed the Messenger chat-heads extension bridge and floating bubble popover cleanly.

## 0.6.5

### Improved

- **Window-Aware Glass Shelf** — Upgraded the bar backdrop from a flat strip into a rounded frosted liquid-glass shelf (`Glass`) that **only appears when a window actually reaches the bar** on that monitor — keeping pure floating pills over the bare desktop.
- **Bespoke 3D Live Sports Displays (NBA, NHL, MLB)** — Built dedicated 3D perspective arenas matching NFL's craft: maple hardwood court with 3-point arcs, free-throw circles, lifted backboards/rims, and shot arc (`NBA`); frosted ice rink with goal creases, all 5 faceoff circles, 3D goal nets, and glowing puck trail (`NHL`); and lush mowed baseball diamond with warning track, clay infield, chalk foul lines, bases, pitcher's mound, and soaring stitched baseball arc (`MLB`).

## 0.6.4

### New

- **Full-Width Bar Backdrop** — Optional toggle in *Settings → Bar* adds a full-width themed strip and subtle edge hairline behind the floating islands so maximized windows don't reveal a bare strip of desktop wallpaper underneath.

## 0.6.3

### New

- **Unread Notification Badges on Bar Icons** — Apps with unread Windows toast notifications (like Discord) now show a crisp red count badge (`1`–`9+`) directly on their bar icon and `(N unread)` in the tooltip.
- **Messenger Chat Heads** — Inline replies and MV3 extension support with polished pill centering.
- **Hand-Crafted Widgets & Antigravity Mission Control** — Upgraded System, Windows, Productivity, Media, Weather, Home/Life, and Dev/AI widgets with inline settings, live Widget Gallery previews, spatial 3D Game Day, and grouped Antigravity rows with 1-click Voice Mode (`Ctrl+M`).

### Fixed

- **Notification Fallback (`wpndatabase.db`)** — When Windows denies or fails `UserNotificationListener` (common on unpackaged `.exe` builds), Windows Soul now falls back to reading active toast notifications read-only directly from `wpndatabase.db`.
- **Security & Stability** — Locked `BluetoothApis` to `System32`, guarded WinHTTP CRLF headers, excluded 2FA codes from clipboard history, ignored orphaned mic/webcam entries, and improved AI Agents panel row layout.

## 0.6.2

### New

- **QuickLook Upgrades** — PDF page previews with Prev/Next navigation, pure-Rust ZIP/ZIP64 archive inspection, long-path (>260 char) fix, and active Explorer tab matching.
- **System Tray, Wi-Fi & Focus Assist** — Full tray protocol with bar pinning, hover popups, and Settings unhide controls; Wi-Fi Forget, BLE GATT battery, honest Bluetooth feedback, and WPA3 fix; Windows Focus Assist WNF sync with toast actions and inline replies.

### Improved

- **Widget Telemetry & Stability Fixes** — Live bar pill readouts and inline board controls, IPv6 & Git worktree dev discovery, locale-safe WinGet & UWP startup detection, external DDC/CI brightness isolation, and configurable `search.roots`.

## 0.6.1

### Fixed

- **Live HUD Scale Slider** — Dragging the Fine scale slider now rescales the bar and all panels smoothly in place without tearing down windows, snapping back, or flashing the Windows taskbar behind it; the reserved AppBar strip updates cleanly on release.

### Improved

- **Antigravity Conversation Jump & Hearth Sync** — Clicking an Antigravity conversation jumps directly to it, plus live native Hearth passcode sync.
- **Widgets & Stability** — Trimmed redundant widgets (50 -> 35) and hardened Soul Beam, popups, scrolling, and config hot-reload.

## 0.6.0

### New

- **Custom-Color Glass Backglow** — GPU-composited rim-lit halo behind every floating island and glass panel (`Settings → Appearance → Glass backglow`), supporting Auto-Accent, 8 curated presets, custom `#rrggbb` hex, and intensity control.
- **Floating Drop Shelf (`Win+Shift+D`)** — Drag files onto the pill to hold them between apps and desktops, drag all out as a native Explorer batch, 1-click pure-Rust PKZIP archive, copy paths, or hand straight to Soul Beam.
- **Instant Spacebar File Preview (QuickLook / Peek)** — Tap `Space` on any selected file in File Explorer or right-click any file inside Windows Soul for an instant frosted preview of images (with 1-click OCR), code/text with line numbers, and folder contents.
- **Per-App Audio Output Routing** — Route individual running apps directly to Headphones, Speakers, or System Default right beside each app's slider in Quick Sound (`IAudioPolicyConfigFactory`).
- **Multi-Monitor Window Rescue + DDC/CI Input Switcher** — Automatically snapshots and restores multi-monitor window layouts after sleep/wake (with 1-click Undo), plus 1-click DDC/CI video input switching (`DP 1`, `HDMI 1`, `USB-C`) alongside refresh rate and HDR.
- **Windows 11 Annoyance Shield & Update Drift Guard** — 8 safe, reversible per-user fixes (`Settings → Windows`: Classic right-click menu, Disable Bing in Search, Block lockscreen/tips ads, Show file extensions, Show hidden files, Disable Aero Shake, Disable Snap Assist, Hide Copilot bloat) with automatic Windows Update drift alerts.
- **Global Paste as Plain Text (`Win+Shift+V`) & Quick Snippets** — Strip webpage formatting into any app everywhere, plus reusable `;trigger` templates (`{{date}}`, `{{time}}`, `{{iso}}`, `{{clip}}`) right inside Start and Settings.
- **Soul Beam (Zero-App Local Wi-Fi AirDrop)** — Private PIN-protected LAN transfer with an on-device vector QR code: scan with any phone camera to beam photos/files into your Drop Shelf or pull PC files and clipboard text back to your phone.
- **1-Click WinGet App Updater & Startup Tamer** — Silent background `winget` update scanner with 1-click per-app or Update All, paired with native Task Manager `StartupApproved` toggles.
- **Local DPAPI-Encrypted 2FA Vault & Silent OTP Auto-Clear** — Pure-Rust RFC 6238 TOTP authenticator (`SHA-1`/`256`/`512`) encrypted at rest with Windows DPAPI (works even with Windows notifications completely off), plus automatic removal of Windows Action Center code toasts after capture.
- **Everything-Speed Instant Local File Search & 50-Widget Catalog** — Sub-2ms in-memory profile & workspace file indexer powering Start, plus 8 new widgets bringing the `Win+W` Gallery to 50 hand-curated widgets.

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
