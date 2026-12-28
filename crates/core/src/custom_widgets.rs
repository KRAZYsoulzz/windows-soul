//! Declarative TOML custom widget engine: schema, validation, directory loader,
//! JSON/RSS/Atom/command payload extraction, template interpolation, and board drag math.
use crate::config::{PinnedWidget, WidgetSize};
use crate::widgets::WidgetCat;
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Minimum allowed polling interval in seconds (prevents abusive tight loops).
pub const MIN_REFRESH_SECS: u64 = 15;
/// Maximum allowed polling interval in seconds (24 hours).
pub const MAX_REFRESH_SECS: u64 = 86_400;
/// Default polling interval in seconds (5 minutes).
pub const DEFAULT_REFRESH_SECS: u64 = 300;

/// Minimum HTTP / command timeout in milliseconds.
pub const MIN_TIMEOUT_MS: u32 = 500;
/// Maximum HTTP / command timeout in milliseconds.
pub const MAX_TIMEOUT_MS: u32 = 15_000;
/// Default HTTP / command timeout in milliseconds.
pub const DEFAULT_TIMEOUT_MS: u32 = 5_000;

/// Minimum response / stdout byte cap.
pub const MIN_MAX_BYTES: usize = 1024;
/// Maximum response / stdout byte cap (1 MiB).
pub const MAX_MAX_BYTES: usize = 1_048_576;
/// Default response / stdout byte cap (256 KiB).
pub const DEFAULT_MAX_BYTES: usize = 262_144;

/// Prefix used to distinguish custom TOML widget IDs from built-in catalog IDs.
pub const CUSTOM_PREFIX: &str = "custom:";

/// Check if a widget slug (without `"custom:"` prefix) is valid.
pub fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty() && slug.len() <= 64 && slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') && !slug.starts_with('-') && !slug.ends_with('-')
}

/// Check if a full custom widget ID (`"custom:<slug>"`) is syntactically valid.
pub fn is_valid_custom_id(id: &str) -> bool {
    id.strip_prefix(CUSTOM_PREFIX).is_some_and(is_valid_slug)
}

/// Normalize a user-provided ID from TOML (`"ci-status"` or `"custom:ci-status"`) into `"custom:ci-status"`.
pub fn normalize_custom_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let slug = trimmed.strip_prefix(CUSTOM_PREFIX).unwrap_or(&trimmed);
    if !is_valid_slug(slug) {
        return None;
    }
    Some(format!("{CUSTOM_PREFIX}{slug}"))
}

