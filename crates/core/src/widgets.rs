//! Declarative catalog of 42 hand-curated Windows Soul widgets powering both the
//! `Win+W` Glass Widgets Board and bar islands.
use crate::config::{Island, WidgetSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetCat {
    All,
    System,
    Windows,
    Productivity,
    Media,
    Home,
    DevAi,
}

impl WidgetCat {
    pub const ALL: &'static [WidgetCat] = &[WidgetCat::All, WidgetCat::System, WidgetCat::Windows, WidgetCat::Productivity, WidgetCat::Media, WidgetCat::Home, WidgetCat::DevAi];
    pub fn label(self) -> &'static str {
        match self {
            WidgetCat::All => "All",
            WidgetCat::System => "System",
            WidgetCat::Windows => "Windows",
            WidgetCat::Productivity => "Productivity",
            WidgetCat::Media => "Media",
            WidgetCat::Home => "Home",
            WidgetCat::DevAi => "Dev & AI",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WidgetSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub cat: WidgetCat,
    pub default_size: WidgetSize,
    /// Optional matching bar island that can also be toggled directly onto the floating bar.
    pub island: Option<Island>,
}

impl WidgetSpec {
    /// Every widget in the 50-widget catalog can be pinned straight onto the floating bar.
    pub const fn bar_island(&self) -> Island {
        match self.island {
            Some(i) => i,
            None => Island::Card(self.id),
        }
    }
}

pub fn next_size(s: WidgetSize) -> WidgetSize {
    match s {
        WidgetSize::Compact => WidgetSize::Wide,
        WidgetSize::Wide => WidgetSize::Large,
        WidgetSize::Large => WidgetSize::Compact,
    }
}

/// All 50 hand-curated widgets across 6 categories:
/// System (8), Windows Control (11), Productivity (11), Media & Craft (5), Home & Life (6), Dev & AI (9).
pub const CATALOG: &[WidgetSpec] = &[
    // ── System & Hardware (8) ────────────────────────────────────────────────
    WidgetSpec { id: "cpu", name: "CPU & Cores", summary: "Live processor load, sparkline and top task", cat: WidgetCat::System, default_size: WidgetSize::Compact, island: Some(Island::Cpu) },
    WidgetSpec { id: "gpu", name: "GPU & VRAM", summary: "Graphics engine load, DXGI VRAM meter and adapter", cat: WidgetCat::System, default_size: WidgetSize::Compact, island: Some(Island::Gpu) },
    WidgetSpec {
        id: "memory",
        name: "Memory Pressure",
        summary: "RAM utilization ring, free memory and top consumer",
        cat: WidgetCat::System,
        default_size: WidgetSize::Compact,
        island: Some(Island::Memory),
    },
    WidgetSpec { id: "disks", name: "Storage & Disks", summary: "Free space bars across every local volume", cat: WidgetCat::System, default_size: WidgetSize::Wide, island: Some(Island::Disk) },
    WidgetSpec { id: "network", name: "Network & Ping", summary: "Live down/up speed, local IP and latency", cat: WidgetCat::System, default_size: WidgetSize::Wide, island: Some(Island::Network) },
    WidgetSpec { id: "battery", name: "Power & Battery", summary: "Charge level, power mode and instant plan switch", cat: WidgetCat::System, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "uptime", name: "System Uptime", summary: "Time since last boot, core count and health", cat: WidgetCat::System, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "top-procs", name: "Top Processes", summary: "Live heaviest apps with click-to-focus", cat: WidgetCat::System, default_size: WidgetSize::Wide, island: None },
    // ── Windows Native Control (8) ───────────────────────────────────────────
    WidgetSpec {
        id: "quick-toggles",
        name: "Quick Toggles",
        summary: "One-click Quiet, Focus, Dark, Mic, Caffeine and Night Light",
        cat: WidgetCat::Windows,
        default_size: WidgetSize::Wide,
        island: None,
    },
    WidgetSpec { id: "display", name: "Display & HDR", summary: "Refresh rate, HDR and Night Light per screen", cat: WidgetCat::Windows, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "caffeine", name: "Keep Awake", summary: "Prevent sleep and screen timeout with timer presets", cat: WidgetCat::Windows, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "recycle-bin", name: "Recycle Bin", summary: "Trash item count, reclaimed space and 1-click empty", cat: WidgetCat::Windows, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "usb-eject", name: "Removable Drives", summary: "Mounted USB volumes with safe 1-click eject", cat: WidgetCat::Windows, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "desktops", name: "Virtual Desktops", summary: "Active desktop strip with prev, next and new desktop", cat: WidgetCat::Windows, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "workspaces", name: "Window Layouts", summary: "Save and restore open window arrangements", cat: WidgetCat::Windows, default_size: WidgetSize::Wide, island: None },
    WidgetSpec {
        id: "window-rescue",
        name: "Window Rescue",
        summary: "Auto-save and restore multi-monitor layouts after sleep",
        cat: WidgetCat::Windows,
        default_size: WidgetSize::Compact,
        island: None,
    },
    WidgetSpec { id: "tweaks", name: "Annoyance Shield", summary: "Reversible Windows 11 fixes with update drift guard", cat: WidgetCat::Windows, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "startup", name: "Startup Tamer", summary: "Toggle boot programs cleanly with Task Manager parity", cat: WidgetCat::Windows, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "privacy", name: "Mic & Cam Guard", summary: "Live privacy monitor with instant global mic mute", cat: WidgetCat::Windows, default_size: WidgetSize::Compact, island: None },
    // ── Productivity & Time (9) ──────────────────────────────────────────────
    WidgetSpec { id: "clock", name: "Clock & Date", summary: "Crisp timepiece with greeting and today's date", cat: WidgetCat::Productivity, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "world-clock", name: "World Clocks", summary: "Track multiple time zones side by side", cat: WidgetCat::Productivity, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "pomodoro", name: "Focus & Pomodoro", summary: "25/5 focus timer, presets and cycle counter", cat: WidgetCat::Productivity, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "stopwatch", name: "Stopwatch & Laps", summary: "Live split timer with pause, lap and reset", cat: WidgetCat::Productivity, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "todo", name: "Tasks & To-Do", summary: "Interactive task checklist synced with Home", cat: WidgetCat::Productivity, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "scratchpad", name: "Scratchpad Notes", summary: "Persistent sticky notes that stay across reboots", cat: WidgetCat::Productivity, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "calendar", name: "Today's Agenda", summary: "Upcoming meetings and events with join times", cat: WidgetCat::Productivity, default_size: WidgetSize::Wide, island: None },
    WidgetSpec {
        id: "countdown",
        name: "Countdown Milestones",
        summary: "Days left until birthdays, trips and deadlines",
        cat: WidgetCat::Productivity,
        default_size: WidgetSize::Compact,
        island: None,
    },
    WidgetSpec { id: "habits", name: "Daily Habits", summary: "Streak-tracking daily check-ins stored locally", cat: WidgetCat::Productivity, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "drop-shelf", name: "Drop Shelf", summary: "Park dragged files across apps, drag all or 1-click Zip", cat: WidgetCat::Productivity, default_size: WidgetSize::Wide, island: None },
    WidgetSpec {
        id: "snippets",
        name: "Quick Snippets",
        summary: "1-click reusable text templates with dynamic date tokens",
        cat: WidgetCat::Productivity,
        default_size: WidgetSize::Wide,
        island: None,
    },
    // ── Media, Audio & Visual Craft (5) ──────────────────────────────────────
    WidgetSpec { id: "media", name: "Now Playing", summary: "Album art, track progress and playback controls", cat: WidgetCat::Media, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "audio-mixer", name: "Audio Mixer", summary: "Output device switcher and per-app volume control", cat: WidgetCat::Media, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "soundscape", name: "Focus Soundscape", summary: "Procedural Rain, Brown, Pink and Fireplace audio", cat: WidgetCat::Media, default_size: WidgetSize::Wide, island: None },
    WidgetSpec {
        id: "wallpaper",
        name: "Wallpaper Deck",
        summary: "Quick desktop wallpaper switcher and theme preview",
        cat: WidgetCat::Media,
        default_size: WidgetSize::Wide,
        island: Some(Island::Wallpaper),
    },
    WidgetSpec { id: "color-studio", name: "Color Studio", summary: "Recent picked colors with WCAG contrast ratings", cat: WidgetCat::Media, default_size: WidgetSize::Wide, island: None },
    // ── Home, Weather & Life (5) ─────────────────────────────────────────────
    WidgetSpec {
        id: "hearth",
        name: "Hearth Hub",
        summary: "Dinner plan, interactive chores, groceries and chat",
        cat: WidgetCat::Home,
        default_size: WidgetSize::Large,
        island: Some(Island::Hearth),
    },
    WidgetSpec { id: "weather", name: "Weather & Wind", summary: "Current conditions, wind speed and forecast", cat: WidgetCat::Home, default_size: WidgetSize::Wide, island: None },
    WidgetSpec {
        id: "sports",
        name: "Game Day Scoreboard",
        summary: "Live NFL, NBA, MLB and NHL scores and next games",
        cat: WidgetCat::Home,
        default_size: WidgetSize::Wide,
        island: Some(Island::Sports),
    },
    WidgetSpec { id: "screen-time", name: "Screen Time", summary: "Daily app breakdown and focus balance", cat: WidgetCat::Home, default_size: WidgetSize::Wide, island: Some(Island::ScreenTime) },
    WidgetSpec { id: "bookmarks", name: "Quick Launchers", summary: "One-click pinned URLs, folders and tools", cat: WidgetCat::Home, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "beam", name: "Soul Beam", summary: "Zero-app local Wi-Fi AirDrop between phone and PC", cat: WidgetCat::Home, default_size: WidgetSize::Compact, island: None },
    // ── Developer & AI Power Tools (7) ───────────────────────────────────────
    WidgetSpec { id: "ai-agents", name: "AI Agents Mission", summary: "Live Antigravity and T3 Code sessions and alerts", cat: WidgetCat::DevAi, default_size: WidgetSize::Wide, island: None },
    WidgetSpec {
        id: "ai-limits",
        name: "AI Usage Budgets",
        summary: "Claude, Codex and Gemini quota rings and resets",
        cat: WidgetCat::DevAi,
        default_size: WidgetSize::Wide,
        island: Some(Island::Ai),
    },
    WidgetSpec { id: "github", name: "GitHub Activity", summary: "Daily commit streak and contribution heatmap", cat: WidgetCat::DevAi, default_size: WidgetSize::Wide, island: Some(Island::Github) },
    WidgetSpec { id: "dev-ports", name: "Localhost Dev Ports", summary: "Live listening TCP dev servers with open and kill", cat: WidgetCat::DevAi, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "git-repos", name: "Git Repo Status", summary: "Branch and dirty file badges for local workspaces", cat: WidgetCat::DevAi, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "clipboard", name: "Clipboard Vault", summary: "Recent text, images and quick paste actions", cat: WidgetCat::DevAi, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "totp", name: "2FA Vault", summary: "DPAPI-encrypted local TOTP codes with 30s countdown", cat: WidgetCat::DevAi, default_size: WidgetSize::Wide, island: None },
    WidgetSpec { id: "updates", name: "App Updates", summary: "Silent WinGet update check and 1-click Update All", cat: WidgetCat::DevAi, default_size: WidgetSize::Compact, island: None },
    WidgetSpec { id: "profiles", name: "Action Profiles", summary: "Switch Work, Gaming and Chill setups in one click", cat: WidgetCat::DevAi, default_size: WidgetSize::Compact, island: None },
];

pub fn find(id: &str) -> Option<&'static WidgetSpec> {
    CATALOG.iter().find(|w| w.id == id)
}

pub fn filter(cat: WidgetCat, query: &str) -> Vec<&'static WidgetSpec> {
    let q = query.trim().to_lowercase();
    CATALOG
        .iter()
        .filter(|w| cat == WidgetCat::All || w.cat == cat)
        .filter(|w| q.is_empty() || w.name.to_lowercase().contains(&q) || w.summary.to_lowercase().contains(&q) || w.id.contains(&q))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_has_50_unique_widgets() {
        assert_eq!(CATALOG.len(), 50);
        let ids: HashSet<&str> = CATALOG.iter().map(|w| w.id).collect();
        assert_eq!(ids.len(), CATALOG.len(), "duplicate widget id in catalog");
        for cat in [WidgetCat::System, WidgetCat::Windows, WidgetCat::Productivity, WidgetCat::Media, WidgetCat::Home, WidgetCat::DevAi] {
            assert!(!filter(cat, "").is_empty(), "empty category {cat:?}");
        }
        assert!(filter(WidgetCat::All, "vram").iter().any(|w| w.id == "gpu"));
        assert!(filter(WidgetCat::DevAi, "port").iter().any(|w| w.id == "dev-ports"));
        assert_eq!(next_size(WidgetSize::Compact), WidgetSize::Wide);
        assert_eq!(next_size(WidgetSize::Wide), WidgetSize::Large);
        assert_eq!(next_size(WidgetSize::Large), WidgetSize::Compact);
        // Every single widget must have a unique bar_island that round-trips through TOML.
        let islands: HashSet<Island> = CATALOG.iter().map(WidgetSpec::bar_island).collect();
        assert_eq!(islands.len(), CATALOG.len(), "every widget must map to a unique bar island");
        for spec in CATALOG {
            let mut cfg = crate::config::Config::default();
            let isl = spec.bar_island();
            if !cfg.bar.order.contains(&isl) {
                cfg.bar.order.push(isl);
            }
            let back = crate::config::Config::parse(&toml::to_string_pretty(&cfg).unwrap());
            assert!(back.bar.order.contains(&isl), "island {isl:?} failed TOML round-trip");
        }
    }
}
