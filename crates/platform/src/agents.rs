//! Pluggable read-only local agent providers (T3 Code, Antigravity, Claude Code, Codex, Cursor, Copilot, Windsurf).
use crate::sqlite::Db;
pub use soul_core::agents::{Agent, AgentProvider, NavTarget, Phase, ProviderHealth, ProviderPoll, ProviderStatus, Row};
use std::ffi::CStr;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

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

/// Cheap modification stamp for any SQLite database (checks `-wal` first).
fn sqlite_stamp(db: &Path) -> Option<(u64, SystemTime)> {
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    let m = File::open(&wal).or_else(|_| File::open(db)).ok()?.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

fn mtime_secs(path: &Path) -> Option<i64> {
    Some(path.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

fn age_secs(path: &Path) -> Option<u64> {
    let m = path.metadata().ok()?.modified().ok()?;
    Some(SystemTime::now().duration_since(m).unwrap_or_default().as_secs())
}

/// Read up to `head_bytes` from the start and `tail_bytes` from the end of a file in read-only mode.
fn read_head_tail(path: &Path, head_bytes: usize, tail_bytes: usize) -> Option<(String, String)> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len() as usize;
    let mut head_buf = vec![0u8; len.min(head_bytes)];
    let n = f.read(&mut head_buf).ok()?;
    let head = String::from_utf8_lossy(&head_buf[..n]).into_owned();
    if len <= tail_bytes && len <= head_bytes {
        return Some((head.clone(), head));
    }
    let start = (len as u64).saturating_sub(tail_bytes as u64);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut tail_buf = Vec::new();
    f.read_to_end(&mut tail_buf).ok()?;
    let tail = String::from_utf8_lossy(&tail_buf).into_owned();
    Some((head, tail))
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
    pub workspace_path: String,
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

/// Convert a `file:///c%3A/...` URI to a local filesystem path string.
pub fn uri_to_local_path(uri: &str) -> String {
    let stripped = uri.trim().strip_prefix("file:///").or_else(|| uri.trim().strip_prefix("file://")).unwrap_or(uri.trim());
    decode_uri_segment(stripped).replace('/', "\\")
}

/// Extract the first local workspace path from Antigravity's `workspace_uris` JSON array.
pub fn workspace_path(uris_json: &str) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(uris_json) else { return String::new() };
    let Some(first) = v.as_array().and_then(|a| a.first()).and_then(|x| x.as_str()) else { return String::new() };
    uri_to_local_path(first)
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
        out.push(AntigravityRow { id, title, workspace, workspace_path: workspace_path(&uris), step_count, running: running == "1" });
    }
    Some(out)
}

/// Check if an existing window title already matches `conv_title` (accounts for `"..."` truncation).
pub fn window_matches_conversation(win_title: &str, conv_title: &str) -> bool {
    let wt = win_title.trim().trim_end_matches('…').trim_end_matches("...").trim();
    let ct = conv_title.trim();
    if wt.len() < 4 || ct.is_empty() {
        return false;
    }
    let wl = wt.to_ascii_lowercase();
    let cl = ct.to_ascii_lowercase();
    cl == wl || cl.starts_with(&wl) || wl.starts_with(&cl) || wl.contains(&cl)
}

/// Read-only helper for VS Code-family `state.vscdb` agent session keys.
const VSCDB_AGENT_SQL: &CStr = c"
SELECT key, value FROM ItemTable
WHERE key IN (
  'composer.composerData',
  'workbench.panel.aichat.view.aichat.chatdata',
  'interactive.sessions',
  'chat.ChatSessionStore.index',
  'windsurf.cascade.state',
  'codeium.cascade.sessions'
)";

/// Read-only helper for VS Code-family `state.vscdb` usage/quota telemetry keys.
const VSCDB_USAGE_SQL: &CStr = c"
SELECT key, value FROM ItemTable
WHERE key LIKE '%usage%' OR key LIKE '%quota%' OR key LIKE '%copilot%' OR key LIKE '%credit%'
LIMIT 32";

/// Read candidate usage JSON payloads from an IDE's `globalStorage/state.vscdb` in read-only mode.
pub fn read_vscdb_usage_entries(app_dir: &str) -> Option<(Vec<String>, i64)> {
    let appdata = std::env::var_os("APPDATA")?;
    let db_path = PathBuf::from(appdata).join(app_dir).join(r"User\globalStorage\state.vscdb");
    if !db_path.is_file() {
        return None;
    }
    let seen = mtime_secs(&db_path).unwrap_or(0);
    let rows = Db::open(&db_path)?.rows(VSCDB_USAGE_SQL, 0)?;
    let values = rows.into_iter().filter_map(|mut r| (r.len() >= 2).then(|| r.remove(1))).filter(|v| v.starts_with('{')).collect();
    Some((values, seen))
}

fn poll_health(items: &[Agent]) -> ProviderHealth {
    if items.is_empty() {
        ProviderHealth::Idle
    } else {
        ProviderHealth::Active(items.len())
    }
}

type StampCache = Mutex<Option<((u64, SystemTime), Vec<Agent>)>>;

/// T3 Code native read-only provider.
pub struct T3CodeProvider {
    cache: StampCache,
}
impl T3CodeProvider {
    pub fn new() -> Self {
        Self { cache: Mutex::new(None) }
    }
}
impl Default for T3CodeProvider {
    fn default() -> Self {
        Self::new()
    }
}
impl AgentProvider for T3CodeProvider {
    fn id(&self) -> &'static str {
        "t3"
    }
    fn name(&self) -> &'static str {
        "T3 Code"
    }
    fn description(&self) -> &'static str {
        "Reads local T3 Code threads from statev2.sqlite (read-only)"
    }
    fn poll(&self) -> ProviderPoll<Vec<Agent>> {
        let Some(r) = root() else {
            return ProviderPoll { data: vec![], health: ProviderHealth::NotInstalled };
        };
        let Some(cur_stamp) = stamp(&r) else {
            return ProviderPoll { data: vec![], health: ProviderHealth::NotInstalled };
        };
        if let Ok(guard) = self.cache.lock() {
            if let Some((prev, cached)) = guard.as_ref() {
                if *prev == cur_stamp {
                    return ProviderPoll { data: cached.clone(), health: poll_health(cached) };
                }
            }
        }
        let Some(rows) = read(&r) else {
            return ProviderPoll { data: vec![], health: ProviderHealth::Error("Could not read statev2.sqlite".into()) };
        };
        let mut list = soul_core::agents::agents(&rows);
        for a in &mut list {
            if let Some(uri) = link(&r, &a.id) {
                a.nav = NavTarget::Uri { uri, fallback_exe: "T3 Code".into(), fallback_title: a.title.clone(), workspace_path: a.workspace_path.clone() };
            }
        }
        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some((cur_stamp, list.clone()));
        }
        let health = poll_health(&list);
        ProviderPoll { data: list, health }
    }
}

