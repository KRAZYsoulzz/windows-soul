//! Things the user keeps: to-dos, own events, screen time. Plain JSON files, written atomically.
use crate::date::Date;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

/// The text of a file, or `None` if there is no such file. What the program cannot read it would
/// replace with the next save, so a file that is busy is tried again, and one that is not proper
/// text is copied to `.bad` first.
pub fn read(path: &Path) -> Option<String> {
    for wait in [0, 50, 150, 400, 900] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        match std::fs::read(path) {
            Ok(b) => {
                if let Some(b) = b.strip_prefix(&[0xff, 0xfe]) {
                    // What Notepad calls Unicode.
                    return Some(String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()));
                }
                let b = b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&b);
                if std::str::from_utf8(b).is_err() {
                    let _ = std::fs::copy(path, path.with_extension("bad"));
                }
                return Some(String::from_utf8_lossy(b).into_owned());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {}
        }
    }
    let _ = std::fs::rename(path, path.with_extension("bad"));
    None
}

/// Reads a file, or gives the default. A file that makes no sense is kept as `.bad`.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Some(text) = read(path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        let _ = std::fs::rename(path, path.with_extension("bad"));
        T::default()
    })
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    write_atomic(path, serde_json::to_string_pretty(value)?.as_bytes())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    // Or a power cut could leave the new name with nothing behind it.
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// A timer that outlives a restart of the program.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptTimer {
    pub total: i64,
    /// Milliseconds that were left when it was written down.
    pub left: i64,
    /// That moment, in seconds since 1970.
    pub at: i64,
    pub paused: bool,
    pub focus: bool,
}
impl KeptTimer {
    /// Milliseconds left now, if it still runs.
    pub fn now(&self, utc: i64) -> Option<i64> {
        let gone = if self.paused { 0 } else { (utc - self.at).max(0) * 1000 };
        Some(self.left - gone).filter(|l| self.total > 0 && *l > 0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub text: String,
    pub done: bool,
    pub day: Date,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnEvent {
    pub title: String,
    pub start: i64,
    pub uid: String,
    pub source_id: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScreenTime {
    /// Day → app → seconds.
    pub days: BTreeMap<String, BTreeMap<String, i64>>,
}

impl ScreenTime {
    pub fn add(&mut self, day: Date, app: &str, secs: i64) {
        *self.days.entry(day.key()).or_default().entry(app.to_string()).or_default() += secs;
        let oldest = day.add(-60).key();
        self.days.retain(|k, _| *k >= oldest);
    }
    pub fn total(&self, day: Date) -> i64 {
        self.days.get(&day.key()).map_or(0, |d| d.values().sum())
    }
    pub fn top(&self, day: Date, n: usize) -> Vec<(String, i64)> {
        let mut v: Vec<_> = self.days.get(&day.key()).into_iter().flatten().map(|(a, s)| (a.clone(), *s)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }
}

/// Frecency tracker for Start launcher: frequently and recently chosen items float to the top.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frecency {
    pub items: BTreeMap<String, FrecencyEntry>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrecencyEntry {
    pub count: u32,
    pub last: i64,
}
impl Frecency {
    pub fn record(&mut self, key: &str, now: i64) {
        if key.is_empty() {
            return;
        }
        let e = self.items.entry(key.to_string()).or_default();
        e.count = e.count.saturating_add(1);
        e.last = now;
        // Keep bounded to the 400 most recently used entries.
        if self.items.len() > 400 {
            let mut by_age: Vec<(String, i64)> = self.items.iter().map(|(k, v)| (k.clone(), v.last)).collect();
            by_age.sort_by_key(|x| x.1);
            for (k, _) in by_age.into_iter().take(self.items.len() - 400) {
                self.items.remove(&k);
            }
        }
    }
    /// Score boost in `0..=260` combining frequency and recency half-life.
    pub fn boost(&self, key: &str, now: i64) -> i32 {
        let Some(e) = self.items.get(key) else { return 0 };
        let age_hours = ((now - e.last).max(0) as f64) / 3600.0;
        let recency = match age_hours {
            h if h < 4.0 => 4.0,
            h if h < 24.0 => 2.8,
            h if h < 168.0 => 1.6,
            h if h < 720.0 => 0.8,
            _ => 0.35,
        };
        ((e.count.min(40) as f64).ln_1p() * 48.0 * recency).round().min(260.0) as i32
    }
}

/// Persistent quick scratchpad sticky notes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StickyNote {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    pub updated: i64,
}

/// Daily habit streak entry for the Habit Tracker widget.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habit {
    pub name: String,
    /// `YYYY-MM-DD` keys of completed days.
    pub days: Vec<String>,
}
impl Habit {
    pub fn done_on(&self, day: Date) -> bool {
        self.days.iter().any(|d| d == &day.key())
    }
    pub fn toggle(&mut self, day: Date) {
        let k = day.key();
        if let Some(i) = self.days.iter().position(|d| d == &k) {
            self.days.remove(i);
        } else {
            self.days.push(k);
            self.days.sort();
            self.days.dedup();
            if self.days.len() > 120 {
                self.days.drain(0..self.days.len() - 120);
            }
        }
    }
    pub fn streak(&self, today: Date) -> u32 {
        let start = if self.done_on(today) { 0 } else { 1 };
        (start..120i64).take_while(|i| self.done_on(today.add(-i))).count() as u32
    }
}

/// Countdown milestone (birthday, trip, release, game day).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Milestone {
    pub title: String,
    pub date: Date,
}

/// Saved window workspace arrangement.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWindow {
    pub app_id: String,
    pub exe: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub name: String,
    pub windows: Vec<SavedWindow>,
}

/// Picked colour history (most recent first, max 16).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorLog {
    pub colors: Vec<String>,
}
impl ColorLog {
    pub fn push(&mut self, hex: String) {
        let h = hex.to_uppercase();
        self.colors.retain(|c| c != &h);
        self.colors.insert(0, h);
        self.colors.truncate(16);
    }
}

