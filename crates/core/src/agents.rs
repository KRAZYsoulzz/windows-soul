//! What local AI coding agents are doing, normalized through a pluggable provider trait.
use crate::config::Agents;
use serde_json::Value;

/// One thread the way T3 Code keeps it. What does not apply is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub project: String,
    /// The thread that started this one to do a part of its work.
    pub parent: String,
    /// The last run that has begun, and how it is going.
    pub run: String,
    pub status: String,
    /// Another message is waiting for its turn.
    pub queued: bool,
    /// What kind of answer it asks for.
    pub request: String,
    /// Work that goes on after the run, as JSON.
    pub background: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Stopped by the user, or never started.
    #[default]
    Idle,
    Working,
    /// It has asked something.
    Question,
    /// It wants to do something it may not do by itself.
    Approval,
    Done,
    Failed,
}
impl Phase {
    /// Nothing happens until the user does something.
    pub fn waits(self) -> bool {
        matches!(self, Phase::Question | Phase::Approval)
    }
    pub fn wanted(self, by: Agents) -> bool {
        match by {
            Agents::Off => false,
            Agents::Needed => self.waits() || self == Phase::Failed,
            Agents::All => self.waits() || matches!(self, Phase::Failed | Phase::Done),
        }
    }
}

/// Deterministic navigation target for jumping to an agent session without synthetic keystrokes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NavTarget {
    /// Native URI deep link (e.g. `t3code://...`, `cursor://file/...`, `vscode://file/...`, `windsurf://file/...`).
    Uri { uri: String, fallback_exe: String, fallback_title: String, workspace_path: String },
    /// Exact window match by executable and title/workspace, optionally selecting a tab/item via UI Automation.
    Window { exe_hint: String, title_hint: String, workspace_path: String, uia_query: Option<String> },
    /// Safe fallback to focus any open window of the application or launch it.
    App { exe_hint: String, workspace_path: String },
    #[default]
    None,
}

/// Health state reported by a provider poll.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProviderHealth {
    /// Installed and reported `n` active/recent items.
    Active(usize),
    /// Installed/reachable with no active items right now.
    #[default]
    Idle,
    /// Tool or local state directory was not found on this machine.
    NotInstalled,
    /// Disabled by user in settings.
    Disabled,
    /// Non-fatal error while polling; isolated from other providers.
    Error(String),
}

/// Summary of one registered provider for settings and diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub health: ProviderHealth,
}

/// Result of one isolated provider poll.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderPoll<T> {
    pub data: T,
    pub health: ProviderHealth,
}

/// Pluggable read-only local agent provider.
pub trait AgentProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn poll(&self) -> ProviderPoll<Vec<Agent>>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agent {
    pub id: String,
    pub title: String,
    pub project: String,
    pub run: String,
    pub phase: Phase,
    /// Registered provider identifier (`"t3"`, `"antigravity"`, `"claude-code"`, `"codex"`, `"cursor"`, `"copilot"`, `"windsurf"`).
    pub provider_id: String,
    /// Local filesystem workspace directory, when known.
    pub workspace_path: String,
    /// Deterministic navigation target for clicking this agent.
    pub nav: NavTarget,
}

/// Human-friendly badge name for a provider identifier.
pub fn provider_display_name(provider_id: &str) -> &'static str {
    match provider_id {
        "t3" => "T3 Code",
        "antigravity" => "Antigravity",
        "claude-code" | "claude" => "Claude Code",
        "codex" => "Codex",
        "cursor" => "Cursor",
        "copilot" => "GitHub Copilot",
        "windsurf" => "Windsurf",
        "gemini" => "Gemini CLI",
        "ollama" => "Ollama",
        _ => "Agent",
    }
}

/// Extract the final folder name from a Windows or POSIX path.
pub fn path_project_name(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or("").to_string()
}

/// Build a file URI deep link for VS Code-family IDEs (`cursor://file/...`, `vscode://file/...`, `windsurf://file/...`).
pub fn ide_file_uri(scheme: &str, workspace_path: &str) -> Option<String> {
    let clean = workspace_path.trim();
    if scheme.is_empty() || clean.is_empty() {
        return None;
    }
    let normalized = clean.replace('\\', "/");
    let stripped = normalized.trim_start_matches('/');
    let encoded: String = stripped
        .bytes()
        .map(|b| match b {
            b' ' => "%20".to_string(),
            b'#' => "%23".to_string(),
            b'?' => "%3F".to_string(),
            _ => (b as char).to_string(),
        })
        .collect();
    Some(format!("{scheme}://file/{encoded}"))
}