/// Antigravity native read-only provider (`conversation_summaries.db` + `brain/` transcript fallback).
pub struct AntigravityProvider {
    cache: StampCache,
}
impl AntigravityProvider {
    pub fn new() -> Self {
        Self { cache: Mutex::new(None) }
    }
    fn waiting(log: &Path) -> bool {
        let Some(age) = age_secs(log) else { return false };
        if age > 600 {
            return false;
        }
        let Some((_, tail)) = read_head_tail(log, 0, 8 * 1024) else { return false };
        soul_core::agents::antigravity_transcript_waiting(&tail)
    }
    fn title(dir: &Path, log: &Path) -> Option<String> {
        for name in ["plan.md", "task.md", "implementation_plan.md"] {
            if let Ok(s) = std::fs::read_to_string(dir.join(name)) {
                if let Some(h) = s.lines().find_map(|l| l.trim().strip_prefix("# ").map(str::trim)).filter(|h| !h.is_empty()) {
                    return Some(h.chars().take(48).collect());
                }
            }
        }
        let (head, _) = read_head_tail(log, 4096, 0)?;
        soul_core::agents::antigravity_transcript_title(&head)
    }
    fn poll_brain_fallback(brain: &Path) -> Vec<Agent> {
        let Ok(entries) = std::fs::read_dir(brain) else { return vec![] };
        let now = SystemTime::now();
        let mut out = vec![];
        for e in entries.flatten() {
            let path = e.path();
            if !path.is_dir() {
                continue;
            }
            let log = path.join(r".system_generated\logs\transcript.jsonl");
            let Ok(meta) = std::fs::metadata(&log) else { continue };
            let Ok(mut mod_time) = meta.modified() else { continue };
            if let Ok(tasks) = std::fs::read_dir(path.join(r".system_generated\tasks")) {
                for t in tasks.flatten() {
                    if let Ok(tm) = t.metadata().and_then(|m| m.modified()) {
                        if tm > mod_time {
                            mod_time = tm;
                        }
                    }
                }
            }
            let secs = now.duration_since(mod_time).unwrap_or_default().as_secs();
            if secs > 900 {
                continue;
            }
            let conv = e.file_name().to_string_lossy().into_owned();
            let title = Self::title(&path, &log).unwrap_or_else(|| "Antigravity".into());
            let waiting = Self::waiting(&log);
            let run = format!("{}", meta.len() / 256);
            out.push(soul_core::agents::antigravity_agent(&conv, &title, "Antigravity", "", &run, secs <= 35, waiting));
        }
        out.sort_by_key(|a| (!a.phase.waits(), a.phase != Phase::Working));
        out
    }
}
impl Default for AntigravityProvider {
    fn default() -> Self {
        Self::new()
    }
}
impl AgentProvider for AntigravityProvider {
    fn id(&self) -> &'static str {
        "antigravity"
    }
    fn name(&self) -> &'static str {
        "Antigravity"
    }
    fn description(&self) -> &'static str {
        "Reads local Antigravity conversations and brain transcripts (read-only)"
    }
    fn poll(&self) -> ProviderPoll<Vec<Agent>> {
        let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
            return ProviderPoll { data: vec![], health: ProviderHealth::NotInstalled };
        };
        let base = home.join(r".gemini\antigravity");
        if !base.is_dir() {
            return ProviderPoll { data: vec![], health: ProviderHealth::NotInstalled };
        }
        let db_path = base.join("conversation_summaries.db");
        let brain = base.join("brain");
        if let Some(cur_stamp) = sqlite_stamp(&db_path) {
            if let Ok(guard) = self.cache.lock() {
                if let Some((prev, cached)) = guard.as_ref() {
                    if *prev == cur_stamp {
                        return ProviderPoll { data: cached.clone(), health: poll_health(cached) };
                    }
                }
            }
            if let Some(rows) = read_antigravity(2) {
                let mut out = Vec::with_capacity(rows.len());
                for row in rows {
                    let waiting = Self::waiting(&brain.join(&row.id).join(r".system_generated\logs\transcript.jsonl"));
                    out.push(soul_core::agents::antigravity_agent(&row.id, &row.title, &row.workspace, &row.workspace_path, &row.step_count, row.running, waiting));
                }
                out.sort_by_key(|a| (!a.phase.waits(), a.phase != Phase::Working));
                if let Ok(mut guard) = self.cache.lock() {
                    *guard = Some((cur_stamp, out.clone()));
                }
                let health = poll_health(&out);
                return ProviderPoll { data: out, health };
            }
        }
        let out = Self::poll_brain_fallback(&brain);
        let health = poll_health(&out);
        ProviderPoll { data: out, health }
    }
}

