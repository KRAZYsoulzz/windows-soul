//! Read-only watcher for active browser downloads in the user's Downloads folder.
//!
//! Uses OS directory change notifications (`FindFirstChangeNotificationW`) so it sleeps with zero
//! polling whenever no partial download files (`.crdownload`, `.part`, `.tmp`) exist.
use crate::Post;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::core::HSTRING;
use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
};
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// An active partial download observed in the Downloads folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    /// Clean filename with the partial suffix (`.crdownload`, `.part`, `.tmp`) removed.
    pub name: String,
    /// Full path to the partial file on disk.
    pub path: String,
    /// Bytes written so far.
    pub bytes: u64,
    /// Total expected bytes, if known.
    pub total: Option<u64>,
    /// Estimated transfer rate in bytes per second.
    pub speed: f64,
    /// Completion ratio in `0.0..=1.0` when total size is known.
    pub progress: Option<f32>,
}

const PARTIAL_EXTS: &[&str] = &["crdownload", "part", "tmp"];

/// Resolves the current user's Downloads directory.
pub fn downloads_dir() -> Option<PathBuf> {
    let known = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok().map(crate::util::take).filter(|p| !p.is_empty()).map(PathBuf::from) };
    known.or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Downloads")))
}

/// Whether `path` has a recognised partial-download extension (`.crdownload`, `.part`, `.tmp`).
pub fn is_partial_download(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|ext| PARTIAL_EXTS.iter().any(|p| ext.eq_ignore_ascii_case(p)))
}

/// Strips the trailing partial-download extension for display in the pill.
pub fn display_name(path: &Path) -> String {
    let raw = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        if !stem.is_empty() && is_partial_download(path) {
            return stem.to_string();
        }
    }
    raw.to_string()
}

/// Previous `(bytes, speed, timestamp)` observations keyed by partial file path.
pub type DownloadSamples = HashMap<PathBuf, (u64, f64, Instant)>;

/// Read-only scan of `dir` for active partial downloads, computing speeds against `prev`.
pub fn scan_downloads(dir: &Path, prev: &DownloadSamples, now: Instant) -> (Vec<Download>, DownloadSamples) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (Vec::new(), HashMap::new());
    };
    let mut list = Vec::new();
    let mut next = HashMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_partial_download(&path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let bytes = meta.len();
        let speed = match prev.get(&path) {
            Some(&(old_bytes, old_speed, old_at)) => {
                let dt = now.duration_since(old_at).as_secs_f64();
                if dt >= 0.05 {
                    let instant = bytes.saturating_sub(old_bytes) as f64 / dt;
                    if bytes > old_bytes {
                        if old_speed > 0.0 {
                            old_speed * 0.4 + instant * 0.6
                        } else {
                            instant
                        }
                    } else if dt < 2.0 {
                        old_speed * 0.5
                    } else {
                        0.0
                    }
                } else {
                    old_speed
                }
            }
            None => 0.0,
        };
        next.insert(path.clone(), (bytes, speed, now));
        list.push(Download { name: display_name(&path), path: path.to_string_lossy().into_owned(), bytes, total: None, speed, progress: None });
    }
    // Most recently active / largest first for stable display.
    list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    (list, next)
}

/// Watches the user's Downloads folder and posts active partial downloads whenever they change.
/// Sleeps indefinitely (`INFINITE`) when no partial download files exist.
pub fn watch(post: Post<Vec<Download>>) {
    crate::util::thread("downloads", move || {
        let Some(dir) = downloads_dir() else { return };
        if !dir.is_dir() {
            return;
        }
        let wide = HSTRING::from(dir.as_os_str());
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let Ok(handle) = (unsafe { FindFirstChangeNotificationW(&wide, false, filter) }) else {
            return;
        };
        if handle.is_invalid() {
            return;
        }
        let mut prev = HashMap::new();
        let (mut last, next) = scan_downloads(&dir, &prev, Instant::now());
        prev = next;
        if !last.is_empty() {
            post(last.clone());
        }
        loop {
            // Zero polling when idle; while partial downloads are active, wake every 500ms to refresh bytes/speed.
            let timeout = if last.is_empty() { INFINITE } else { 500 };
            let wait = unsafe { WaitForSingleObject(handle, timeout) };
            if wait == WAIT_OBJECT_0 {
                if unsafe { FindNextChangeNotification(handle) }.is_err() {
                    break;
                }
            } else if wait != WAIT_TIMEOUT {
                break;
            }
            let (cur, next) = scan_downloads(&dir, &prev, Instant::now());
            prev = next;
            if cur != last {
                last = cur.clone();
                post(cur);
            }
        }
        unsafe {
            let _ = FindCloseChangeNotification(handle);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn recognizes_partial_download_extensions_and_strips_suffix() {
        assert!(is_partial_download(Path::new("ubuntu-24.04.iso.crdownload")));
        assert!(is_partial_download(Path::new("archive.zip.PART")));
        assert!(is_partial_download(Path::new("installer.exe.tmp")));
        assert!(!is_partial_download(Path::new("archive.zip")));
        assert!(!is_partial_download(Path::new("notes.txt")));
        assert_eq!(display_name(Path::new("ubuntu-24.04.iso.crdownload")), "ubuntu-24.04.iso");
        assert_eq!(display_name(Path::new("archive.zip.part")), "archive.zip");
        assert_eq!(display_name(Path::new("setup.exe.tmp")), "setup.exe");
    }

    #[test]
    fn scans_partial_files_and_computes_speed() {
        let dir = std::env::temp_dir().join(format!("soul-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("release.zip.crdownload");
        std::fs::write(&p, vec![0u8; 1024]).unwrap();
        std::fs::write(dir.join("done.zip"), vec![0u8; 2048]).unwrap();

        let t0 = Instant::now();
        let (list0, prev0) = scan_downloads(&dir, &HashMap::new(), t0);
        assert_eq!(list0.len(), 1);
        assert_eq!(list0[0].name, "release.zip");
        assert_eq!(list0[0].bytes, 1024);

        std::fs::write(&p, vec![0u8; 3072]).unwrap();
        let t1 = t0 + Duration::from_secs(1);
        let (list1, _) = scan_downloads(&dir, &prev0, t1);
        assert_eq!(list1.len(), 1);
        assert_eq!(list1[0].bytes, 3072);
        assert!(list1[0].speed > 1500.0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
