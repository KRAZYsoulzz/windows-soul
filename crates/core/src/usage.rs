//! How much of an AI plan is used up, read from what the tools leave on this PC.
use crate::agents::ProviderPoll;
use crate::config::{Ai, Number, Seat};
use crate::date::{Date, DAY};
use serde_json::Value;

/// Pluggable read-only local usage/quota provider.
pub trait UsageProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn poll(&self) -> ProviderPoll<Vec<Plan>>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// What is limited, when it is not simply everything: a model, a feature.
    pub label: String,
    /// Per cent.
    pub used: f32,
    /// Unix seconds; 0 when nobody said.
    pub resets_at: i64,
    pub length: i64,
}

/// One account somewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Stays the same from one reading to the next, whoever did the reading.
    pub id: String,
    pub name: String,
    /// Whose service it is; may be the same as the name.
    pub maker: String,
    pub windows: Vec<Window>,
    /// When the numbers were written, Unix seconds.
    pub seen: i64,
    /// How often a limit can still be reset by hand.
    pub spare: u32,
}

/// Something worth telling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    NearlyOut,
    Fresh,
}
const NEARLY: f32 = 90.0;

/// What happened between two readings of the same limit, in per cent.
pub fn turn(was: f32, is: f32) -> Option<Turn> {
    match (was >= NEARLY, is >= NEARLY) {
        (false, true) => Some(Turn::NearlyOut),
        (true, false) if is < was / 2.0 => Some(Turn::Fresh),
        _ => None,
    }
}

impl Window {
    /// The window as of `now`: after its reset nothing is used.
    pub fn current(&self, now: i64) -> Window {
        let over = self.resets_at > 0 && now >= self.resets_at;
        Window { used: if over { 0.0 } else { self.used }, ..self.clone() }
    }
    /// How much of its time has gone by, 0–1.
    pub fn gone(&self, now: i64) -> Option<f32> {
        let left = self.resets_at - now;
        (self.length > 0 && left > 0 && left <= self.length).then_some(1.0 - left as f32 / self.length as f32)
    }
    /// In how many seconds it will be used up, if things go on like this and that is before the reset.
    pub fn runs_out(&self, now: i64) -> Option<i64> {
        let left = self.resets_at - now;
        let gone = self.length - left;
        // The first moments of a window say little about the rest.
        if left <= 0 || gone <= self.length / 20 || self.used <= 1.0 {
            return None;
        }
        let empty = ((100.0 - self.used) * gone as f32 / self.used) as i64;
        (empty < left).then_some(empty.max(0))
    }
}

impl Plan {
    /// The one number that stands for the whole plan.
    pub fn main(&self, which: Number, now: i64) -> Option<Window> {
        // A limit on everything says more than one on a single model.
        let whole: Vec<_> = self.windows.iter().filter(|w| w.label.is_empty()).collect();
        let from = if whole.is_empty() { self.windows.iter().collect() } else { whole };
        let from = from.into_iter().map(|w| w.current(now));
        match which {
            Number::Fullest => from.max_by(|a, b| a.used.total_cmp(&b.used)),
            Number::Session => from.min_by_key(|w| w.length),
            Number::Week => from.min_by_key(|w| (w.length - 7 * DAY).abs()),
        }
    }
}

/// Where each account is shown. Unless told otherwise, the first account of each of the first three
/// services is on the bar.
pub fn seats(cfg: &Ai, plans: &[Plan]) -> Vec<Seat> {
    let mut makers: Vec<&str> = vec![];
    plans
        .iter()
        .map(|p| {
            let first = !makers.contains(&p.maker.as_str());
            if first {
                makers.push(&p.maker);
            }
            cfg.accounts.get(&p.id).copied().unwrap_or(if first && makers.len() <= 3 { Seat::Bar } else { Seat::Panel })
        })
        .collect()
}

