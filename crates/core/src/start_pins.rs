//! Start menu pinned tiles and named folders.
use crate::config::StartFolder;
use std::collections::HashSet;

pub const FOLDER_PREFIX: &str = "folder:";

/// Extracts the folder id from a `start_pins` entry if it refers to a folder.
pub fn folder_id(entry: &str) -> Option<&str> {
    entry.strip_prefix(FOLDER_PREFIX)
}

/// Formats a folder id as a `start_pins` entry.
pub fn folder_entry(id: &str) -> String {
    format!("{FOLDER_PREFIX}{id}")
}

/// Returns whether `app_id` is pinned in Start, either directly or inside a folder.
pub fn contains_app(pins: &[String], folders: &[StartFolder], app_id: &str) -> bool {
    pins.iter().any(|p| p == app_id) || folders.iter().any(|f| f.apps.iter().any(|a| a == app_id))
}

/// Pins `app_id` to Start if not already present (flat or inside a folder).
pub fn pin_app(pins: &mut Vec<String>, folders: &[StartFolder], app_id: String) {
    if !contains_app(pins, folders, &app_id) {
        pins.push(app_id);
    }
}

/// Unpins `app_id` from Start (both flat pins and any folder), collapsing folders that become empty.
pub fn unpin_app(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, app_id: &str) {
    pins.retain(|p| p != app_id);
    for f in folders.iter_mut() {
        f.apps.retain(|a| a != app_id);
    }
    cleanup_folders(pins, folders);
}

/// Reorders a top-level entry (`app_id` or `folder:<id>`) inside `pins` to `to_index`.
pub fn reorder(pins: &mut Vec<String>, entry: &str, to_index: usize) -> bool {
    let Some(from) = pins.iter().position(|p| p == entry) else { return false };
    let to = to_index.min(pins.len().saturating_sub(1));
    if from == to {
        return false;
    }
    let item = pins.remove(from);
    pins.insert(to, item);
    true
}

/// Groups `dragged_app` onto `target_entry`:
/// - If `target_entry` is an existing folder, adds `dragged_app` to that folder.
/// - If `target_entry` is another app, creates a new folder containing `[target_entry, dragged_app]` at the target's slot.
///
/// Returns the target/created folder id if grouping succeeded.
pub fn group_into_folder(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, dragged_app: &str, target_entry: &str, default_name: &str) -> Option<String> {
    // Cannot nest a folder inside another folder, or drop an item onto itself.
    if folder_id(dragged_app).is_some() || dragged_app == target_entry {
        return None;
    }
    if let Some(fid) = folder_id(target_entry) {
        if !folders.iter().any(|f| f.id == fid) {
            return None;
        }
        pins.retain(|p| p != dragged_app);
        for other in folders.iter_mut() {
            if other.id != fid {
                other.apps.retain(|a| a != dragged_app);
            }
        }
        let folder = folders.iter_mut().find(|f| f.id == fid)?;
        if !folder.apps.iter().any(|a| a == dragged_app) {
            folder.apps.push(dragged_app.to_string());
        }
        let id = folder.id.clone();
        cleanup_folders(pins, folders);
        return Some(id);
    }
    // Target is a plain app pin: create a new folder in its place.
    if !pins.iter().any(|p| p == target_entry) {
        return None;
    }
    pins.retain(|p| p != dragged_app);
    for f in folders.iter_mut() {
        f.apps.retain(|a| a != dragged_app);
    }
    let pos = pins.iter().position(|p| p == target_entry)?;
    let id = next_folder_id(folders);
    let name = if default_name.trim().is_empty() { "Folder".to_string() } else { default_name.trim().to_string() };
    folders.push(StartFolder { id: id.clone(), name, apps: vec![target_entry.to_string(), dragged_app.to_string()] });
    pins[pos] = folder_entry(&id);
    cleanup_folders(pins, folders);
    Some(id)
}

/// Removes `app_id` from `folder_id` and places it back into top-level `pins` (at `insert_at`, or right after the folder).
/// Collapses the folder cleanly if it becomes empty.
pub fn extract_from_folder(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, fid: &str, app_id: &str, insert_at: Option<usize>) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == fid) else { return false };
    let before = f.apps.len();
    f.apps.retain(|a| a != app_id);
    if f.apps.len() == before {
        return false;
    }
    let f_entry = folder_entry(fid);
    let default_pos = pins.iter().position(|p| *p == f_entry).map_or(pins.len(), |i| i + 1);
    let at = insert_at.unwrap_or(default_pos).min(pins.len());
    if !pins.iter().any(|p| p == app_id) {
        pins.insert(at, app_id.to_string());
    }
    cleanup_folders(pins, folders);
    true
}

/// Reorders an app inside a folder.
pub fn reorder_in_folder(folders: &mut [StartFolder], fid: &str, app_id: &str, to_index: usize) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == fid) else { return false };
    reorder(&mut f.apps, app_id, to_index)
}

/// Renames an existing folder. Empty names fall back to `"Folder"`.
pub fn rename_folder(folders: &mut [StartFolder], fid: &str, name: &str) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == fid) else { return false };
    let trimmed = name.trim();
    let next = if trimmed.is_empty() { "Folder".to_string() } else { trimmed.to_string() };
    if f.name == next {
        return false;
    }
    f.name = next;
    true
}