/// Claude Code native read-only provider (`~/.claude/projects/*/*.jsonl`).
pub struct ClaudeCodeProvider;
impl AgentProvider for ClaudeCodeProvider {
    fn id(&self) -> &'static str {
        "claude-code"
    }
    fn name(&self) -> &'static str {
        "Claude Code"
    }
    fn description(&self) -> &'static str {
        "Reads local ~/.claude/projects JSONL transcripts (read-only)"
    }
    fn poll(&self) -> ProviderPoll<Vec<Agent>> {
        let base = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".claude")));
        let Some(projects_dir) = base.map(|b| b.join("projects")).filter(|d| d.is_dir()) else {
            return ProviderPoll { data: vec![], health: ProviderHealth::NotInstalled };
        };
        let mut files: Vec<(u64, PathBuf)> = vec![];
        if let Ok(dirs) = std::fs::read_dir(&projects_dir) {
            for d in dirs.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
                if let Ok(entries) = std::fs::read_dir(d) {
                    for f in entries.flatten().map(|e| e.path()) {
                        if f.extension().is_some_and(|e| e == "jsonl") {
                            if let Some(age) = age_secs(&f) {
                                if age <= 86_400 {
                                    files.push((age, f));
                                }
                            }
                        }
                    }
                }
            }
        }
        files.sort_by_key(|(age, _)| *age);
        let mut out = vec![];
        for (age, path) in files.into_iter().take(8) {
            let sid = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if let Some((head, tail)) = read_head_tail(&path, 8 * 1024, 16 * 1024) {
                if let Some(agent) = soul_core::agents::parse_claude_jsonl(sid, &head, &tail, age) {
                    out.push(agent);
                }
            }
        }
        let health = poll_health(&out);
        ProviderPoll { data: out, health }
    }
}