/// The same account can be read in more than one way: keep the newest numbers, in the order of first sight.
pub fn merge(all: Vec<Plan>) -> Vec<Plan> {
    let mut out: Vec<Plan> = vec![];
    for p in all {
        match out.iter_mut().find(|o| o.id == p.id) {
            Some(o) if p.seen > o.seen => *o = p,
            Some(_) => {}
            None => out.push(p),
        }
    }
    out
}

fn num(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| v.get(k)).and_then(|x| x.as_f64().or_else(|| x.as_str()?.parse().ok()))
}
/// Whole seconds, within reason: what is read may be anything.
fn secs(n: f64) -> i64 {
    n.clamp(0.0, 1e11) as i64
}
fn length(minutes: Option<f64>) -> i64 {
    secs(minutes.unwrap_or(0.0) * 60.0)
}
/// A moment as Unix seconds, or written out: `2026-12-26T17:50:51.000Z`.
fn moment(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        // Some count in thousandths.
        return Some(secs(if n > 1e11 { n / 1000.0 } else { n }));
    }
    let s = v.as_str()?;
    let day = Date::parse(s.get(..10)?)?;
    let part = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let mut t = day.days() * DAY;
    if s.len() > 10 {
        t += part(11..13)? * 3600 + part(14..16)? * 60 + part(17..19).unwrap_or(0);
    }
    // `+02:00` at the end.
    let zone = s.len().checked_sub(6).and_then(|i| s.get(i..)).filter(|z| s.len() > 19 && z.starts_with(['+', '-']) && z.as_bytes()[3] == b':');
    if let Some(z) = zone {
        let away = z.get(1..3)?.parse::<i64>().ok()? * 3600 + z.get(4..6)?.parse::<i64>().ok()? * 60;
        t -= if z.starts_with('-') { -away } else { away };
    }
    Some(t)
}

/// What Claude Code passes to a status line command on stdin.
pub fn claude(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limits = v.get("rate_limits")?;
    let win = |k: &str, length: i64| {
        let w = limits.get(k)?;
        Some(Window { label: String::new(), used: num(w, &["used_percentage"])? as f32, resets_at: secs(num(w, &["resets_at"])?), length })
    };
    let windows: Vec<_> = [win("five_hour", 5 * 3600), win("seven_day", 7 * DAY)].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, spare: 0 })
}

/// The last limits recorded in a Codex session file (one JSON object per line).
pub fn codex(jsonl: &str, seen: i64) -> Option<Plan> {
    jsonl.lines().rev().filter(|l| l.contains("rate_limits")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let limits = v.pointer("/payload/rate_limits").or_else(|| v.get("rate_limits"))?;
        let mut windows = vec![];
        for k in ["primary", "secondary"] {
            let Some(w) = limits.get(k).filter(|w| w.is_object()) else { continue };
            let long = num(w, &["window_minutes"]).map(|m| length(Some(m))).unwrap_or(if k == "primary" { 5 * 3600 } else { 7 * DAY });
            let resets_at = num(w, &["resets_at", "resetsAt", "reset_at"]).map(secs).or_else(|| num(w, &["resets_in_seconds"]).map(|t| seen + secs(t)))?;
            windows.push(Window { label: String::new(), used: num(w, &["used_percent", "usedPercent"])? as f32, resets_at, length: long });
        }
        (!windows.is_empty()).then(|| Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows, seen, spare: 0 })
    })
}