/// Dissolves a folder, placing all of its apps inline at the folder's position in `pins`.
pub fn ungroup_folder(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, fid: &str) -> bool {
    let Some(idx) = folders.iter().position(|f| f.id == fid) else { return false };
    let folder = folders.remove(idx);
    let entry = folder_entry(fid);
    let pos = pins.iter().position(|p| *p == entry).unwrap_or(pins.len());
    pins.retain(|p| *p != entry);
    let mut at = pos.min(pins.len());
    for app in folder.apps {
        if !pins.contains(&app) {
            pins.insert(at, app);
            at += 1;
        }
    }
    true
}

/// Removes empty folders and dangling `"folder:<id>"` entries from `pins`.
pub fn cleanup_folders(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>) {
    folders.retain(|f| !f.id.is_empty() && !f.apps.is_empty());
    let valid: HashSet<&str> = folders.iter().map(|f| f.id.as_str()).collect();
    pins.retain(|p| match folder_id(p) {
        Some(fid) => valid.contains(fid),
        None => true,
    });
}

/// Mends app ids in `pins` and `folders` while preserving `"folder:<id>"` entries.
pub fn mend_start(pins: Option<&[String]>, folders: &[StartFolder], mend: impl Fn(&[String]) -> Vec<String>) -> (Option<Vec<String>>, Vec<StartFolder>) {
    let new_folders: Vec<StartFolder> = folders.iter().map(|f| StartFolder { id: f.id.clone(), name: f.name.clone(), apps: mend(&f.apps) }).filter(|f| !f.apps.is_empty()).collect();
    let new_pins = pins.map(|list| {
        let mut out = Vec::with_capacity(list.len());
        for entry in list {
            if folder_id(entry).is_some() {
                if !out.contains(entry) {
                    out.push(entry.clone());
                }
            } else {
                for mended in mend(std::slice::from_ref(entry)) {
                    if !out.contains(&mended) {
                        out.push(mended);
                    }
                }
            }
        }
        out
    });
    (new_pins, new_folders)
}

fn next_folder_id(folders: &[StartFolder]) -> String {
    let mut n = 1u32;
    while folders.iter().any(|f| f.id == n.to_string()) {
        n += 1;
    }
    n.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn reorder_moves_tiles_and_preserves_rest() {
        let mut pins = s(&["a", "b", "c", "d"]);
        assert!(reorder(&mut pins, "a", 2));
        assert_eq!(pins, s(&["b", "c", "a", "d"]));
        assert!(!reorder(&mut pins, "a", 2));
        assert!(reorder(&mut pins, "d", 0));
        assert_eq!(pins, s(&["d", "b", "c", "a"]));
    }

    #[test]
    fn drop_onto_tile_creates_folder_and_adds_apps() {
        let mut pins = s(&["a", "b", "c", "d"]);
        let mut folders = vec![];
        let fid = group_into_folder(&mut pins, &mut folders, "c", "a", "Work").unwrap();
        assert_eq!(fid, "1");
        assert_eq!(pins, s(&["folder:1", "b", "d"]));
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].name, "Work");
        assert_eq!(folders[0].apps, s(&["a", "c"]));
        assert!(contains_app(&pins, &folders, "c"));

        // Drop another app into the existing folder.
        let fid2 = group_into_folder(&mut pins, &mut folders, "d", "folder:1", "Ignored").unwrap();
        assert_eq!(fid2, "1");
        assert_eq!(pins, s(&["folder:1", "b"]));
        assert_eq!(folders[0].apps, s(&["a", "c", "d"]));

        // Folders cannot be nested into other folders.
        assert_eq!(group_into_folder(&mut pins, &mut folders, "folder:1", "b", "Nested"), None);
    }

    #[test]
    fn rename_extract_and_collapse_when_emptied() {
        let mut pins = s(&["a", "b", "c"]);
        let mut folders = vec![];
        let fid = group_into_folder(&mut pins, &mut folders, "b", "a", "Tools").unwrap();
        assert!(rename_folder(&mut folders, &fid, "Dev Tools"));
        assert_eq!(folders[0].name, "Dev Tools");

        // Drag "b" out to the end.
        assert!(extract_from_folder(&mut pins, &mut folders, &fid, "b", Some(2)));
        assert_eq!(pins, s(&["folder:1", "c", "b"]));
        assert_eq!(folders[0].apps, s(&["a"]));

        // Drag the last app "a" out -> folder collapses cleanly!
        assert!(extract_from_folder(&mut pins, &mut folders, &fid, "a", Some(0)));
        assert!(folders.is_empty());
        assert_eq!(pins, s(&["a", "c", "b"]));
    }

    #[test]
    fn ungroup_and_unpin_collapse_cleanly() {
        let mut pins = s(&["a", "b", "c"]);
        let mut folders = vec![];
        let _fid = group_into_folder(&mut pins, &mut folders, "b", "a", "Media").unwrap();
        unpin_app(&mut pins, &mut folders, "a");
        assert_eq!(folders.len(), 1);
        unpin_app(&mut pins, &mut folders, "b");
        assert!(folders.is_empty());
        assert_eq!(pins, s(&["c"]));

        // Ungroup restores all apps inline.
        let mut pins = s(&["a", "b", "c"]);
        let mut folders = vec![];
        let fid = group_into_folder(&mut pins, &mut folders, "c", "a", "Suite").unwrap();
        assert!(ungroup_folder(&mut pins, &mut folders, &fid));
        assert!(folders.is_empty());
        assert_eq!(pins, s(&["a", "c", "b"]));
    }
}
