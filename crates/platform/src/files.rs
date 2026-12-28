//! Everything-speed instant local file search: fast in-memory profile & workspace index with automatic
//! background refresh, falling back to Windows Search Indexer while warming up.
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;

const MAX_INDEXED: usize = 60_000;
const REFRESH_AFTER: Duration = Duration::from_secs(180);

const SKIP_DIRS: &[&str] =
    &["appdata", "node_modules", ".git", "target", ".venv", "venv", "__pycache__", "obj", "bin", ".cache", ".cargo", ".rustup", ".npm", ".nuget", "$recycle.bin", "windows", "programdata"];

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

#[derive(Clone)]
struct Entry {
    name: String,
    lower: String,
    path: String,
    folder: bool,
    modified: u64,
}

#[derive(Default)]
struct FastIndex {
    entries: Vec<Entry>,
    roots: Vec<String>,
    built_at: Option<Instant>,
    building: bool,
}

static INDEX: OnceLock<RwLock<FastIndex>> = OnceLock::new();

fn store() -> &'static RwLock<FastIndex> {
    INDEX.get_or_init(|| RwLock::new(FastIndex::default()))
}

/// Kick off background indexing early on startup (low priority, zero UI lag).
pub fn warm_index(roots: Vec<String>) {
    if let Ok(mut g) = store().write() {
        g.roots = roots;
    }
    maybe_refresh(true);
}

/// Update configured search roots and rebuild the background index when they change.
pub fn set_roots(roots: Vec<String>) {
    let changed = {
        let Ok(mut g) = store().write() else { return };
        if g.roots == roots {
            false
        } else {
            g.roots = roots;
            g.built_at = None;
            true
        }
    };
    if changed {
        maybe_refresh(true);
    }
}

fn maybe_refresh(force: bool) {
    let roots = {
        let Ok(mut g) = store().write() else { return };
        if g.building {
            return;
        }
        let stale = g.built_at.is_none_or(|t| t.elapsed() >= REFRESH_AFTER);
        if force && g.built_at.is_none() || stale {
            g.building = true;
            g.roots.clone()
        } else {
            return;
        }
    };
    crate::util::thread("file-index", move || {
        let entries = build_entries(&roots);
        if let Ok(mut g) = store().write() {
            g.entries = entries;
            g.built_at = Some(Instant::now());
            g.building = false;
        }
    });
}

fn push_unique_dir(roots: &mut Vec<PathBuf>, p: PathBuf) {
    if !p.is_dir() {
        return;
    }
    let key = p.to_string_lossy().to_ascii_lowercase();
    if !roots.iter().any(|existing| existing.to_string_lossy().to_ascii_lowercase() == key) {
        roots.push(p);
    }
}

fn candidate_roots_from(home: Option<PathBuf>, extra_roots: &[String]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = home {
        for sub in ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music", "OneDrive", "Projects", "source", "dev", "repos", "scratch", r".gemini\antigravity\scratch"] {
            push_unique_dir(&mut roots, home.join(sub));
        }
    }
    for raw in extra_roots {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            push_unique_dir(&mut roots, PathBuf::from(trimmed));
        }
    }
    roots
}

fn candidate_roots(extra_roots: &[String]) -> Vec<PathBuf> {
    candidate_roots_from(std::env::var_os("USERPROFILE").map(PathBuf::from), extra_roots)
}