/// User-saved scratchpad, habits, milestones, workspaces, and colour palette history.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vault {
    pub notes: Vec<StickyNote>,
    pub habits: Vec<Habit>,
    pub milestones: Vec<Milestone>,
    pub workspaces: Vec<Workspace>,
    pub colors: ColorLog,
    /// Custom quick-launch bookmarks: `(label, target_or_url)`.
    pub bookmarks: Vec<(String, String)>,
    /// Watched local Git repository paths.
    pub repos: Vec<String>,
    /// World clock zones: `(label, utc_offset_minutes)`.
    pub clocks: Vec<(String, i32)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_timer_goes_on() {
        let t = KeptTimer { total: 600, left: 90_000, at: 1000, paused: false, focus: true };
        assert_eq!((t.now(1002), t.now(990), t.now(1090)), (Some(88_000), Some(90_000), None));
        assert_eq!(KeptTimer { paused: true, ..t }.now(5000), Some(90_000));
        assert_eq!(KeptTimer::default().now(0), None);
    }
    #[test]
    fn broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("soul-test-{}.json", std::process::id()));
        std::fs::write(&p, "{oops").unwrap();
        let v: Vec<Todo> = load(&p);
        assert!(v.is_empty() && p.with_extension("bad").exists());
        save(&p, &vec![Todo { text: "x".into(), done: true, day: Date::new(2026, 1, 2) }]).unwrap();
        assert_eq!(load::<Vec<Todo>>(&p).len(), 1);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(p.with_extension("bad"));
    }
    #[test]
    fn reads_what_editors_write() {
        let p = std::env::temp_dir().join(format!("soul-read-{}.txt", std::process::id()));
        let bad = p.with_extension("bad");
        assert_eq!(read(&p), None);
        for (bytes, text, kept) in [(&b"\xef\xbb\xbf\xc5\xbb"[..], "Ż", false), (b"\xff\xfe\x7b\x01a\0", "Ża", false), (b"a = \xaf", "a = \u{fffd}", true)] {
            std::fs::write(&p, bytes).unwrap();
            assert_eq!((read(&p).as_deref(), bad.exists()), (Some(text), kept));
        }
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bad);
    }
    #[test]
    fn screen_time() {
        let mut s = ScreenTime::default();
        let d = Date::new(2026, 12, 24);
        s.add(d.add(-100), "Old", 5);
        s.add(d, "Edge", 60);
        s.add(d, "Notepad", 90);
        s.add(d, "Edge", 60);
        assert_eq!((s.total(d), s.top(d, 1)), (210, vec![("Edge".into(), 120)]));
        assert_eq!(s.days.len(), 1);
    }
    #[test]
    fn frecency_habits_and_colors() {
        let mut f = Frecency::default();
        f.record("app:code", 10_000);
        f.record("app:code", 10_050);
        assert!(f.boost("app:code", 10_100) > f.boost("app:code", 10_100 + 86400 * 10));
        assert_eq!(f.boost("unknown", 10_100), 0);

        let d = Date::new(2026, 12, 26);
        let mut h = Habit { name: "Hydrate".into(), days: vec![] };
        h.toggle(d.add(-2));
        h.toggle(d.add(-1));
        h.toggle(d);
        assert_eq!(h.streak(d), 3);
        h.toggle(d);
        assert_eq!(h.streak(d), 2);

        let mut cl = ColorLog::default();
        cl.push("#7aa2f7".into());
        cl.push("#ffffff".into());
        cl.push("#7aa2f7".into());
        assert_eq!(cl.colors, ["#7AA2F7", "#FFFFFF"]);
    }
}