/// Codex CLI native read-only provider (`~/.codex/sessions/YYYY/MM/DD/*.jsonl`).
pub struct CodexProvider;
impl AgentProvider for CodexProvider {
    fn id(&self) -> &'static str {
        "codex"
    }
    fn name(&self) -> &'static str {
        "Codex"
    }
    fn description(&self) -> &'static str {
        "Reads local ~/.codex/sessions JSONL transcripts (read-only)"
    }
    fn poll(&self) -> ProviderPoll<Vec<Agent>> {
        let Some(root) = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(r".codex\sessions")).filter(|d| d.is_dir()) else {
            return ProviderPoll { data: vec![], health: ProviderHealth::NotInstalled };
        };
        let newest = |p: &Path| {
            let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
            v.sort();
            v.reverse();
            v
        };
        let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(3));
        let mut files: Vec<(u64, PathBuf)> =
            days.take(4).flat_map(|d| newest(&d)).filter(|f| f.extension().is_some_and(|e| e == "jsonl")).filter_map(|f| age_secs(&f).filter(|a| *a <= 86_400).map(|a| (a, f))).collect();
        files.sort_by_key(|(age, _)| *age);
        let mut out = vec![];
        for (age, path) in files.into_iter().take(8) {
            let sid = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if let Some((head, tail)) = read_head_tail(&path, 8 * 1024, 16 * 1024) {
                if let Some(agent) = soul_core::agents::parse_codex_jsonl(sid, &head, &tail, age) {
                    out.push(agent);
                }
            }
        }
        let health = poll_health(&out);
        ProviderPoll { data: out, health }
    }
}

/// Read-only IDE workspace agent provider for Cursor, VS Code Copilot, and Windsurf (`state.vscdb` + `chatSessions/`).
pub struct IdeWorkspaceProvider {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    app_dir: &'static str,
    exe_hint: &'static str,
    uri_scheme: &'static str,
}

impl IdeWorkspaceProvider {
    pub const fn new(id: &'static str, name: &'static str, description: &'static str, app_dir: &'static str, exe_hint: &'static str, uri_scheme: &'static str) -> Self {
        Self { id, name, description, app_dir, exe_hint, uri_scheme }
    }
    fn workspace_folder(ws_dir: &Path) -> String {
        let Ok(raw) = std::fs::read_to_string(ws_dir.join("workspace.json")) else { return String::new() };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return String::new() };
        v.get("folder").or_else(|| v.get("workspace")).and_then(|x| x.as_str()).map(uri_to_local_path).unwrap_or_default()
    }
}