/// One of the files in which T3 Code keeps what it knows about a provider.
pub fn t3(json: &str) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    if v.get("enabled").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let limits = v.get("usageLimits")?;
    let windows: Vec<_> = limits
        .get("windows")?
        .as_array()?
        .iter()
        .filter_map(|w| {
            let label = w.get("label").and_then(Value::as_str).unwrap_or_default();
            Some(Window {
                label: if ["", "Session", "Weekly", "Monthly", "Overall"].contains(&label) { String::new() } else { label.into() },
                used: num(w, &["usedPercent"])? as f32,
                resets_at: w.get("resetsAt").and_then(moment).unwrap_or(0),
                length: length(num(w, &["windowDurationMins"])),
            })
        })
        .collect();
    let (driver, instance) = (text("driver"), text("instanceId"));
    let maker = match driver {
        "claudeAgent" => "Claude".into(),
        "opencode" => "OpenCode".into(),
        d => crate::i18n::capital(d),
    };
    let id = match instance {
        "claudeAgent" => "claude",
        "" => driver,
        i => i,
    };
    if windows.is_empty() || id.is_empty() {
        return None;
    }
    Some(Plan {
        id: id.into(),
        name: if text("displayName").is_empty() { maker.clone() } else { text("displayName").into() },
        maker,
        windows,
        seen: limits.get("checkedAt").and_then(moment).unwrap_or(0),
        spare: limits.pointer("/resetCredits/availableCount").and_then(Value::as_u64).unwrap_or(0) as u32,
    })
}

/// Numbers somebody writes down for us: one account, a list of them, or `{"accounts": […]}`.
/// `{"name": "…", "windows": [{"label": "…", "used": 42, "of": 100, "resets_at": …, "minutes": 10080}]}`
pub fn own(json: &str, from: &str, seen: i64) -> Vec<Plan> {
    if let Some(p) = t3(json) {
        return vec![p];
    }
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let list = match v.get("accounts").unwrap_or(&v) {
        Value::Array(a) => a.clone(),
        one => vec![one.clone()],
    };
    let plan = |v: &Value| {
        let name = v.get("name")?.as_str()?.to_string();
        let one = |w: &Value| {
            let of = num(w, &["of"]).filter(|o| *o > 0.0).unwrap_or(100.0);
            Some(Window {
                label: w.get("label").and_then(Value::as_str).unwrap_or_default().into(),
                used: (num(w, &["used"])? / of * 100.0).clamp(0.0, 100.0) as f32,
                resets_at: w.get("resets_at").and_then(moment).unwrap_or(0),
                length: length(num(w, &["minutes"])),
            })
        };
        let windows: Vec<_> = v.get("windows")?.as_array()?.iter().filter_map(one).collect();
        let seen = v.get("seen").and_then(moment).unwrap_or(seen);
        (!windows.is_empty()).then(|| Plan { id: format!("{from}#{name}"), maker: name.clone(), name, windows, seen, spare: 0 })
    };
    list.iter().filter_map(plan).collect()
}

/// Fallback parser for Claude Code rate limits embedded inside local `~/.claude/projects/*/*.jsonl` transcripts.
pub fn claude_jsonl(jsonl: &str, seen: i64) -> Option<Plan> {
    jsonl.lines().rev().filter(|l| l.contains("rate_limits")).find_map(|l| {
        if let Some(p) = claude(l, seen) {
            return Some(p);
        }
        let v: Value = serde_json::from_str(l).ok()?;
        let limits = v.pointer("/payload/rate_limits").or_else(|| v.pointer("/message/rate_limits"))?;
        let win = |k: &str, length: i64| {
            let w = limits.get(k)?;
            Some(Window { label: String::new(), used: num(w, &["used_percentage", "used_percent"])? as f32, resets_at: secs(num(w, &["resets_at", "resetsAt"]).unwrap_or(0.0)), length })
        };
        let windows: Vec<_> = [win("five_hour", 5 * 3600), win("seven_day", 7 * DAY)].into_iter().flatten().collect();
        (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, spare: 0 })
    })
}