/// The same rules T3 Code itself goes by.
fn phase(r: &Row) -> Phase {
    match r.request.as_str() {
        "user_input" => return Phase::Question,
        "" | "auth_refresh" => {}
        _ => return Phase::Approval,
    }
    let tasks = serde_json::from_str::<Value>(&r.background).ok();
    let tasks = tasks.as_ref().and_then(Value::as_array).map_or(&[][..], |a| a);
    let is = |t: &Value, k: &str| t[k].as_bool() == Some(true);
    if tasks.iter().any(|t| is(t, "needsUserAction")) {
        return Phase::Question;
    }
    // A command left running does not keep a thread from being done, a helper does.
    let more = r.queued || tasks.iter().any(|t| is(t, "awaited") || matches!(t["kind"].as_str(), Some("subagent" | "background_task")));
    match r.status.as_str() {
        "preparing" | "starting" | "running" | "waiting" => Phase::Working,
        "completed" if more => Phase::Working,
        "completed" => Phase::Done,
        "failed" => Phase::Failed,
        _ => Phase::Idle,
    }
}

/// The threads the user has started. When a helper of one of them waits, the thread does.
pub fn agents(rows: &[Row]) -> Vec<Agent> {
    let mut out: Vec<Agent> = rows
        .iter()
        .filter(|r| r.parent.is_empty())
        .map(|r| Agent {
            id: r.id.clone(),
            title: r.title.trim().into(),
            project: r.project.clone(),
            run: r.run.clone(),
            phase: phase(r),
            provider_id: "t3".into(),
            workspace_path: String::new(),
            nav: NavTarget::App { exe_hint: "T3 Code".into(), workspace_path: String::new() },
        })
        .collect();
    for r in rows.iter().filter(|r| !r.parent.is_empty()) {
        let asks = phase(r);
        if !asks.waits() {
            continue;
        }
        let mut top = r;
        // Helpers can have helpers. Not more often than there are rows, whatever is written there.
        for _ in 0..rows.len() {
            match rows.iter().find(|p| p.id == top.parent) {
                Some(p) => top = p,
                None => break,
            }
        }
        if let Some(a) = out.iter_mut().find(|a| a.id == top.id && a.phase == Phase::Working) {
            a.phase = asks;
        }
    }
    out
}

/// Build a normalized Antigravity `Agent` with deterministic window/UI Automation navigation.
pub fn antigravity_agent(id: &str, title: &str, workspace_name: &str, workspace_path: &str, step_count: &str, running: bool, waiting: bool) -> Agent {
    let phase = if waiting {
        Phase::Question
    } else if running {
        Phase::Working
    } else {
        Phase::Done
    };
    let clean_title = if title.trim().is_empty() { "Antigravity".to_string() } else { title.trim().to_string() };
    let project = if workspace_name.trim().is_empty() { "Antigravity".to_string() } else { workspace_name.trim().to_string() };
    let uia_query = (!clean_title.eq_ignore_ascii_case("Antigravity")).then(|| clean_title.clone());
    Agent {
        id: format!("agy:{id}"),
        title: clean_title.clone(),
        project,
        run: step_count.to_string(),
        phase,
        provider_id: "antigravity".into(),
        workspace_path: workspace_path.to_string(),
        nav: NavTarget::Window { exe_hint: "antigravity".into(), title_hint: clean_title, workspace_path: workspace_path.to_string(), uia_query },
    }
}

/// Whether the tail of an Antigravity `transcript.jsonl` indicates the agent is waiting for user feedback.
pub fn antigravity_transcript_waiting(tail: &str) -> bool {
    let last_line = tail.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    last_line.contains("ask_question") || last_line.contains("\"RequestFeedback\":true")
}