impl AgentProvider for IdeWorkspaceProvider {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &'static str {
        self.name
    }
    fn description(&self) -> &'static str {
        self.description
    }
    fn poll(&self) -> ProviderPoll<Vec<Agent>> {
        let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) else {
            return ProviderPoll { data: vec![], health: ProviderHealth::NotInstalled };
        };
        let user_dir = appdata.join(self.app_dir).join("User");
        if !user_dir.is_dir() {
            return ProviderPoll { data: vec![], health: ProviderHealth::NotInstalled };
        }
        let ws_root = user_dir.join("workspaceStorage");
        let mut ws_dirs: Vec<(u64, PathBuf)> = std::fs::read_dir(&ws_root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .filter_map(|p| {
                let db = p.join("state.vscdb");
                let age = age_secs(&db).or_else(|| age_secs(&p))?;
                (age <= 86_400).then_some((age, p))
            })
            .collect();
        ws_dirs.sort_by_key(|(age, _)| *age);

        let mut out = vec![];
        for (age, ws_dir) in ws_dirs.into_iter().take(6) {
            let folder = Self::workspace_folder(&ws_dir);
            let db = ws_dir.join("state.vscdb");
            if let Some(rows) = Db::open(&db).and_then(|d| d.rows(VSCDB_AGENT_SQL, 0)) {
                for r in rows {
                    if let Some(val) = r.get(1) {
                        out.extend(soul_core::agents::parse_ide_sessions(self.id, self.exe_hint, self.uri_scheme, &folder, val, age));
                    }
                }
            }
            // VS Code Copilot chatSessions/*.json
            let chat_dir = ws_dir.join("chatSessions");
            if chat_dir.is_dir() {
                let mut chats: Vec<(u64, PathBuf)> = std::fs::read_dir(&chat_dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "json"))
                    .filter_map(|p| age_secs(&p).filter(|a| *a <= 86_400).map(|a| (a, p)))
                    .collect();
                chats.sort_by_key(|(a, _)| *a);
                for (c_age, cf) in chats.into_iter().take(4) {
                    if let Ok(raw) = std::fs::read_to_string(&cf) {
                        out.extend(soul_core::agents::parse_ide_sessions(self.id, self.exe_hint, self.uri_scheme, &folder, &raw, c_age));
                    }
                }
            }
        }
        // Also check globalStorage/state.vscdb if no workspace-scoped sessions were found.
        if out.is_empty() {
            let gdb = user_dir.join(r"globalStorage\state.vscdb");
            if let Some(age) = age_secs(&gdb).filter(|a| *a <= 86_400) {
                if let Some(rows) = Db::open(&gdb).and_then(|d| d.rows(VSCDB_AGENT_SQL, 0)) {
                    for r in rows {
                        if let Some(val) = r.get(1) {
                            out.extend(soul_core::agents::parse_ide_sessions(self.id, self.exe_hint, self.uri_scheme, "", val, age));
                        }
                    }
                }
            }
        }
        out.sort_by_key(|a| (!a.phase.waits(), a.phase != Phase::Working));
        out.truncate(12);
        let health = poll_health(&out);
        ProviderPoll { data: out, health }
    }
}

/// Shared registry of all built-in local agent providers (preserving per-provider mtime caches across polls).
pub fn default_providers() -> &'static [Box<dyn AgentProvider>] {
    static REGISTRY: OnceLock<Vec<Box<dyn AgentProvider>>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        vec![
            Box::new(T3CodeProvider::new()),
            Box::new(AntigravityProvider::new()),
            Box::new(ClaudeCodeProvider),
            Box::new(CodexProvider),
            Box::new(IdeWorkspaceProvider::new("cursor", "Cursor", "Reads Cursor composer sessions from local state.vscdb (read-only)", "Cursor", "Cursor", "cursor")),
            Box::new(IdeWorkspaceProvider::new("copilot", "GitHub Copilot", "Reads VS Code Copilot chat sessions from local workspaceStorage (read-only)", "Code", "Code", "vscode")),
            Box::new(IdeWorkspaceProvider::new("windsurf", "Windsurf", "Reads Windsurf Cascade sessions from local state.vscdb (read-only)", "Windsurf", "Windsurf", "windsurf")),
        ]
    })
}

/// Static catalog of registered agent providers (used before the first poll finishes).
pub fn provider_catalog() -> Vec<ProviderStatus> {
    default_providers().iter().map(|p| ProviderStatus { id: p.id(), name: p.name(), description: p.description(), health: ProviderHealth::Idle }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_workspace_uris_and_matches_truncated_window_titles() {
        assert_eq!(workspace_name(r#"["file:///c%3A/Users/gagee/.gemini/antigravity/scratch/smooth"]"#), "smooth");
        assert_eq!(workspace_name(r#"["file:///c%3A/Users/gagee/Downloads/Me%20Again%20Clone"]"#), "Me Again Clone");
        assert_eq!(workspace_name(""), "");
        assert_eq!(workspace_path(r#"["file:///c%3A/Users/gagee/Downloads/Me%20Again%20Clone"]"#), r"c:\Users\gagee\Downloads\Me Again Clone");
        assert!(window_matches_conversation("Project Refinement And Fe...", "Project Refinement And Feature Expansion"));
        assert!(window_matches_conversation("Droid Tycoon HUD Screensh...", "Droid Tycoon HUD Screenshots"));
        assert!(!window_matches_conversation("Droid Tycoon HUD Screensh...", "Project Refinement And Feature Expansion"));
    }
}