fn build_entries(extra_roots: &[String]) -> Vec<Entry> {
    let mut out = Vec::with_capacity(4096);
    let mut stack: Vec<(PathBuf, u8)> = candidate_roots(extra_roots).into_iter().map(|p| (p, 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        if out.len() >= MAX_INDEXED || depth > 7 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for item in rd.flatten() {
            if out.len() >= MAX_INDEXED {
                break;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if name.is_empty() || name.starts_with('~') {
                continue;
            }
            let lower = name.to_ascii_lowercase();
            let Ok(ft) = item.file_type() else { continue };
            let is_dir = ft.is_dir();
            if is_dir && SKIP_DIRS.contains(&lower.as_str()) {
                continue;
            }
            let path = item.path();
            let modified = item.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            out.push(Entry { name, lower, path: path.to_string_lossy().into_owned(), folder: is_dir, modified });
            if is_dir && depth < 7 {
                stack.push((path, depth + 1));
            }
        }
    }
    out
}

fn query_index(entries: &[Entry], words: &[String], max: usize) -> Vec<Hit> {
    let first = &words[0];
    let mut scored: Vec<(u8, std::cmp::Reverse<u64>, &Entry)> = Vec::new();
    for e in entries {
        if !words.iter().all(|w| e.lower.contains(w.as_str())) {
            continue;
        }
        let rank = if e.lower == *first && words.len() == 1 {
            0
        } else if e.lower.starts_with(first.as_str()) {
            1
        } else if e.lower.split([' ', '-', '_', '.']).any(|seg| seg.starts_with(first.as_str())) {
            2
        } else {
            3
        };
        scored.push((rank, std::cmp::Reverse(e.modified), e));
    }
    scored.sort_by_key(|(r, m, _)| (*r, *m));
    scored.into_iter().take(max).map(|(_, _, e)| Hit { name: e.name.clone(), path: e.path.clone(), folder: e.folder }).collect()
}

/// Instant sub-2ms local file search across user profile & workspaces, with Windows Indexer fallback while warming up.
pub fn search(query: &str, max: u32) -> Result<Vec<Hit>> {
    let words: Vec<String> = query.split_whitespace().map(|w| w.replace(['"', '*', '(', ')', ':'], "").to_ascii_lowercase()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Ok(vec![]);
    }
    maybe_refresh(false);

    let extra_roots = if let Ok(g) = store().read() {
        if g.built_at.is_some() {
            let hits = query_index(&g.entries, &words, max as usize);
            if !hits.is_empty() {
                return Ok(hits);
            }
        }
        g.roots.clone()
    } else {
        vec![]
    };
    search_windows_indexer(&words, &extra_roots, max)
}

fn indexer_roots(home: Option<PathBuf>, extra_roots: &[String]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(h) = home {
        push_unique_dir(&mut roots, h);
    }
    for raw in extra_roots {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            push_unique_dir(&mut roots, PathBuf::from(trimmed));
        }
    }
    roots
}

fn search_windows_indexer(words: &[String], extra_roots: &[String], max: u32) -> Result<Vec<Hit>> {
    let roots = indexer_roots(std::env::var_os("USERPROFILE").map(PathBuf::from), extra_roots);
    if roots.is_empty() {
        return Ok(vec![]);
    }
    let filter = words.iter().map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND ");
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;

    let mut hits = Vec::new();
    for root in roots {
        let remaining = (max as usize).saturating_sub(hits.len());
        if remaining == 0 {
            break;
        }
        let Ok(op) = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(root.as_os_str())) else { continue };
        let Ok(dir) = op.join() else { continue };
        let Ok(query) = dir.CreateItemQueryWithOptions(&o) else { continue };
        let Ok(items_op) = query.GetItemsAsync(0, remaining as u32) else { continue };
        let Ok(items) = items_op.join() else { continue };
        for i in items {
            let (Some(name), Some(path)) = (i.Name().ok().map(|s| s.to_string()), i.Path().ok().map(|s| s.to_string())) else { continue };
            if path.is_empty() || path.contains("\\AppData\\") || hits.iter().any(|h: &Hit| h.path.eq_ignore_ascii_case(&path)) {
                continue;
            }
            hits.push(Hit { name, path, folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) });
        }
    }
    Ok(hits)
}

/// Helper for unit testing indexing against a specific root.
#[cfg(test)]
fn index_dir(root: &std::path::Path) -> Vec<Entry> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root) {
        for item in rd.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            let folder = item.file_type().is_ok_and(|t| t.is_dir());
            out.push(Entry { name, lower, path: item.path().to_string_lossy().into_owned(), folder, modified: 100 });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_index_ranks_exact_and_prefix_hits_first() {
        let dir = std::env::temp_dir().join(format!("soul-files-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.md"), "a").unwrap();
        std::fs::write(dir.join("my_notes_backup.txt"), "b").unwrap();
        std::fs::write(dir.join("notes_2026.md"), "c").unwrap();

        let entries = index_dir(&dir);
        let hits = query_index(&entries, &["notes".into()], 10);
        assert_eq!(hits.len(), 3);
        assert!(hits[0].name.starts_with("notes"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn candidate_roots_keeps_default_scratch_and_dedups_valid_custom_roots() {
        let base = std::env::temp_dir().join(format!("soul-roots-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let home = base.join("home");
        let docs = home.join("Documents");
        let scratch = home.join(".gemini").join("antigravity").join("scratch");
        let custom = base.join("drive_d");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::create_dir_all(&custom).unwrap();

        let extra = vec![custom.to_string_lossy().into_owned(), custom.to_string_lossy().into_owned(), base.join("nonexistent-drive").to_string_lossy().into_owned(), "   ".into()];
        let roots = candidate_roots_from(Some(home), &extra);
        assert!(roots.contains(&docs));
        assert!(roots.contains(&scratch));
        assert!(roots.contains(&custom));
        assert_eq!(roots.iter().filter(|p| *p == &custom).count(), 1);

        let _ = std::fs::remove_dir_all(&base);
    }
}