/// Extract a short title from the opening lines of an Antigravity `transcript.jsonl`.
pub fn antigravity_transcript_title(head: &str) -> Option<String> {
    for line in head.lines().take(6) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let text = v.get("text").or_else(|| v.get("content")).or_else(|| v.pointer("/message/content")).and_then(Value::as_str);
        if let Some(t) = text {
            let clean = t.trim().trim_start_matches("<USER_REQUEST>").trim();
            let first = clean.lines().find(|l| !l.trim().is_empty())?.trim();
            if first.len() >= 3 {
                return Some(first.chars().take(46).collect());
            }
        }
    }
    None
}

fn first_text_from_content(content: &Value) -> Option<String> {
    if let Some(s) = content.as_str() {
        let line = s.lines().find(|l| !l.trim().is_empty())?.trim();
        return (!line.is_empty()).then(|| line.chars().take(60).collect());
    }
    if let Some(arr) = content.as_array() {
        for item in arr {
            if item.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(t) = item.get("text").and_then(Value::as_str) {
                    let line = t.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
                    if !line.is_empty() {
                        return Some(line.chars().take(60).collect());
                    }
                }
            }
        }
    }
    None
}

/// Parse a Claude Code JSONL transcript (`~/.claude/projects/<project>/<session>.jsonl`) from its head and tail slices.
pub fn parse_claude_jsonl(session_id: &str, head: &str, tail: &str, age_secs: u64) -> Option<Agent> {
    if session_id.trim().is_empty() {
        return None;
    }
    let mut cwd = String::new();
    let mut title = String::new();
    let mut parsed_any = false;
    for line in head.lines().take(24) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        parsed_any = true;
        if cwd.is_empty() {
            if let Some(c) = v.get("cwd").and_then(Value::as_str) {
                cwd = c.to_string();
            }
        }
        if v.get("type").and_then(Value::as_str) == Some("summary") {
            if let Some(s) = v.get("summary").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                title = s.trim().chars().take(60).collect();
            }
        }
        if title.is_empty() && v.get("type").and_then(Value::as_str) == Some("user") {
            if let Some(msg) = v.get("message").and_then(|m| m.get("content")).and_then(first_text_from_content) {
                title = msg;
            }
        }
    }
    let mut last_phase = None;
    let mut run_key = String::new();
    for line in tail.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        parsed_any = true;
        if cwd.is_empty() {
            if let Some(c) = v.get("cwd").and_then(Value::as_str) {
                cwd = c.to_string();
            }
        }
        if run_key.is_empty() {
            if let Some(u) = v.get("uuid").or_else(|| v.get("timestamp")).and_then(Value::as_str) {
                run_key = u.to_string();
            }
        }
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        let subtype = v.get("subtype").and_then(Value::as_str).unwrap_or("");
        if kind == "summary" {
            if let Some(s) = v.get("summary").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                title = s.trim().chars().take(60).collect();
            }
            continue;
        }
        if last_phase.is_some() {
            continue;
        }
        if kind == "permission_request" || subtype == "permission_prompt" || v.get("requires_approval").and_then(Value::as_bool) == Some(true) {
            last_phase = Some(if age_secs <= 1800 { Phase::Approval } else { Phase::Idle });
        } else if kind == "error" || subtype == "error" || v.get("is_error").and_then(Value::as_bool) == Some(true) {
            last_phase = Some(Phase::Failed);
        } else if kind == "result" {
            last_phase = Some(if subtype == "error" || v.get("is_error").and_then(Value::as_bool) == Some(true) { Phase::Failed } else { Phase::Done });
        } else if kind == "assistant" {
            let stop = v.pointer("/message/stop_reason").and_then(Value::as_str).unwrap_or("");
            let asks_question = v.pointer("/message/content").and_then(Value::as_array).is_some_and(|arr| {
                arr.iter().any(|b| b.get("type").and_then(Value::as_str) == Some("tool_use") && matches!(b.get("name").and_then(Value::as_str), Some("AskUserQuestion" | "ask_user")))
            });
            last_phase = Some(if asks_question && age_secs <= 1800 {
                Phase::Question
            } else if stop == "end_turn" {
                Phase::Done
            } else if stop == "tool_use" || age_secs <= 30 {
                Phase::Working
            } else {
                Phase::Done
            });
        } else if kind == "progress" || kind == "user" {
            last_phase = Some(if age_secs <= 30 { Phase::Working } else { Phase::Done });
        }
    }
    if !parsed_any {
        return None;
    }
    let project = path_project_name(&cwd);
    let final_title = if title.is_empty() {
        if project.is_empty() {
            "Claude Code".to_string()
        } else {
            project.clone()
        }
    } else {
        title
    };
    let title_hint = if project.is_empty() { final_title.clone() } else { project.clone() };
    Some(Agent {
        id: format!("claude:{session_id}"),
        title: final_title,
        project: if project.is_empty() { "Claude Code".into() } else { project },
        run: run_key,
        phase: last_phase.unwrap_or(if age_secs <= 30 { Phase::Working } else { Phase::Idle }),
        provider_id: "claude-code".into(),
        workspace_path: cwd.clone(),
        nav: NavTarget::Window { exe_hint: "WindowsTerminal".into(), title_hint, workspace_path: cwd, uia_query: Some("Claude".into()) },
    })
}