/// Native Gemini CLI local state parser (telemetry/quota JSON or `gemini-limits.json` schema).
pub fn gemini_cli(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let mut windows = vec![];
    // Format A: {"quota": {"used": 45, "limit": 100, "resets_at": ...}} or {"requests": {...}}
    for key in ["quota", "requests", "daily"] {
        if let Some(q) = v.get(key).filter(|x| x.is_object()) {
            let used = if let Some(pct) = num(q, &["used_percentage", "usedPercent", "used_percent"]) {
                pct.clamp(0.0, 100.0) as f32
            } else if let (Some(u), Some(l)) = (num(q, &["used", "count", "requests"]), num(q, &["limit", "max", "of"]).filter(|x| *x > 0.0)) {
                (u / l * 100.0).clamp(0.0, 100.0) as f32
            } else {
                continue;
            };
            let resets_at = q.get("resets_at").or_else(|| q.get("resetsAt")).and_then(moment).unwrap_or(0);
            let len = length(num(q, &["minutes", "window_minutes"]).or(Some(1440.0)));
            windows.push(Window { label: String::new(), used, resets_at, length: len });
        }
    }
    // Format B: {"models": {"gemini-2.5-pro": {"used": 10, "limit": 100, ...}}}
    if let Some(models) = v.get("models").and_then(Value::as_object) {
        for (model, m) in models {
            let used = if let Some(pct) = num(m, &["used_percentage", "usedPercent"]) {
                pct.clamp(0.0, 100.0) as f32
            } else if let (Some(u), Some(l)) = (num(m, &["used", "requests"]), num(m, &["limit", "max", "quota"]).filter(|x| *x > 0.0)) {
                (u / l * 100.0).clamp(0.0, 100.0) as f32
            } else {
                continue;
            };
            let resets_at = m.get("resets_at").or_else(|| m.get("resetsAt")).and_then(moment).unwrap_or(0);
            windows.push(Window { label: model.clone(), used, resets_at, length: DAY });
        }
    }
    if !windows.is_empty() {
        return Some(Plan { id: "gemini".into(), name: "Gemini".into(), maker: "Gemini".into(), windows, seen, spare: 0 });
    }
    // Format C: fallback to `own()` / `t3()` schema (such as `gemini-limits.json`).
    own(json, "gemini", seen).into_iter().next().map(|mut p| {
        p.id = "gemini".into();
        p.maker = "Gemini".into();
        if p.name.is_empty() {
            p.name = "Gemini".into();
        }
        p
    })
}

/// Native Cursor local usage parser (reads Cursor usage stats or `state.vscdb` usage JSON).
pub fn cursor_usage(json: &str, seen: i64) -> Option<Plan> {
    if let Some(mut p) = t3(json) {
        p.id = "cursor".into();
        p.maker = "Cursor".into();
        return Some(p);
    }
    let v: Value = serde_json::from_str(json).ok()?;
    let mut windows = vec![];
    let resets_at = v.get("resetsAt").or_else(|| v.get("resets_at")).or_else(|| v.get("endOfMonth")).and_then(moment).unwrap_or(0);
    // Top-level {"numRequests": 120, "maxRequestUsage": 500}
    if let (Some(u), Some(m)) = (num(&v, &["numRequests", "usedRequests", "used"]), num(&v, &["maxRequestUsage", "maxRequests", "limit"]).filter(|x| *x > 0.0)) {
        windows.push(Window { label: String::new(), used: (u / m * 100.0).clamp(0.0, 100.0) as f32, resets_at, length: 30 * DAY });
    }
    // Per-model buckets: {"gpt-4": {"numRequests": 120, "maxRequestUsage": 500}, ...}
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            let Some(m_obj) = val.as_object() else { continue };
            let mv = Value::Object(m_obj.clone());
            let Some(u) = num(&mv, &["numRequests", "numRequestsTotal"]) else { continue };
            let Some(max) = num(&mv, &["maxRequestUsage"]).filter(|x| *x > 0.0) else { continue };
            let label = if k == "gpt-4" || k == "premium" || k == "overall" { String::new() } else { k.clone() };
            windows.push(Window { label, used: (u / max * 100.0).clamp(0.0, 100.0) as f32, resets_at, length: 30 * DAY });
        }
    }
    (!windows.is_empty()).then(|| Plan { id: "cursor".into(), name: "Cursor".into(), maker: "Cursor".into(), windows, seen, spare: 0 })
}

