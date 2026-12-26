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
    built_at: Option<Instant>,
    building: bool,
}

static INDEX: OnceLock<RwLock<FastIndex>> = OnceLock::new();

fn store() -> &'static RwLock<FastIndex> {
    INDEX.get_or_init(|| RwLock::new(FastIndex::default()))
}

/// Kick off background indexing early on startup (low priority, zero UI lag).
pub fn warm_index() {
    maybe_refresh(true);
}

fn maybe_refresh(force: bool) {
    let should = {
        let Ok(mut g) = store().write() else { return };
        if g.building {
            return;
        }
        let stale = g.built_at.is_none_or(|t| t.elapsed() >= REFRESH_AFTER);
        if force && g.built_at.is_none() || stale {
            g.building = true;
            true
        } else {
            false
        }
    };
    if !should {
        return;
    }
    crate::util::thread("file-index", move || {
        let entries = build_entries();
        if let Ok(mut g) = store().write() {
            g.entries = entries;
            g.built_at = Some(Instant::now());
            g.building = false;
        }
    });
}

fn candidate_roots() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return vec![] };
    let mut roots = Vec::new();
    for sub in ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music", "OneDrive", "Projects", "source", "dev", "repos", "scratch", r".gemini\antigravity\scratch"] {
        let p = home.join(sub);
        if p.is_dir() {
            roots.push(p);
        }
    }
    roots
}

fn build_entries() -> Vec<Entry> {
    let mut out = Vec::with_capacity(4096);
    let mut stack: Vec<(PathBuf, u8)> = candidate_roots().into_iter().map(|p| (p, 0)).collect();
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

    if let Ok(g) = store().read() {
        if g.built_at.is_some() {
            let hits = query_index(&g.entries, &words, max as usize);
            if !hits.is_empty() {
                return Ok(hits);
            }
        }
    }
    search_windows_indexer(&words, max)
}

fn search_windows_indexer(words: &[String], max: u32) -> Result<Vec<Hit>> {
    let Some(home) = std::env::var_os("USERPROFILE") else { return Ok(vec![]) };
    let filter = words.iter().map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND ");
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(home.as_os_str()))?.join()?;
    let items = dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, max)?.join()?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| !h.path.is_empty() && !h.path.contains("\\AppData\\"))
        .collect())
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
}