/// Parse a Codex CLI session JSONL (`~/.codex/sessions/YYYY/MM/DD/*.jsonl`) from its head and tail slices.
pub fn parse_codex_jsonl(session_id: &str, head: &str, tail: &str, age_secs: u64) -> Option<Agent> {
    if session_id.trim().is_empty() {
        return None;
    }
    let mut cwd = String::new();
    let mut title = String::new();
    let mut parsed_any = false;
    for line in head.lines().take(24) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        parsed_any = true;
        if cwd.is_empty() {
            if let Some(c) = v.pointer("/payload/cwd").or_else(|| v.get("cwd")).and_then(Value::as_str) {
                cwd = c.to_string();
            }
        }
        if title.is_empty() {
            let ptype = v.pointer("/payload/type").and_then(Value::as_str).unwrap_or("");
            if ptype == "user_message" {
                if let Some(m) = v.pointer("/payload/message").and_then(Value::as_str) {
                    let first = m.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
                    if !first.is_empty() {
                        title = first.chars().take(60).collect();
                    }
                }
            } else if v.get("type").and_then(Value::as_str) == Some("response_item") && v.pointer("/payload/role").and_then(Value::as_str) == Some("user") {
                if let Some(m) = v.pointer("/payload/content").and_then(first_text_from_content) {
                    title = m;
                }
            }
        }
    }
    let mut last_phase = None;
    let mut run_key = String::new();
    for line in tail.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        parsed_any = true;
        if run_key.is_empty() {
            if let Some(ts) = v.get("timestamp").and_then(Value::as_str) {
                run_key = ts.to_string();
            }
        }
        if last_phase.is_some() {
            continue;
        }
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        let ptype = v.pointer("/payload/type").and_then(Value::as_str).unwrap_or("");
        match ptype {
            "exec_approval_request" | "apply_patch_approval_request" | "approval_required" => {
                last_phase = Some(if age_secs <= 1800 { Phase::Approval } else { Phase::Idle });
            }
            "request_user_input" | "ask_user" => {
                last_phase = Some(if age_secs <= 1800 { Phase::Question } else { Phase::Idle });
            }
            "turn_aborted" | "task_failed" | "error" => {
                last_phase = Some(Phase::Failed);
            }
            "task_complete" => {
                last_phase = Some(Phase::Done);
            }
            "task_started" | "agent_reasoning" | "function_call" => {
                last_phase = Some(if age_secs <= 45 { Phase::Working } else { Phase::Done });
            }
            "agent_message" => {
                last_phase = Some(if age_secs <= 15 { Phase::Working } else { Phase::Done });
            }
            _ if kind == "error" => {
                last_phase = Some(Phase::Failed);
            }
            _ => {}
        }
    }
    if !parsed_any {
        return None;
    }
    let project = path_project_name(&cwd);
    let final_title = if title.is_empty() {
        if project.is_empty() {
            "Codex".to_string()
        } else {
            project.clone()
        }
    } else {
        title
    };
    let title_hint = if project.is_empty() { final_title.clone() } else { project.clone() };
    Some(Agent {
        id: format!("codex:{session_id}"),
        title: final_title,
        project: if project.is_empty() { "Codex".into() } else { project },
        run: run_key,
        phase: last_phase.unwrap_or(if age_secs <= 30 { Phase::Working } else { Phase::Idle }),
        provider_id: "codex".into(),
        workspace_path: cwd.clone(),
        nav: NavTarget::Window { exe_hint: "WindowsTerminal".into(), title_hint, workspace_path: cwd, uia_query: Some("Codex".into()) },
    })
}