/// Native GitHub Copilot local quota parser (entitlement/quota snapshots from VS Code / Copilot state).
pub fn copilot_usage(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let resets_at = v.get("quota_reset_date").or_else(|| v.get("quota_reset_date_utc")).or_else(|| v.get("resets_at")).and_then(moment).unwrap_or(0);
    let mut windows = vec![];
    if let Some(snaps) = v.get("quota_snapshots").and_then(Value::as_object) {
        for (key, snap) in snaps {
            if snap.get("unlimited").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let used = if let Some(rem) = num(snap, &["percent_remaining"]) {
                (100.0 - rem).clamp(0.0, 100.0) as f32
            } else if let (Some(ent), Some(rem)) = (num(snap, &["entitlement"]).filter(|x| *x > 0.0), num(snap, &["remaining"])) {
                ((ent - rem) / ent * 100.0).clamp(0.0, 100.0) as f32
            } else {
                continue;
            };
            let label = if key == "premium_interactions" { String::new() } else { key.replace('_', " ") };
            windows.push(Window { label, used, resets_at, length: 30 * DAY });
        }
    } else if let Some(pr) = v.get("premium_requests").filter(|x| x.is_object()) {
        if let (Some(u), Some(l)) = (num(pr, &["used"]), num(pr, &["limit", "entitlement"]).filter(|x| *x > 0.0)) {
            let r = pr.get("resets_at").and_then(moment).unwrap_or(resets_at);
            windows.push(Window { label: String::new(), used: (u / l * 100.0).clamp(0.0, 100.0) as f32, resets_at: r, length: 30 * DAY });
        }
    }
    (!windows.is_empty()).then(|| Plan { id: "copilot".into(), name: "Copilot".into(), maker: "Copilot".into(), windows, seen, spare: 0 })
}

/// Native Windsurf / Codeium local credit telemetry parser.
pub fn windsurf_usage(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let resets_at = v.get("planEnd").or_else(|| v.get("resets_at")).or_else(|| v.get("resetsAt")).and_then(moment).unwrap_or(0);
    let mut windows = vec![];
    // Flat format: usedPromptCredits / availablePromptCredits
    if let (Some(u), Some(avail)) = (num(&v, &["usedPromptCredits"]), num(&v, &["availablePromptCredits"]).filter(|x| *x > 0.0)) {
        windows.push(Window { label: String::new(), used: (u / avail * 100.0).clamp(0.0, 100.0) as f32, resets_at, length: 30 * DAY });
    }
    if let (Some(u), Some(avail)) = (num(&v, &["usedFlowActionCredits"]), num(&v, &["availableFlowActionCredits"]).filter(|x| *x > 0.0)) {
        windows.push(Window { label: "Flow Credits".into(), used: (u / avail * 100.0).clamp(0.0, 100.0) as f32, resets_at, length: 30 * DAY });
    }
    // Nested format: {"promptCredits": {"used": 50, "available": 500}, "flowActionCredits": {...}}
    for (k, lbl) in [("promptCredits", ""), ("flowActionCredits", "Flow Credits")] {
        if let Some(obj) = v.get(k).filter(|x| x.is_object()) {
            if let (Some(u), Some(avail)) = (num(obj, &["used"]), num(obj, &["available", "limit", "total"]).filter(|x| *x > 0.0)) {
                windows.push(Window { label: lbl.into(), used: (u / avail * 100.0).clamp(0.0, 100.0) as f32, resets_at, length: 30 * DAY });
            }
        }
    }
    (!windows.is_empty()).then(|| Plan { id: "windsurf".into(), name: "Windsurf".into(), maker: "Windsurf".into(), windows, seen, spare: 0 })
}