/// Validate a remote URL: HTTPS required, except `http://localhost` and `http://127.0.0.1` for local webhooks.
pub fn is_allowed_url(url: &str) -> bool {
    let u = url.trim();
    if u.starts_with("https://") && u.len() > 8 {
        return true;
    }
    if let Some(rest) = u.strip_prefix("http://") {
        let host = rest.split(['/', ':', '?']).next().unwrap_or("");
        return host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
    }
    false
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    #[default]
    HttpsJson,
    Webhook,
    Rss,
    File,
    Command,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayoutTemplate {
    #[default]
    Metric,
    Progress,
    List,
    Status,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceSpec {
    #[serde(rename = "type")]
    pub kind: SourceKind,
    pub url: String,
    pub path: String,
    pub command: String,
    pub args: Vec<String>,
    pub method: String,
    pub body: String,
    pub headers: BTreeMap<String, String>,
    pub refresh_secs: Option<u64>,
    pub timeout_ms: Option<u32>,
    pub max_bytes: Option<usize>,
}

impl SourceSpec {
    pub fn effective_refresh_secs(&self) -> u64 {
        self.refresh_secs.unwrap_or(DEFAULT_REFRESH_SECS).clamp(MIN_REFRESH_SECS, MAX_REFRESH_SECS)
    }
    pub fn effective_timeout_ms(&self) -> u32 {
        self.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS).clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS)
    }
    pub fn effective_max_bytes(&self) -> usize {
        self.max_bytes.unwrap_or(DEFAULT_MAX_BYTES).clamp(MIN_MAX_BYTES, MAX_MAX_BYTES)
    }
    pub fn effective_method(&self) -> &str {
        match self.method.trim().to_ascii_uppercase().as_str() {
            "POST" => "POST",
            _ => "GET",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtractSpec {
    pub value: String,
    pub subtitle: String,
    pub unit: String,
    pub progress: String,
    pub progress_max: Option<f32>,
    pub status: String,
    pub items: String,
    pub item_title: String,
    pub item_subtitle: String,
    pub item_url: String,
    pub link: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutSpec {
    pub template: LayoutTemplate,
    pub label: String,
    pub accent: String,
    pub bar_label: String,
    pub max_items: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingField {
    pub key: String,
    pub label: String,
    pub default: String,
    pub hint: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RawCustomWidget {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub category: String,
    pub default_size: WidgetSize,
    pub icon: String,
    pub source: SourceSpec,
    pub extract: ExtractSpec,
    pub layout: LayoutSpec,
    pub settings: Vec<SettingField>,
}

impl Default for RawCustomWidget {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            summary: String::new(),
            category: "custom".into(),
            default_size: WidgetSize::Compact,
            icon: String::new(),
            source: SourceSpec::default(),
            extract: ExtractSpec::default(),
            layout: LayoutSpec::default(),
            settings: vec![],
        }
    }
}

/// Validated, ready-to-run custom widget definition loaded from a TOML file.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomWidgetDef {
    /// Normalized runtime ID (`"custom:<slug>"`).
    pub id: String,
    pub name: String,
    pub summary: String,
    pub cat: WidgetCat,
    pub default_size: WidgetSize,
    pub icon: String,
    pub source: SourceSpec,
    pub extract: ExtractSpec,
    pub layout: LayoutSpec,
    pub settings: Vec<SettingField>,
    pub file: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomWidgetError {
    pub file: PathBuf,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadReport {
    pub widgets: Vec<CustomWidgetDef>,
    pub errors: Vec<CustomWidgetError>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusTone {
    #[default]
    Neutral,
    Good,
    Warn,
    Bad,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomListItem {
    pub title: String,
    pub subtitle: String,
    pub url: String,
}

/// Live evaluated payload for a single custom widget instance.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomWidgetData {
    pub title: String,
    pub value: String,
    pub subtitle: String,
    pub unit: String,
    pub progress: Option<f32>,
    pub status_text: String,
    pub tone: StatusTone,
    pub items: Vec<CustomListItem>,
    pub link: String,
    pub error: Option<String>,
    pub blocked_command: bool,
    pub updated_at: i64,
}

pub fn parse_category(s: &str) -> WidgetCat {
    match s.trim().to_ascii_lowercase().as_str() {
        "system" => WidgetCat::System,
        "windows" => WidgetCat::Windows,
        "productivity" => WidgetCat::Productivity,
        "media" => WidgetCat::Media,
        "home" => WidgetCat::Home,
        "dev-ai" | "dev" | "ai" => WidgetCat::DevAi,
        _ => WidgetCat::Custom,
    }
}

/// Parse and validate a single custom widget TOML document.
pub fn parse_widget(toml_text: &str, file: PathBuf) -> Result<CustomWidgetDef, CustomWidgetError> {
    let err = |msg: String| CustomWidgetError { file: file.clone(), message: msg };
    let raw: RawCustomWidget = toml::from_str(toml_text).map_err(|e| err(format!("TOML syntax error: {e}")))?;

    let raw_id = if raw.id.trim().is_empty() { file.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string() } else { raw.id.clone() };
    let id = normalize_custom_id(&raw_id).ok_or_else(|| err(format!("invalid widget id '{raw_id}' (use ASCII letters, digits, '-' or '_')")))?;
    let slug = id.strip_prefix(CUSTOM_PREFIX).unwrap_or(&id);
    if crate::widgets::find(slug).is_some() {
        return Err(err(format!("widget id '{slug}' collides with a built-in widget")));
    }

    let name = if raw.name.trim().is_empty() { slug.to_string() } else { raw.name.trim().to_string() };
    let summary = if raw.summary.trim().is_empty() { "Custom TOML widget".to_string() } else { raw.summary.trim().to_string() };

    let mut source = raw.source;
    source.refresh_secs = Some(source.effective_refresh_secs());
    source.timeout_ms = Some(source.effective_timeout_ms());
    source.max_bytes = Some(source.effective_max_bytes());

    match source.kind {
        SourceKind::HttpsJson | SourceKind::Webhook | SourceKind::Rss => {
            if source.url.trim().is_empty() {
                return Err(err("source.url is required for HTTP/RSS/webhook widgets".into()));
            }
            // Allow template placeholders like {{url}} or check scheme directly when literal.
            if !source.url.trim().starts_with("{{") && !is_allowed_url(&source.url) {
                return Err(err("source.url must use https:// (or http://localhost / http://127.0.0.1)".into()));
            }
        }
        SourceKind::File => {
            if source.path.trim().is_empty() {
                return Err(err("source.path is required for file widgets".into()));
            }
        }
        SourceKind::Command => {
            if source.command.trim().is_empty() {
                return Err(err("source.command is required for command widgets".into()));
            }
        }
    }

    Ok(CustomWidgetDef {
        id,
        name,
        summary,
        cat: parse_category(&raw.category),
        default_size: raw.default_size,
        icon: raw.icon.trim().to_ascii_lowercase(),
        source,
        extract: raw.extract,
        layout: raw.layout,
        settings: raw.settings,
        file,
    })
}

/// Load all `*.toml` widget definitions from `dir`. Malformed files are recorded in `errors`
/// and skipped without affecting any other widget.
pub fn load_dir(dir: &Path) -> LoadReport {
    let mut report = LoadReport::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return report;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml"))).collect();
    paths.sort();

    let mut seen_ids = HashSet::new();
    for path in paths {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                report.errors.push(CustomWidgetError { file: path, message: format!("failed to read file: {e}") });
                continue;
            }
        };
        match parse_widget(&text, path.clone()) {
            Ok(def) => {
                if !seen_ids.insert(def.id.clone()) {
                    report.errors.push(CustomWidgetError { file: path, message: format!("duplicate custom widget id '{}'", def.id) });
                } else {
                    report.widgets.push(def);
                }
            }
            Err(e) => report.errors.push(e),
        }
    }
    report
}

/// Replace `{{key}}` placeholders using per-instance settings with fallback to declared defaults.
pub fn interpolate(template: &str, settings: &BTreeMap<String, String>, defaults: &[SettingField]) -> String {
    if !template.contains("{{") {
        return template.to_string();
    }
    let mut out = template.to_string();
    for field in defaults {
        let val = settings.get(&field.key).filter(|s| !s.is_empty()).unwrap_or(&field.default);
        out = out.replace(&format!("{{{{{}}}}}", field.key), val);
    }
    for (k, v) in settings {
        out = out.replace(&format!("{{{{{k}}}}}"), v);
    }
    out
}

/// Extract a JSON value using either JSON Pointer (`"/a/b/0"`) or dot/bracket syntax (`"a.b[0].c"`).
pub fn extract_json_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let p = path.trim();
    if p.is_empty() {
        return None;
    }
    if p.starts_with('/') {
        return root.pointer(p);
    }
    let mut cur = root;
    for segment in p.split('.') {
        if segment.is_empty() {
            continue;
        }
        let mut rest = segment;
        while !rest.is_empty() {
            if let Some(br) = rest.find('[') {
                let key = &rest[..br];
                if !key.is_empty() {
                    cur = cur.get(key)?;
                }
                let after = &rest[br + 1..];
                let end = after.find(']')?;
                let idx_str = &after[..end];
                let idx: usize = idx_str.parse().ok()?;
                cur = cur.as_array()?.get(idx)?;
                rest = &after[end + 1..];
            } else {
                if let Ok(idx) = rest.parse::<usize>() {
                    if let Some(arr) = cur.as_array() {
                        cur = arr.get(idx)?;
                        break;
                    }
                }
                cur = cur.get(rest)?;
                break;
            }
        }
    }
    Some(cur)
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(a) => format!("{} items", a.len()),
        Value::Object(_) => v.to_string(),
    }
}

fn value_to_f32(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) => n.as_f64().map(|f| f as f32),
        Value::String(s) => s.trim().trim_end_matches('%').parse::<f32>().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

pub fn classify_status(s: &str) -> StatusTone {
    let l = s.trim().to_ascii_lowercase();
    if l.is_empty() {
        return StatusTone::Neutral;
    }
    if ["ok", "pass", "passed", "passing", "success", "healthy", "up", "online", "green", "active", "good", "true", "operational"].iter().any(|k| l.contains(k)) {
        StatusTone::Good
    } else if ["fail", "failed", "failing", "error", "down", "offline", "red", "critical", "outage", "broken", "false"].iter().any(|k| l.contains(k)) {
        StatusTone::Bad
    } else if ["warn", "warning", "degraded", "pending", "running", "yellow", "amber", "slow", "partial"].iter().any(|k| l.contains(k)) {
        StatusTone::Warn
    } else {
        StatusTone::Neutral
    }
}

/// Zero-dependency RSS 2.0 and Atom XML feed parser.
pub fn parse_feed(xml: &str, max_items: usize) -> (String, Vec<CustomListItem>) {
    let feed_title = extract_xml_tag(xml, "title").unwrap_or_default();
    let mut items = Vec::new();
    let limit = max_items.clamp(1, 20);

    // RSS 2.0 `<item>...</item>`
    for block in split_xml_blocks(xml, "item").into_iter().take(limit) {
        let title = extract_xml_tag(block, "title").unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let subtitle = extract_xml_tag(block, "pubDate").or_else(|| extract_xml_tag(block, "dc:date")).or_else(|| extract_xml_tag(block, "author")).unwrap_or_default();
        let url = extract_xml_tag(block, "link").filter(|u| u.starts_with("https://") || u.starts_with("http://")).unwrap_or_default();
        items.push(CustomListItem { title, subtitle, url });
    }

    // Atom `<entry>...</entry>` fallback
    if items.is_empty() {
        for block in split_xml_blocks(xml, "entry").into_iter().take(limit) {
            let title = extract_xml_tag(block, "title").unwrap_or_default();
            if title.is_empty() {
                continue;
            }
            let subtitle = extract_xml_tag(block, "updated").or_else(|| extract_xml_tag(block, "published")).unwrap_or_default();
            let url = extract_atom_link(block).or_else(|| extract_xml_tag(block, "link")).filter(|u| u.starts_with("https://") || u.starts_with("http://")).unwrap_or_default();
            items.push(CustomListItem { title, subtitle, url });
        }
    }

    (feed_title, items)
}

fn split_xml_blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after_open = &rest[start + open.len()..];
        let Some(gt) = after_open.find('>') else { break };
        let body = &after_open[gt + 1..];
        let Some(end) = body.find(&close) else { break };
        out.push(&body[..end]);
        rest = &body[end + close.len()..];
    }
    out
}