fn map_ide_status(status: &str, age_secs: u64) -> Phase {
    match status.to_ascii_lowercase().as_str() {
        "running" | "in_progress" | "streaming" | "generating" | "working" | "active" => {
            if age_secs <= 120 {
                Phase::Working
            } else {
                Phase::Done
            }
        }
        "waiting_for_approval" | "approval" | "needs_approval" | "pending_approval" => {
            if age_secs <= 1800 {
                Phase::Approval
            } else {
                Phase::Idle
            }
        }
        "waiting_for_input" | "question" | "needs_input" | "paused" => {
            if age_secs <= 1800 {
                Phase::Question
            } else {
                Phase::Idle
            }
        }
        "completed" | "done" | "finished" | "success" => Phase::Done,
        "failed" | "error" | "errored" => Phase::Failed,
        "aborted" | "cancelled" | "canceled" | "idle" | "" => Phase::Idle,
        _ => Phase::Idle,
    }
}

/// Parse IDE agent session JSON from Cursor (`composer.composerData` / `aichat.chatdata`),
/// VS Code Copilot (`chatSessions/*.json` / `interactive.sessions`), or Windsurf (`cascades` / `sessions`).
pub fn parse_ide_sessions(provider_id: &str, exe_hint: &str, uri_scheme: &str, workspace_path: &str, raw_json: &str, age_secs: u64) -> Vec<Agent> {
    let Ok(v) = serde_json::from_str::<Value>(raw_json) else { return vec![] };
    let project = {
        let p = path_project_name(workspace_path);
        if p.is_empty() {
            provider_display_name(provider_id).to_string()
        } else {
            p
        }
    };
    let make_nav = |title: &str| -> NavTarget {
        if let Some(uri) = ide_file_uri(uri_scheme, workspace_path) {
            NavTarget::Uri { uri, fallback_exe: exe_hint.to_string(), fallback_title: project.clone(), workspace_path: workspace_path.to_string() }
        } else {
            NavTarget::Window { exe_hint: exe_hint.to_string(), title_hint: project.clone(), workspace_path: workspace_path.to_string(), uia_query: Some(title.to_string()) }
        }
    };

    let mut out = vec![];
    // 1. Cursor composerData: {"allComposers": [{"composerId", "name", "status", "isArchived", "lastUpdatedAt"}]}
    if let Some(composers) = v.get("allComposers").and_then(Value::as_array) {
        for c in composers.iter().take(12) {
            if c.get("isArchived").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(cid) = c.get("composerId").or_else(|| c.get("id")).and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
            let title = c.get("name").or_else(|| c.get("title")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Cursor Composer");
            let status = c.get("status").and_then(Value::as_str).unwrap_or("");
            let phase = map_ide_status(status, age_secs);
            let run = c.get("lastUpdatedAt").map(|x| x.to_string()).unwrap_or_default();
            out.push(Agent {
                id: format!("{provider_id}:{cid}"),
                title: title.chars().take(60).collect(),
                project: project.clone(),
                run,
                phase,
                provider_id: provider_id.into(),
                workspace_path: workspace_path.into(),
                nav: make_nav(title),
            });
        }
        return out;
    }

    // 2. Windsurf / generic list under `cascades`, `conversations`, or `sessions`
    for key in ["cascades", "conversations", "sessions"] {
        if let Some(arr) = v.get(key).and_then(Value::as_array) {
            for item in arr.iter().take(12) {
                let Some(cid) = item.get("id").or_else(|| item.get("cascadeId")).or_else(|| item.get("sessionId")).and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let title = item.get("title").or_else(|| item.get("name")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(provider_display_name(provider_id));
                let status = item.get("status").or_else(|| item.get("state")).and_then(Value::as_str).unwrap_or("");
                let phase = map_ide_status(status, age_secs);
                let run = item.get("updatedAt").or_else(|| item.get("stepCount")).map(|x| x.to_string()).unwrap_or_default();
                out.push(Agent {
                    id: format!("{provider_id}:{cid}"),
                    title: title.chars().take(60).collect(),
                    project: project.clone(),
                    run,
                    phase,
                    provider_id: provider_id.into(),
                    workspace_path: workspace_path.into(),
                    nav: make_nav(title),
                });
            }
            if !out.is_empty() {
                return out;
            }
        }
    }

    // 3. VS Code Copilot single chat session file (`chatSessions/*.json`): {"sessionId", "customTitle", "requests": [...]}
    if let Some(sid) = v.get("sessionId").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        let requests = v.get("requests").and_then(Value::as_array);
        let first_prompt =
            requests.and_then(|r| r.first()).and_then(|req| req.pointer("/message/text").or_else(|| req.get("message")).and_then(Value::as_str)).map(str::trim).filter(|s| !s.is_empty());
        let title = v.get("customTitle").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).or(first_prompt).unwrap_or("Copilot Chat");
        let last_req = requests.and_then(|r| r.last());
        let phase = if let Some(req) = last_req {
            let has_error = req.pointer("/result/errorDetails").is_some_and(|e| !e.is_null());
            let has_confirm = req
                .get("response")
                .and_then(Value::as_array)
                .is_some_and(|resp| resp.iter().any(|r| r.get("kind").and_then(Value::as_str) == Some("toolInvocationSerialized") && r.get("isConfirmed").and_then(Value::as_bool) == Some(false)));
            let is_complete = req.get("result").is_some_and(|r| !r.is_null()) || req.get("isComplete").and_then(Value::as_bool) == Some(true);
            if has_error {
                Phase::Failed
            } else if has_confirm && age_secs <= 1800 {
                Phase::Approval
            } else if is_complete {
                Phase::Done
            } else if age_secs <= 60 {
                Phase::Working
            } else {
                Phase::Idle
            }
        } else {
            Phase::Idle
        };
        let run = requests.map(|r| r.len().to_string()).unwrap_or_default();
        out.push(Agent {
            id: format!("{provider_id}:{sid}"),
            title: title.chars().take(60).collect(),
            project: project.clone(),
            run,
            phase,
            provider_id: provider_id.into(),
            workspace_path: workspace_path.into(),
            nav: make_nav(title),
        });
    }

    out
}