/// Native Ollama localhost `/api/ps` parser showing active loaded models and VRAM utilization.
pub fn ollama_ps(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let models = v.get("models")?.as_array()?;
    let mut windows = vec![];
    let mut total_size = 0.0f64;
    let mut total_vram = 0.0f64;
    let mut earliest_expiry = 0i64;
    for m in models {
        let Some(name) = m.get("name").or_else(|| m.get("model")).and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
        let size = num(m, &["size"]).unwrap_or(0.0);
        let vram = num(m, &["size_vram"]).unwrap_or(size);
        let expires = m.get("expires_at").and_then(moment).unwrap_or(0);
        if expires > 0 && (earliest_expiry == 0 || expires < earliest_expiry) {
            earliest_expiry = expires;
        }
        total_size += size;
        total_vram += vram;
        let pct = if size > 0.0 { (vram / size * 100.0).clamp(0.0, 100.0) as f32 } else { 100.0 };
        windows.push(Window { label: name.to_string(), used: pct, resets_at: expires, length: 300 });
    }
    if windows.is_empty() {
        windows.push(Window { label: String::new(), used: 0.0, resets_at: 0, length: 0 });
    } else {
        let overall = if total_size > 0.0 { (total_vram / total_size * 100.0).clamp(0.0, 100.0) as f32 } else { 100.0 };
        windows.insert(0, Window { label: String::new(), used: overall, resets_at: earliest_expiry, length: 300 });
    }
    Some(Plan { id: "ollama".into(), name: "Ollama".into(), maker: "Ollama".into(), windows, seen, spare: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(used: f32, resets_at: i64, length: i64) -> Window {
        Window { label: String::new(), used, resets_at, length }
    }
    #[test]
    fn reads_claude() {
        let p = claude(r#"{"model":{},"rate_limits":{"five_hour":{"used_percentage":34,"resets_at":1000},"seven_day":{"used_percentage":58.5,"resets_at":2000}}}"#, 5).unwrap();
        assert_eq!(p.windows, [win(34.0, 1000, 18000), win(58.5, 2000, 7 * DAY)]);
        assert_eq!(claude(r#"{"rate_limits":{}}"#, 0), None);
        assert_eq!(claude("nope", 0), None);
    }
    #[test]
    fn reads_the_last_codex_line() {
        let f = "{\"payload\":{\"type\":\"token_count\",\"rate_limits\":{\"primary\":{\"used_percent\":10.0,\"window_minutes\":300,\"resets_at\":50}}}}\n{\"x\":1}\n{\"payload\":{\"rate_limits\":{\"primary\":{\"used_percent\":46.0,\"window_minutes\":300,\"resets_at\":99},\"secondary\":{\"used_percent\":61.0,\"window_minutes\":10080,\"resets_in_seconds\":10}}}}\nbroken rate_limits";
        assert_eq!(codex(f, 100).unwrap().windows, [win(46.0, 99, 18000), win(61.0, 110, 7 * DAY)]);
    }
    const T3: &str = r#"{"displayName":"Work","driver":"cursor","instanceId":"cursor_work","enabled":true,"auth":{"x":1},"usageLimits":{"checkedAt":"1970-01-02T00:00:10.500Z","windows":[
        {"id":"a","kind":"monthly","label":"Other Models","usedPercent":100,"resetsAt":"1970-01-03T01:00:00.000Z","windowDurationMins":44640},
        {"id":"t","kind":"monthly","label":"Overall","usedPercent":66.6,"resetsAt":"1970-01-03T01:00:00.000Z","windowDurationMins":44640}],"resetCredits":{"availableCount":2}}}"#;
    #[test]
    fn reads_t3_code() {
        let p = t3(T3).unwrap();
        assert_eq!((p.id.as_str(), p.name.as_str(), p.maker.as_str(), p.seen, p.spare), ("cursor_work", "Work", "Cursor", DAY + 10, 2));
        assert_eq!(p.windows[1], win(66.6, 2 * DAY + 3600, 44640 * 60));
        assert_eq!(p.main(Number::Fullest, 0).unwrap().used, 66.6, "one model being used up is not the whole plan");
        assert_eq!(t3(r#"{"driver":"claudeAgent","instanceId":"claudeAgent","usageLimits":{"windows":[{"label":"Weekly","usedPercent":3}]}}"#).unwrap().id, "claude");
        for bad in ["", "[]", "{}", r#"{"driver":"x","usageLimits":{"windows":[],"unavailable":{}}}"#, &T3.replace("true", "false")] {
            assert_eq!(t3(bad), None, "{bad}");
        }
    }
    #[test]
    fn reads_what_people_write() {
        let p = own(r#"[{"name":"Budget","windows":[{"label":"Tokens","used":5,"of":20,"resets_at":"1970-01-02","minutes":60}]},{"name":"empty","windows":[]},7]"#, "f", 9);
        assert_eq!((p.len(), p[0].id.as_str(), p[0].windows[0].used, p[0].windows[0].resets_at, p[0].seen), (1, "f#Budget", 25.0, DAY, 9));
        assert_eq!(own(r#"{"accounts":[{"name":"A","windows":[{"used":300}]}]}"#, "f", 0)[0].windows[0].used, 100.0);
        assert_eq!(own(T3, "f", 0)[0].id, "cursor_work");
        assert!(own("{", "f", 0).is_empty() && own("{}", "f", 0).is_empty());
    }
    #[test]
    fn knows_moments() {
        let m = |s: &str| moment(&Value::String(s.into()));
        assert_eq!(m("1970-01-01T02:00:00+02:00"), Some(0));
        assert_eq!(m("1970-01-01T00:00:05.250Z"), Some(5));
        assert_eq!(moment(&serde_json::json!(1_700_000_000_000i64)), Some(1_700_000_000));
        assert_eq!((m("soon"), m("1970-01-01T"), m("ąęśćżźółnń")), (None, None, None));
    }
    #[test]
    fn the_newest_reading_counts() {
        let p = |id: &str, seen| Plan { id: id.into(), seen, ..Default::default() };
        let m = merge(vec![p("a", 1), p("b", 5), p("a", 3), p("b", 2)]);
        assert_eq!(m.iter().map(|p| (p.id.as_str(), p.seen)).collect::<Vec<_>>(), [("a", 3), ("b", 5)]);
    }
    #[test]
    fn one_account_of_each_service_is_on_the_bar() {
        let p = |id: &str, maker: &str| Plan { id: id.into(), maker: maker.into(), ..Default::default() };
        let all = [p("a", "A"), p("a2", "A"), p("b", "B"), p("c", "C"), p("d", "D")];
        let mut cfg = Ai::default();
        assert_eq!(seats(&cfg, &all), [Seat::Bar, Seat::Panel, Seat::Bar, Seat::Bar, Seat::Panel]);
        cfg.accounts = [("a".to_string(), Seat::Hidden), ("a2".to_string(), Seat::Bar)].into();
        assert_eq!(seats(&cfg, &all)[..2], [Seat::Hidden, Seat::Bar]);
    }
    #[test]
    fn predicts() {
        let w = win(80.0, 18000, 18000);
        assert!(w.runs_out(9000).is_some_and(|s| (s - 2250).abs() < 3));
        assert_eq!((w.current(18000).used, win(80.0, 0, 0).current(5).used), (0.0, 80.0));
        assert_eq!((w.gone(9000), w.gone(-1), w.gone(18000)), (Some(0.5), None, None));
        assert_eq!((win(30.0, 7 * DAY, 7 * DAY).runs_out(5 * DAY), win(9.0, 18000, 18000).runs_out(10), win(50.0, 0, 0).runs_out(5)), (None, None, None));
    }
    #[test]
    fn says_it_once() {
        assert_eq!([turn(89.0, 91.0), turn(91.0, 95.0), turn(95.0, 89.0), turn(95.0, 0.0), turn(0.0, 10.0)], [Some(Turn::NearlyOut), None, None, Some(Turn::Fresh), None]);
    }
    #[test]
    fn reads_claude_jsonl_and_resists_malformed() {
        let log = "{\"x\":1}\n{\"payload\":{\"rate_limits\":{\"five_hour\":{\"used_percentage\":42.0,\"resets_at\":500}}}}\nbroken rate_limits";
        let p = claude_jsonl(log, 10).unwrap();
        assert_eq!((p.id.as_str(), p.windows.len(), p.windows[0].used), ("claude", 1, 42.0));
        assert_eq!(claude_jsonl("not json", 0), None);
    }
    #[test]
    fn reads_gemini_cli_and_fallback_formats() {
        let native = gemini_cli(r#"{"quota":{"used":45,"limit":100,"resets_at":"1970-01-02T00:00:00Z"}}"#, 5).unwrap();
        assert_eq!((native.id.as_str(), native.maker.as_str(), native.windows[0].used, native.windows[0].resets_at), ("gemini", "Gemini", 45.0, DAY));
        let models = gemini_cli(r#"{"models":{"gemini-2.5-pro":{"used":25,"limit":50}}}"#, 5).unwrap();
        assert_eq!((models.windows[0].label.as_str(), models.windows[0].used), ("gemini-2.5-pro", 50.0));
        let manual = gemini_cli(r#"{"name":"Gemini","windows":[{"used":60,"of":100}]}"#, 5).unwrap();
        assert_eq!((manual.id.as_str(), manual.windows[0].used), ("gemini", 60.0));
        assert_eq!(gemini_cli("{bad", 0), None);
        assert_eq!(gemini_cli("{}", 0), None);
    }
    #[test]
    fn reads_cursor_copilot_windsurf_and_ollama_usage() {
        let cur = cursor_usage(r#"{"gpt-4":{"numRequests":125,"maxRequestUsage":500},"endOfMonth":"1970-01-02T00:00:00Z"}"#, 10).unwrap();
        assert_eq!((cur.id.as_str(), cur.windows[0].label.as_str(), cur.windows[0].used, cur.windows[0].resets_at), ("cursor", "", 25.0, DAY));
        assert_eq!(cursor_usage("{", 0), None);

        let cop =
            copilot_usage(r#"{"quota_reset_date":"1970-01-02","quota_snapshots":{"premium_interactions":{"percent_remaining":70.0,"unlimited":false},"completions":{"unlimited":true}}}"#, 10).unwrap();
        assert_eq!((cop.id.as_str(), cop.windows.len(), cop.windows[0].used, cop.windows[0].resets_at), ("copilot", 1, 30.0, DAY));
        assert_eq!(copilot_usage("{}", 0), None);

        let ws = windsurf_usage(r#"{"usedPromptCredits":50,"availablePromptCredits":200,"usedFlowActionCredits":10,"availableFlowActionCredits":100,"planEnd":"1970-01-02T00:00:00Z"}"#, 10).unwrap();
        assert_eq!((ws.id.as_str(), ws.windows.len(), ws.windows[0].used, ws.windows[1].used), ("windsurf", 2, 25.0, 10.0));
        assert_eq!(windsurf_usage("not json", 0), None);

        let ol = ollama_ps(r#"{"models":[{"name":"llama3.2:latest","size":2000,"size_vram":1500,"expires_at":"1970-01-02T00:00:00Z"}]}"#, 10).unwrap();
        assert_eq!((ol.id.as_str(), ol.windows.len(), ol.windows[0].used, ol.windows[1].label.as_str()), ("ollama", 2, 75.0, "llama3.2:latest"));
        let ol_idle = ollama_ps(r#"{"models":[]}"#, 10).unwrap();
        assert_eq!((ol_idle.windows.len(), ol_idle.windows[0].used), (1, 0.0));
        assert_eq!(ollama_ps("{}", 0), None);
    }
}
