//! The threads of T3 Code, from the database it keeps on this computer. Nothing is written there.
use crate::sqlite::Db;
use soul_core::agents::Row;
use std::ffi::CStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The folder of T3 Code.
pub fn root() -> Option<PathBuf> {
    std::env::var_os("T3CODE_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".t3")))
}
fn database(root: &Path) -> PathBuf {
    root.join(r"userdata\statev2.sqlite")
}

/// Changes whenever something was written, and costs next to nothing to ask for. `None` when T3 Code has
/// not been used on this computer.
pub fn stamp(root: &Path) -> Option<(u64, SystemTime)> {
    let db = database(root);
    // New entries go to a second file first, which is not there while the program is closed. The time
    // in the folder lags behind, only an open file tells the real one.
    let m = File::open(db.with_extension("sqlite-wal")).or_else(|_| File::open(&db)).ok()?.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Only what has moved in the last days, and of a conversation nothing but its title.
const THREADS: &CStr = c"
SELECT t.thread_id, t.title,
  (SELECT p.title FROM projection_projects p WHERE p.project_id = t.project_id),
  CASE json_extract(t.payload_json, '$.lineage.relationshipToParent')
    WHEN 'subagent' THEN json_extract(t.payload_json, '$.lineage.parentThreadId') END,
  r.run_id, r.status,
  EXISTS (SELECT 1 FROM orchestration_v2_projection_runs q WHERE q.thread_id = t.thread_id AND q.status = 'queued'),
  (SELECT q.kind FROM orchestration_v2_projection_runtime_requests q
    WHERE q.thread_id = t.thread_id AND q.status = 'pending' ORDER BY q.created_at DESC LIMIT 1),
  (SELECT json_extract(p.payload_json, '$.pendingBackgroundTasks') FROM orchestration_v2_projection_provider_threads p
    WHERE p.provider_thread_id = t.active_provider_thread_id)
FROM orchestration_v2_projection_threads t
LEFT JOIN orchestration_v2_projection_runs r ON r.run_id = (
  SELECT l.run_id FROM orchestration_v2_projection_runs l
  WHERE l.thread_id = t.thread_id AND l.status <> 'queued' ORDER BY l.ordinal DESC LIMIT 1)
WHERE t.updated_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ?1 || ' days')
  AND t.archived_at IS NULL AND t.deleted_at IS NULL";

/// `None` when there is no such database, or one of a version this does not understand.
pub fn read(root: &Path) -> Option<Vec<Row>> {
    let rows = Db::open(&database(root))?.rows(THREADS, 2)?;
    let row = |v: Vec<String>| {
        let [id, title, project, parent, run, status, queued, request, background] = <[String; 9]>::try_from(v).ok()?;
        Some(Row { id, title, project, parent, run, status, queued: queued == "1", request, background })
    };
    rows.into_iter().map(row).collect()
}

/// The address that shows a thread in T3 Code.
pub fn link(root: &Path, thread: &str) -> Option<String> {
    let env = std::fs::read_to_string(root.join(r"userdata\environment-id")).ok()?;
    let e = soul_core::search::encode;
    Some(format!("t3code://threads/{}/{}", e(env.trim()), e(thread)))
}

/// Live top-level Antigravity conversation summary read directly from `conversation_summaries.db`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AntigravityRow {
    pub id: String,
    pub title: String,
    pub workspace: String,
    pub step_count: String,
    pub running: bool,
}

const AGY_SQL: &CStr = c"
SELECT conversation_id, title, workspace_uris, step_count,
  CASE WHEN status = 'CASCADE_RUN_STATUS_RUNNING' OR not_fully_idle = 1 THEN '1' ELSE '0' END
FROM conversation_summaries
WHERE parent_conversation_id = '' AND killed = 0
  AND (
    status = 'CASCADE_RUN_STATUS_RUNNING'
    OR not_fully_idle = 1
    OR last_modified_time > strftime('%Y-%m-%d %H:%M:%S', 'now', '-' || ?1 || ' hours')
  )
ORDER BY (status = 'CASCADE_RUN_STATUS_RUNNING' OR not_fully_idle = 1) DESC, last_modified_time DESC
LIMIT 12";

/// Extract a clean project folder name from Antigravity's `workspace_uris` JSON array.
pub fn workspace_name(uris_json: &str) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(uris_json) else { return String::new() };
    let Some(first) = v.as_array().and_then(|a| a.first()).and_then(|x| x.as_str()) else { return String::new() };
    let trimmed = first.trim_end_matches('/');
    let seg = trimmed.rsplit('/').next().unwrap_or("");
    decode_uri_segment(seg)
}

fn decode_uri_segment(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(hex) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(hex);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Read live and recent top-level Antigravity conversations from `conversation_summaries.db`.
pub fn read_antigravity(hours: i64) -> Option<Vec<AntigravityRow>> {
    let home = std::env::var_os("USERPROFILE")?;
    let db_path = PathBuf::from(home).join(r".gemini\antigravity\conversation_summaries.db");
    let rows = Db::open(&db_path)?.rows(AGY_SQL, hours)?;
    let mut out = Vec::with_capacity(rows.len());
    let mut seen_ids = std::collections::HashSet::new();
    let mut seen_titles = std::collections::HashSet::new();
    for v in rows {
        let Ok([id, title, uris, step_count, running]) = <[String; 5]>::try_from(v) else { continue };
        if id.is_empty() || !seen_ids.insert(id.clone()) {
            continue;
        }
        let workspace = workspace_name(&uris);
        let tkey = (title.trim().to_ascii_lowercase(), workspace.to_ascii_lowercase());
        if !tkey.0.is_empty() && !seen_titles.insert(tkey) {
            continue;
        }
        out.push(AntigravityRow { id, title, workspace, step_count, running: running == "1" });
    }
    Some(out)
}

/// Check if an existing Antigravity window title already matches `conv_title` (accounts for `"..."` truncation).
pub fn window_matches_conversation(win_title: &str, conv_title: &str) -> bool {
    let wt = win_title.trim().trim_end_matches('…').trim_end_matches("...").trim();
    let ct = conv_title.trim();
    if wt.len() < 6 || ct.is_empty() {
        return false;
    }
    let wl = wt.to_ascii_lowercase();
    let cl = ct.to_ascii_lowercase();
    cl == wl || cl.starts_with(&wl) || wl.starts_with(&cl)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_workspace_uris_and_matches_truncated_window_titles() {
        assert_eq!(workspace_name(r#"["file:///c%3A/Users/gagee/.gemini/antigravity/scratch/smooth"]"#), "smooth");
        assert_eq!(workspace_name(r#"["file:///c%3A/Users/gagee/Downloads/Me%20Again%20Clone"]"#), "Me Again Clone");
        assert_eq!(workspace_name(""), "");
        assert!(window_matches_conversation("Project Refinement And Fe...", "Project Refinement And Feature Expansion"));
        assert!(window_matches_conversation("Droid Tycoon HUD Screensh...", "Droid Tycoon HUD Screenshots"));
        assert!(!window_matches_conversation("Droid Tycoon HUD Screensh...", "Project Refinement And Feature Expansion"));
    }
}