/// What the user may want to hear about since the last look. A thread seen for the first time is no news:
/// it has only been renamed or opened again.
pub fn news<'a>(was: &[Agent], now: &'a [Agent]) -> Vec<&'a Agent> {
    now.iter()
        .filter(|a| {
            let before = was.iter().find(|b| b.id == a.id);
            match a.phase {
                Phase::Idle | Phase::Working => false,
                Phase::Question | Phase::Approval => before.is_none_or(|b| b.phase != a.phase),
                Phase::Done | Phase::Failed => before.is_some_and(|b| b.run != a.run || b.phase == Phase::Working || b.phase.waits()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, status: &str) -> Row {
        Row { id: id.into(), title: format!("{id} "), run: "1".into(), status: status.into(), ..Default::default() }
    }
    fn one(r: Row) -> Phase {
        agents(&[r])[0].phase
    }
    #[test]
    fn each_state_has_its_meaning() {
        for (s, p) in [("running", Phase::Working), ("waiting", Phase::Working), ("completed", Phase::Done), ("failed", Phase::Failed), ("interrupted", Phase::Idle), ("", Phase::Idle)] {
            assert_eq!(one(row("a", s)), p, "{s}");
        }
        assert_eq!(one(Row { request: "user_input".into(), ..row("a", "running") }), Phase::Question);
        assert_eq!(one(Row { request: "command".into(), ..row("a", "running") }), Phase::Approval);
        assert_eq!(one(Row { request: "auth_refresh".into(), ..row("a", "running") }), Phase::Working);
    }
    #[test]
    fn it_is_not_done_while_something_goes_on() {
        let with = |b: &str| one(Row { background: b.into(), ..row("a", "completed") });
        assert_eq!(one(Row { queued: true, ..row("a", "completed") }), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"subagent"}]"#), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"command","awaited":true}]"#), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"command","needsUserAction":true}]"#), Phase::Question);
        for quiet in [r#"[{"taskId":"x","kind":"command"}]"#, "[]", "null", "", "{", r#"{"kind":"subagent"}"#] {
            assert_eq!(with(quiet), Phase::Done, "{quiet}");
        }
    }
    #[test]
    fn a_helper_speaks_through_its_thread() {
        let asks = Row { parent: "b".into(), request: "command".into(), ..row("c", "running") };
        let v = agents(&[row("a", "running"), Row { parent: "a".into(), ..row("b", "running") }, asks.clone()]);
        assert_eq!((v.len(), v[0].phase, v[0].title.as_str(), v[0].provider_id.as_str()), (1, Phase::Approval, "a", "t3"));
        // One that goes in circles.
        assert!(agents(&[Row { parent: "c".into(), ..row("b", "running") }, asks]).is_empty());
    }
    #[test]
    fn only_changes_are_news() {
        let v = |s: &str, run: &str| agents(&[Row { run: run.into(), ..row("a", s) }]);
        let phases = |was: &[Agent], now: &[Agent]| news(was, now).iter().map(|a| a.phase).collect::<Vec<_>>();
        assert_eq!(phases(&v("running", "1"), &v("completed", "1")), [Phase::Done]);
        assert_eq!(phases(&v("completed", "1"), &v("completed", "2")), [Phase::Done], "it was over before the next look");
        assert_eq!(phases(&v("completed", "1"), &v("completed", "1")), []);
        assert_eq!(phases(&[], &v("completed", "1")), []);
        assert_eq!(phases(&v("running", "1"), &v("interrupted", "1")), []);
        let asks = agents(&[Row { request: "user_input".into(), ..row("a", "running") }]);
        assert_eq!(phases(&v("running", "1"), &asks), [Phase::Question]);
        assert_eq!(phases(&asks, &asks), []);
        assert!(!Phase::Done.wanted(Agents::Needed) && Phase::Done.wanted(Agents::All) && !Phase::Question.wanted(Agents::Off));
    }
    #[test]
    fn parses_claude_code_jsonl_phases_and_resilience() {
        let head = r#"{"type":"user","cwd":"C:\\dev\\windows-soul","message":{"content":"Fix the navigation bug"}}"#;
        let working = parse_claude_jsonl("s1", head, r#"{"type":"assistant","uuid":"u1","message":{"stop_reason":"tool_use","content":[{"type":"tool_use","name":"Bash"}]}}"#, 5).unwrap();
        assert_eq!((working.provider_id.as_str(), working.project.as_str(), working.title.as_str(), working.phase), ("claude-code", "windows-soul", "Fix the navigation bug", Phase::Working));
        let question = parse_claude_jsonl("s1", head, r#"{"type":"assistant","uuid":"u2","message":{"stop_reason":"tool_use","content":[{"type":"tool_use","name":"AskUserQuestion"}]}}"#, 10).unwrap();
        assert_eq!(question.phase, Phase::Question);
        let approval = parse_claude_jsonl("s1", head, r#"{"type":"permission_request","uuid":"u3"}"#, 10).unwrap();
        assert_eq!(approval.phase, Phase::Approval);
        let done = parse_claude_jsonl("s1", head, r#"{"type":"assistant","uuid":"u4","message":{"stop_reason":"end_turn","content":[{"type":"text","text":"All set"}]}}"#, 120).unwrap();
        assert_eq!(done.phase, Phase::Done);
        let failed = parse_claude_jsonl("s1", head, r#"{"type":"result","subtype":"error","is_error":true}"#, 10).unwrap();
        assert_eq!(failed.phase, Phase::Failed);
        assert!(parse_claude_jsonl("s1", "not json", "also { broken", 10).is_none());
        assert!(parse_claude_jsonl("", head, head, 10).is_none());
    }
    #[test]
    fn parses_codex_jsonl_phases_and_resilience() {
        let head = "{\"type\":\"session_meta\",\"payload\":{\"cwd\":\"C:/repos/hearth\"}}\n{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"Add provider registry\"}}";
        let working = parse_codex_jsonl("c1", head, r#"{"timestamp":"2026-12-27T01:00:00Z","type":"event_msg","payload":{"type":"task_started"}}"#, 5).unwrap();
        assert_eq!((working.provider_id.as_str(), working.project.as_str(), working.title.as_str(), working.phase), ("codex", "hearth", "Add provider registry", Phase::Working));
        let approval = parse_codex_jsonl("c1", head, r#"{"type":"event_msg","payload":{"type":"exec_approval_request"}}"#, 10).unwrap();
        assert_eq!(approval.phase, Phase::Approval);
        let question = parse_codex_jsonl("c1", head, r#"{"type":"event_msg","payload":{"type":"request_user_input"}}"#, 10).unwrap();
        assert_eq!(question.phase, Phase::Question);
        let done = parse_codex_jsonl("c1", head, r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#, 60).unwrap();
        assert_eq!(done.phase, Phase::Done);
        let failed = parse_codex_jsonl("c1", head, r#"{"type":"event_msg","payload":{"type":"turn_aborted"}}"#, 60).unwrap();
        assert_eq!(failed.phase, Phase::Failed);
        assert!(parse_codex_jsonl("c1", "{bad", "{bad", 5).is_none());
    }
    #[test]
    fn parses_cursor_copilot_windsurf_ide_sessions_and_deep_links() {
        let cursor_json =
            r#"{"allComposers":[{"composerId":"abc","name":"Refactor shell","status":"running","lastUpdatedAt":42},{"composerId":"old","name":"Old","status":"completed","isArchived":true}]}"#;
        let cursor = parse_ide_sessions("cursor", "Cursor", "cursor", r"C:\dev\my app", cursor_json, 5);
        assert_eq!(cursor.len(), 1);
        assert_eq!((cursor[0].id.as_str(), cursor[0].project.as_str(), cursor[0].phase), ("cursor:abc", "my app", Phase::Working));
        assert_eq!(
            cursor[0].nav,
            NavTarget::Uri { uri: "cursor://file/C:/dev/my%20app".into(), fallback_exe: "Cursor".into(), fallback_title: "my app".into(), workspace_path: r"C:\dev\my app".into() }
        );

        let copilot_json = r#"{"sessionId":"cp-1","requests":[{"message":{"text":"Explain borrow checker"},"response":[{"kind":"toolInvocationSerialized","isConfirmed":false}]}]}"#;
        let copilot = parse_ide_sessions("copilot", "Code", "vscode", r"C:\dev\soul", copilot_json, 10);
        assert_eq!(copilot.len(), 1);
        assert_eq!((copilot[0].id.as_str(), copilot[0].title.as_str(), copilot[0].phase), ("copilot:cp-1", "Explain borrow checker", Phase::Approval));

        let windsurf_json = r#"{"cascades":[{"cascadeId":"ws-1","title":"Fix build","status":"waiting_for_input","stepCount":7}]}"#;
        let windsurf = parse_ide_sessions("windsurf", "Windsurf", "windsurf", r"C:\dev\ws", windsurf_json, 15);
        assert_eq!(windsurf.len(), 1);
        assert_eq!((windsurf[0].id.as_str(), windsurf[0].phase), ("windsurf:ws-1", Phase::Question));

        for bad in ["", "{", "[]", "{}", r#"{"allComposers":[123]}"#] {
            assert!(parse_ide_sessions("cursor", "Cursor", "cursor", "", bad, 5).is_empty(), "{bad}");
        }
    }
    #[test]
    fn antigravity_agent_uses_deterministic_window_navigation() {
        let a = antigravity_agent("123", "Refactor Registry", "windows-soul", r"C:\dev\windows-soul", "9", true, false);
        assert_eq!((a.id.as_str(), a.provider_id.as_str(), a.phase), ("agy:123", "antigravity", Phase::Working));
        assert_eq!(
            a.nav,
            NavTarget::Window { exe_hint: "antigravity".into(), title_hint: "Refactor Registry".into(), workspace_path: r"C:\dev\windows-soul".into(), uia_query: Some("Refactor Registry".into()) }
        );
        assert!(antigravity_transcript_waiting("{\"event\":\"ask_question\"}\n"));
        assert!(!antigravity_transcript_waiting("{\"event\":\"done\"}\n"));
        assert_eq!(antigravity_transcript_title(r#"{"text":"<USER_REQUEST>Build provider registry"}"#).as_deref(), Some("Build provider registry"));
    }
}