fn extract_xml_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = block.find(&open)?;
    let after = &block[start + open.len()..];
    // Ensure tag boundary (space, '>', or '/')
    let first = after.chars().next()?;
    if first != '>' && !first.is_whitespace() {
        return None;
    }
    let gt = after.find('>')?;
    let body = &after[gt + 1..];
    let end = body.find(&close)?;
    let raw = body[..end].trim();
    let stripped = raw.strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")).unwrap_or(raw);
    let decoded = decode_xml_entities(stripped);
    let clean = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    (!clean.is_empty()).then_some(clean)
}

fn extract_atom_link(block: &str) -> Option<String> {
    let mut rest = block;
    while let Some(pos) = rest.find("<link") {
        let after = &rest[pos + 5..];
        let end = after.find('>')?;
        let attrs = &after[..end];
        if let Some(href_pos) = attrs.find("href=") {
            let after_eq = &attrs[href_pos + 5..];
            let quote = after_eq.chars().next()?;
            if quote == '"' || quote == '\'' {
                let val_end = after_eq[1..].find(quote)?;
                return Some(decode_xml_entities(&after_eq[1..1 + val_end]));
            }
        }
        rest = &after[end + 1..];
    }
    None
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'")
}

/// Evaluate raw source text (JSON, RSS/Atom XML, or command stdout) into renderable `CustomWidgetData`.
pub fn evaluate_payload(def: &CustomWidgetDef, raw: &str, settings: &BTreeMap<String, String>, now_unix: i64) -> CustomWidgetData {
    let title = settings
        .get("label")
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .or_else(|| (!def.layout.label.trim().is_empty()).then(|| interpolate(&def.layout.label, settings, &def.settings)))
        .unwrap_or_else(|| def.name.clone());

    let max_items = def.layout.max_items.unwrap_or(6).clamp(1, 20);

    match def.source.kind {
        SourceKind::Rss => {
            let (feed_title, items) = parse_feed(raw, max_items);
            let value = items.first().map(|i| i.title.clone()).unwrap_or_else(|| "No entries".into());
            let subtitle = if !feed_title.is_empty() { feed_title } else { format!("{} items", items.len()) };
            let link = items.first().map(|i| i.url.clone()).unwrap_or_default();
            CustomWidgetData {
                title,
                value,
                subtitle,
                unit: String::new(),
                progress: None,
                status_text: format!("{} items", items.len()),
                tone: if items.is_empty() { StatusTone::Neutral } else { StatusTone::Good },
                items,
                link,
                error: None,
                blocked_command: false,
                updated_at: now_unix,
            }
        }
        SourceKind::HttpsJson | SourceKind::Webhook | SourceKind::File => match serde_json::from_str::<Value>(raw) {
            Ok(json) => evaluate_json(def, &json, title, max_items, now_unix),
            Err(e) => CustomWidgetData { title, error: Some(format!("Invalid JSON: {e}")), tone: StatusTone::Bad, updated_at: now_unix, ..Default::default() },
        },
        SourceKind::Command => {
            if let Ok(json) = serde_json::from_str::<Value>(raw) {
                evaluate_json(def, &json, title, max_items, now_unix)
            } else {
                let lines: Vec<String> = raw.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
                let value = lines.first().cloned().unwrap_or_else(|| "—".into());
                let subtitle = lines.get(1).cloned().unwrap_or_default();
                let items = lines.iter().take(max_items).map(|l| CustomListItem { title: l.clone(), subtitle: String::new(), url: String::new() }).collect();
                let tone = classify_status(&value);
                CustomWidgetData {
                    title,
                    value: value.clone(),
                    subtitle,
                    unit: def.extract.unit.clone(),
                    progress: value.trim().trim_end_matches('%').parse::<f32>().ok().map(|n| if n > 1.0 { (n / 100.0).clamp(0.0, 1.0) } else { n.clamp(0.0, 1.0) }),
                    status_text: value,
                    tone,
                    items,
                    link: String::new(),
                    error: None,
                    blocked_command: false,
                    updated_at: now_unix,
                }
            }
        }
    }
}

