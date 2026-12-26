//! Multi-Monitor Window Rescue: snapshot window layouts per monitor topology and restore them after wake/KVM changes.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum monitor topologies remembered simultaneously.
const MAX_TOPOLOGIES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorRect {
    pub device: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub hwnd: isize,
    pub exe: String,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RescueMove {
    pub hwnd: isize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowRescue {
    pub snapshots: BTreeMap<String, Vec<SavedWindow>>,
    #[serde(skip)]
    pub undo: Vec<RescueMove>,
}

impl WindowRescue {
    /// Deterministic key representing the current display geometry (e.g. `"2560x1440@0,0|1920x1080@2560,0"`).
    pub fn topology_key(monitors: &[MonitorRect]) -> String {
        let mut parts: Vec<String> = monitors.iter().map(|m| format!("{}x{}@{},{}", m.w, m.h, m.x, m.y)).collect();
        parts.sort();
        parts.join("|")
    }

    /// Record a stable window snapshot for the given monitor topology.
    pub fn record(&mut self, monitors: &[MonitorRect], windows: Vec<SavedWindow>) {
        if monitors.is_empty() || windows.is_empty() {
            return;
        }
        let key = Self::topology_key(monitors);
        self.snapshots.insert(key, windows);
        while self.snapshots.len() > MAX_TOPOLOGIES {
            if let Some(first) = self.snapshots.keys().next().cloned() {
                self.snapshots.remove(&first);
            } else {
                break;
            }
        }
    }

    pub fn has_snapshot(&self, monitors: &[MonitorRect]) -> bool {
        let key = Self::topology_key(monitors);
        self.snapshots.get(&key).is_some_and(|v| !v.is_empty())
    }

    pub fn snapshot_count(&self, monitors: &[MonitorRect]) -> usize {
        let key = Self::topology_key(monitors);
        self.snapshots.get(&key).map_or(0, Vec::len)
    }

    /// Compute safe restore moves for windows that drifted away from the saved layout for `monitors`.
    /// Also saves an undo list so the user can revert with one click.
    pub fn plan_restore(&mut self, monitors: &[MonitorRect], current: &[SavedWindow]) -> Vec<RescueMove> {
        let key = Self::topology_key(monitors);
        let Some(saved) = self.snapshots.get(&key) else { return vec![] };
        if monitors.is_empty() {
            return vec![];
        }
        let mut moves = Vec::new();
        let mut undo = Vec::new();

        for cur in current {
            let matched = saved.iter().find(|s| s.hwnd == cur.hwnd).or_else(|| {
                let mut candidates = saved.iter().filter(|s| s.exe.eq_ignore_ascii_case(&cur.exe) && s.title == cur.title);
                let first = candidates.next()?;
                candidates.next().is_none().then_some(first)
            });
            let Some(target) = matched else { continue };
            let moved = (cur.x - target.x).abs() > 14 || (cur.y - target.y).abs() > 14 || (cur.w - target.w).abs() > 14 || (cur.h - target.h).abs() > 14 || cur.maximized != target.maximized;
            if !moved {
                continue;
            }
            // Clamp target position to ensure the window center lands on an active monitor.
            let (tx, ty, tw, th) = clamp_to_monitors(target.x, target.y, target.w, target.h, monitors);
            undo.push(RescueMove { hwnd: cur.hwnd, x: cur.x, y: cur.y, w: cur.w, h: cur.h, maximized: cur.maximized });
            moves.push(RescueMove { hwnd: cur.hwnd, x: tx, y: ty, w: tw, h: th, maximized: target.maximized });
        }
        if !undo.is_empty() {
            self.undo = undo;
        }
        moves
    }

    pub fn take_undo(&mut self) -> Vec<RescueMove> {
        std::mem::take(&mut self.undo)
    }
}

fn clamp_to_monitors(x: i32, y: i32, w: i32, h: i32, monitors: &[MonitorRect]) -> (i32, i32, i32, i32) {
    let cx = x + w / 2;
    let cy = y + h / 2;
    let visible = monitors.iter().any(|m| cx >= m.x && cx < m.x + m.w && cy >= m.y && cy < m.y + m.h);
    if visible {
        return (x, y, w.max(240), h.max(160));
    }
    let m = &monitors[0];
    let nw = w.clamp(240, m.w);
    let nh = h.clamp(160, m.h);
    let nx = x.clamp(m.x, m.x + m.w - nw);
    let ny = y.clamp(m.y, m.y + m.h - nh);
    (nx, ny, nw, nh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dual_monitors() -> Vec<MonitorRect> {
        vec![MonitorRect { device: "D1".into(), x: 0, y: 0, w: 2560, h: 1440 }, MonitorRect { device: "D2".into(), x: 2560, y: 0, w: 1920, h: 1080 }]
    }

    #[test]
    fn topology_key_is_order_independent() {
        let m = dual_monitors();
        let rev = vec![m[1].clone(), m[0].clone()];
        assert_eq!(WindowRescue::topology_key(&m), WindowRescue::topology_key(&rev));
    }

    #[test]
    fn rescues_displaced_window_and_provides_undo() {
        let m = dual_monitors();
        let mut r = WindowRescue::default();
        let saved = vec![
            SavedWindow { hwnd: 10, exe: "discord.exe".into(), title: "Discord".into(), x: 2600, y: 80, w: 1200, h: 900, maximized: false },
            SavedWindow { hwnd: 20, exe: "code.exe".into(), title: "Code".into(), x: 40, y: 40, w: 1800, h: 1200, maximized: false },
        ];
        r.record(&m, saved);

        // Windows wake dumped Discord onto Monitor 1 while Code stayed put.
        let after_wake = vec![
            SavedWindow { hwnd: 10, exe: "discord.exe".into(), title: "Discord".into(), x: 100, y: 100, w: 1200, h: 900, maximized: false },
            SavedWindow { hwnd: 20, exe: "code.exe".into(), title: "Code".into(), x: 42, y: 40, w: 1800, h: 1200, maximized: false },
        ];
        let moves = r.plan_restore(&m, &after_wake);
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].hwnd, 10);
        assert_eq!((moves[0].x, moves[0].y), (2600, 80));

        let undo = r.take_undo();
        assert_eq!(undo.len(), 1);
        assert_eq!((undo[0].x, undo[0].y), (100, 100));
        assert!(r.take_undo().is_empty());
    }
}