fn evaluate_json(def: &CustomWidgetDef, json: &Value, title: String, max_items: usize, now_unix: i64) -> CustomWidgetData {
    let ex = &def.extract;
    let value = extract_json_path(json, &ex.value).map(value_to_string).unwrap_or_default();
    let subtitle = extract_json_path(json, &ex.subtitle).map(value_to_string).unwrap_or_default();
    let status_text = if !ex.status.is_empty() { extract_json_path(json, &ex.status).map(value_to_string).unwrap_or_default() } else { value.clone() };
    let tone = classify_status(&status_text);
    let link = extract_json_path(json, &ex.link).map(value_to_string).filter(|u| u.starts_with("https://") || u.starts_with("http://")).unwrap_or_default();

    let progress = if !ex.progress.is_empty() {
        extract_json_path(json, &ex.progress).and_then(value_to_f32).map(|v| {
            if let Some(max) = ex.progress_max {
                if max > 0.0 {
                    (v / max).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            } else if v > 1.0 {
                (v / 100.0).clamp(0.0, 1.0)
            } else {
                v.clamp(0.0, 1.0)
            }
        })
    } else {
        None
    };

    let mut items = Vec::new();
    if !ex.items.is_empty() {
        if let Some(arr) = extract_json_path(json, &ex.items).and_then(Value::as_array) {
            for elem in arr.iter().take(max_items) {
                let it_title = if !ex.item_title.is_empty() { extract_json_path(elem, &ex.item_title).map(value_to_string).unwrap_or_default() } else { value_to_string(elem) };
                if it_title.is_empty() {
                    continue;
                }
                let it_sub = if !ex.item_subtitle.is_empty() { extract_json_path(elem, &ex.item_subtitle).map(value_to_string).unwrap_or_default() } else { String::new() };
                let it_url = if !ex.item_url.is_empty() {
                    extract_json_path(elem, &ex.item_url).map(value_to_string).filter(|u| u.starts_with("https://") || u.starts_with("http://")).unwrap_or_default()
                } else {
                    String::new()
                };
                items.push(CustomListItem { title: it_title, subtitle: it_sub, url: it_url });
            }
        }
    }

    CustomWidgetData { title, value, subtitle, unit: ex.unit.clone(), progress, status_text, tone, items, link, error: None, blocked_command: false, updated_at: now_unix }
}

/// Starter TOML template created when the user clicks "+ New widget" in the Gallery.
pub fn sample_widget_toml(slug: &str) -> String {
    format!(
        r#"# Windows Soul Custom Widget
# Edit this file and save — the board reloads automatically.
id = "{slug}"
name = "GitHub Status"
summary = "Live status indicator from an HTTPS JSON API"
category = "custom"
default_size = "compact"
icon = "globe"

[source]
type = "https-json"
url = "https://www.githubstatus.com/api/v2/status.json"
refresh_secs = 120
timeout_ms = 5000
max_bytes = 65536

[extract]
value = "status.description"
status = "status.indicator"
subtitle = "page.name"
link = "page.url"

[layout]
template = "status"
bar_label = "GH"
"#
    )
}

/// Given packed card rectangles on the board and a pointer position `(px, py)` in board body space,
/// return the target index in `widgets` where a dragged card should be dropped.
pub fn drop_target_index(rects: &[Rect], from_idx: usize, px: f32, py: f32) -> usize {
    if rects.is_empty() {
        return 0;
    }
    // Direct hit on any card rectangle wins immediately.
    for (i, r) in rects.iter().enumerate() {
        if r.contains(px, py) {
            return i;
        }
    }
    // Otherwise pick the nearest card center.
    let mut best = from_idx.min(rects.len() - 1);
    let mut best_d2 = f32::MAX;
    for (i, r) in rects.iter().enumerate() {
        let dx = px - r.cx();
        let dy = py - r.cy();
        let d2 = dx * dx + dy * dy;
        if d2 < best_d2 {
            best_d2 = d2;
            best = i;
        }
    }
    best
}

/// Return a reordered clone of `widgets` with `instance_id` moved to `target_idx`.
pub fn preview_reorder(widgets: &[PinnedWidget], instance_id: &str, target_idx: usize) -> Vec<PinnedWidget> {
    let mut out = widgets.to_vec();
    reorder_by_instance(&mut out, instance_id, target_idx);
    out
}

/// Move the widget matching `instance_id` directly to `target_idx`. Returns `true` if order changed.
pub fn reorder_by_instance(widgets: &mut Vec<PinnedWidget>, instance_id: &str, target_idx: usize) -> bool {
    let Some(from) = widgets.iter().position(|w| w.instance_id == instance_id) else {
        return false;
    };
    let to = target_idx.min(widgets.len().saturating_sub(1));
    if from == to {
        return false;
    }
    let item = widgets.remove(from);
    widgets.insert(to, item);
    true
}

/// Deterministic bin-packing helper for tests and board layout (mirrors `board::pack`).
pub fn pack_rects(items: &[PinnedWidget], width: f32, cols: usize, gap: f32, row_h: f32) -> (Vec<Rect>, f32) {
    let col_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
    let mut grid: Vec<Vec<bool>> = vec![];
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let (cw, ch) = match item.size {
            WidgetSize::Compact => (1, 1),
            WidgetSize::Wide => (2, 1),
            WidgetSize::Large => (2, 2),
        };
        let mut placed = None;
        'search: for row in 0..256 {
            while grid.len() < row + ch {
                grid.push(vec![false; cols]);
            }
            for col in 0..=(cols.saturating_sub(cw)) {
                let mut free = true;
                for dy in 0..ch {
                    for dx in 0..cw {
                        if grid[row + dy][col + dx] {
                            free = false;
                            break;
                        }
                    }
                }
                if free {
                    for dy in 0..ch {
                        for dx in 0..cw {
                            grid[row + dy][col + dx] = true;
                        }
                    }
                    placed = Some((col, row));
                    break 'search;
                }
            }
        }
        let (col, row) = placed.unwrap_or((0, grid.len()));
        let x = col as f32 * (col_w + gap);
        let y = row as f32 * (row_h + gap);
        let w = cw as f32 * col_w + (cw - 1) as f32 * gap;
        let h = ch as f32 * row_h + (ch - 1) as f32 * gap;
        out.push(rect(x, y, w, h));
    }
    let total_h = out.iter().map(|r| r.bottom()).fold(0.0, f32::max);
    (out, total_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_https_json_and_clamps_guardrails() {
        let toml = r#"
id = "ci-build"
name = "CI Status"
summary = "Main branch workflow"
default_size = "wide"

[source]
type = "https-json"
url = "https://api.example.com/repos/{{repo}}/status"
refresh_secs = 2
timeout_ms = 999999
max_bytes = 99999999

[extract]
value = "runs[0].conclusion"
subtitle = "runs[0].name"
progress = "runs[0].coverage"
progress_max = 100.0
status = "runs[0].conclusion"
link = "runs[0].html_url"

[layout]
template = "progress"
label = "{{repo}} CI"

[[settings]]
key = "repo"
label = "Repository"
default = "soul/core"
"#;
        let def = parse_widget(toml, PathBuf::from("ci-build.toml")).unwrap();
        assert_eq!(def.id, "custom:ci-build");
        assert_eq!(def.source.effective_refresh_secs(), MIN_REFRESH_SECS);
        assert_eq!(def.source.effective_timeout_ms(), MAX_TIMEOUT_MS);
        assert_eq!(def.source.effective_max_bytes(), MAX_MAX_BYTES);

        let mut settings = BTreeMap::new();
        settings.insert("repo".into(), "acme/app".into());
        assert_eq!(interpolate(&def.source.url, &settings, &def.settings), "https://api.example.com/repos/acme/app/status");

        let json = r#"{"runs":[{"name":"Build & Test","conclusion":"success","coverage":87.5,"html_url":"https://example.com/run/1"}]}"#;
        let data = evaluate_payload(&def, json, &settings, 12345);
        assert_eq!(data.title, "acme/app CI");
        assert_eq!(data.value, "success");
        assert_eq!(data.subtitle, "Build & Test");
        assert_eq!(data.tone, StatusTone::Good);
        assert!((data.progress.unwrap() - 0.875).abs() < 0.001);
        assert_eq!(data.link, "https://example.com/run/1");
    }

    #[test]
    fn rejects_invalid_url_and_builtin_collision() {
        let bad_url = r#"
id = "insecure"
[source]
type = "https-json"
url = "http://evil.example.com/data.json"
"#;
        assert!(parse_widget(bad_url, PathBuf::from("insecure.toml")).is_err());

        let local_ok = r#"
id = "local-hook"
[source]
type = "webhook"
url = "http://127.0.0.1:8080/status"
"#;
        assert!(parse_widget(local_ok, PathBuf::from("local-hook.toml")).is_ok());

        let collision = r#"
id = "clock"
[source]
type = "file"
path = "C:\\data.json"
"#;
        assert!(parse_widget(collision, PathBuf::from("clock.toml")).is_err());
    }

    #[test]
    fn parses_rss_and_atom_feeds() {
        let rss = r#"<?xml version="1.0"?>
<rss version="2.0"><channel>
  <title>Tech News</title>
  <item><title><![CDATA[Rust 2.0 &amp; Beyond]]></title><link>https://example.com/1</link><pubDate>Mon, 27 Dec 2026</pubDate></item>
  <item><title>Second Story</title><link>https://example.com/2</link></item>
</channel></rss>"#;
        let (title, items) = parse_feed(rss, 5);
        assert_eq!(title, "Tech News");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Rust 2.0 & Beyond");
        assert_eq!(items[0].url, "https://example.com/1");

        let atom = r#"<feed><title>Releases</title>
  <entry><title>v0.7.0</title><link href="https://example.com/v07" rel="alternate"/><updated>2026-12-27T10:00:00Z</updated></entry>
</feed>"#;
        let (atitle, aitems) = parse_feed(atom, 5);
        assert_eq!(atitle, "Releases");
        assert_eq!(aitems.len(), 1);
        assert_eq!(aitems[0].title, "v0.7.0");
        assert_eq!(aitems[0].url, "https://example.com/v07");
    }

    #[test]
    fn load_dir_drops_invalid_files_without_failing_valid_ones() {
        let dir = std::env::temp_dir().join(format!("soul-custom-widgets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("good.toml"), sample_widget_toml("gh-status")).unwrap();
        std::fs::write(dir.join("broken.toml"), "id = [not valid toml").unwrap();
        std::fs::write(dir.join("bad_url.toml"), "id = \"bad\"\n[source]\ntype = \"rss\"\nurl = \"ftp://nope\"").unwrap();

        let report = load_dir(&dir);
        assert_eq!(report.widgets.len(), 1);
        assert_eq!(report.widgets[0].id, "custom:gh-status");
        assert_eq!(report.errors.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drag_drop_target_and_reorder_by_instance() {
        let mut widgets =
            vec![PinnedWidget::new("clock", "clock-1", WidgetSize::Compact), PinnedWidget::new("weather", "weather-1", WidgetSize::Wide), PinnedWidget::new("clock", "clock-2", WidgetSize::Compact)];
        let (rects, _) = pack_rects(&widgets, 900.0, 3, 12.0, 148.0);
        // Dragging bottom card onto top-left card center targets index 0.
        let target = drop_target_index(&rects, 2, rects[0].cx(), rects[0].cy());
        assert_eq!(target, 0);
        assert!(reorder_by_instance(&mut widgets, "clock-2", target));
        assert_eq!(widgets[0].instance_id, "clock-2");
        assert_eq!(widgets[1].instance_id, "clock-1");
        assert_eq!(widgets[2].instance_id, "weather-1");
    }
}
