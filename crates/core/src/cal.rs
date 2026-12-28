//! Pure-Rust calendar provider protocol helpers (Google Calendar, Microsoft Graph, CalDAV),
//! OAuth 2.0 PKCE helpers, and offline write-back retry queue. Free of OS and network code.
use crate::date::{Date, DAY};
use crate::ics::{self, Event};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Google,
    Outlook,
    CalDav,
}

impl ProviderKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Google => "Google Calendar",
            Self::Outlook => "Microsoft Outlook",
            Self::CalDav => "CalDAV",
        }
    }
}

/// Non-secret metadata for a connected calendar account (safe for UI state and non-sensitive logs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarAccount {
    pub id: String,
    pub provider: ProviderKind,
    pub label: String,
    pub calendar_id: String,
    pub caldav_url: String,
    pub caldav_username: String,
    pub client_id: String,
    pub sync_token: String,
    pub etags: BTreeMap<String, String>,
    pub last_sync: i64,
    pub last_error: String,
}

impl Default for CalendarAccount {
    fn default() -> Self {
        Self {
            id: String::new(),
            provider: ProviderKind::Google,
            label: String::new(),
            calendar_id: String::new(),
            caldav_url: String::new(),
            caldav_username: String::new(),
            client_id: String::new(),
            sync_token: String::new(),
            etags: BTreeMap::new(),
            last_sync: 0,
            last_error: String::new(),
        }
    }
}

/// Encrypted account record persisted in `calendar-sync.json`.
/// Plaintext refresh tokens and CalDAV passwords are NEVER written to disk or logged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredCalendarAccount {
    #[serde(flatten)]
    pub meta: CalendarAccount,
    pub refresh_token_dpapi: String,
    pub password_dpapi: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarSyncStore {
    pub default_account_id: Option<String>,
    pub accounts: Vec<StoredCalendarAccount>,
}

/// Queued two-way calendar write operation persisted locally for offline resilience.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum PendingOp {
    Create { account_id: String, uid: String, title: String, start_utc: i64, end_utc: i64, all_day: bool },
    Delete { account_id: String, uid: String },
}

impl PendingOp {
    pub fn account_id(&self) -> &str {
        match self {
            Self::Create { account_id, .. } | Self::Delete { account_id, .. } => account_id,
        }
    }
    pub fn uid(&self) -> &str {
        match self {
            Self::Create { uid, .. } | Self::Delete { uid, .. } => uid,
        }
    }
}

/// Local offline retry queue for event creations and deletions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncQueue {
    pub ops: Vec<PendingOp>,
}

impl SyncQueue {
    pub fn enqueue_create(&mut self, account_id: String, uid: String, title: String, start_utc: i64, end_utc: i64, all_day: bool) {
        self.ops.retain(|o| !(o.account_id() == account_id && o.uid() == uid));
        self.ops.push(PendingOp::Create { account_id, uid, title, start_utc, end_utc, all_day });
    }

    /// Enqueues a remote deletion. If an unsent `Create` for the same event is still queued,
    /// cancels that `Create` without needing a remote network call.
    pub fn enqueue_delete(&mut self, account_id: String, uid: String) {
        let had_create = self.ops.iter().any(|o| matches!(o, PendingOp::Create { account_id: a, uid: u, .. } if a == &account_id && u == &uid));
        self.ops.retain(|o| !(o.account_id() == account_id && o.uid() == uid));
        if !had_create {
            self.ops.push(PendingOp::Delete { account_id, uid });
        }
    }

    pub fn remove_account(&mut self, account_id: &str) {
        self.ops.retain(|o| o.account_id() != account_id);
    }
}

/// Parsed page from a provider sync API (Google Calendar or Microsoft Graph).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProviderPage {
    pub events: Vec<Event>,
    pub removed_uids: Vec<String>,
    pub next_sync_token: Option<String>,
    pub next_page_token: Option<String>,
}

/// Merges incremental provider updates into an account's cached event list.
pub fn merge_provider_events(existing: &mut Vec<Event>, page: &ProviderPage) {
    if !page.removed_uids.is_empty() {
        existing.retain(|e| !page.removed_uids.iter().any(|u| u == &e.uid));
    }
    for ev in &page.events {
        if !ev.uid.is_empty() {
            existing.retain(|e| e.uid != ev.uid);
        }
        existing.push(ev.clone());
    }
    existing.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
}

// ── Encoding & OAuth 2.0 PKCE ─────────────────────────────────────────────────

const B64_STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64_encode_table(bytes: &[u8], table: &[u8; 64], pad: bool) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(table[((n >> 18) & 63) as usize] as char);
        out.push(table[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(table[((n >> 6) & 63) as usize] as char);
        } else if pad {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(table[(n & 63) as usize] as char);
        } else if pad {
            out.push('=');
        }
    }
    out
}

pub fn base64_encode(bytes: &[u8]) -> String {
    b64_encode_table(bytes, B64_STD, true)
}

pub fn base64url_encode(bytes: &[u8]) -> String {
    b64_encode_table(bytes, B64_URL, false)
}

/// Computes RFC 7636 PKCE `S256` code challenge (`BASE64URL(SHA256(verifier))`).
pub fn pkce_challenge(verifier: &str) -> String {
    let digest = crate::totp::sha256(verifier.as_bytes());
    base64url_encode(&digest)
}

/// RFC 3986 percent-encoding for query parameters and form bodies.
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

pub fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(v) = u8::from_str_radix(hex, 16) {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn google_authorize_url(client_id: &str, redirect_uri: &str, state: &str, challenge: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256&state={}",
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode("https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.readonly"),
        url_encode(challenge),
        url_encode(state),
    )
}

pub fn outlook_authorize_url(client_id: &str, redirect_uri: &str, state: &str, challenge: &str) -> String {
    format!(
        "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}",
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode("offline_access Calendars.ReadWrite User.Read"),
        url_encode(challenge),
        url_encode(state),
    )
}

/// Parses an HTTP loopback OAuth callback request line and returns `(code, state)`.
pub fn parse_oauth_callback(http_request: &str) -> Result<(String, String), String> {
    let first_line = http_request.lines().next().unwrap_or("");
    let target = first_line.split_whitespace().nth(1).ok_or_else(|| "Malformed OAuth callback".to_string())?;
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut code = String::new();
    let mut state = String::new();
    let mut err = String::new();
    let mut err_desc = String::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "code" => code = url_decode(v),
                "state" => state = url_decode(v),
                "error" => err = url_decode(v),
                "error_description" => err_desc = url_decode(v),
                _ => {}
            }
        }
    }
    if !err.is_empty() {
        return Err(if err_desc.is_empty() { err } else { format!("{err}: {err_desc}") });
    }
    if code.is_empty() {
        return Err("Authorization code missing in OAuth callback".into());
    }
    Ok((code, state))
}

// ── ISO-8601 / RFC 3339 Formatting & Parsing ──────────────────────────────────

pub fn format_rfc3339_utc(utc_secs: i64) -> String {
    let d = Date::of(utc_secs);
    let s = utc_secs.rem_euclid(DAY);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", d.y, d.m, d.d, s / 3600, s / 60 % 60, s % 60)
}

pub fn format_ics_utc(utc_secs: i64) -> String {
    let d = Date::of(utc_secs);
    let s = utc_secs.rem_euclid(DAY);
    format!("{:04}{:02}{:02}T{:02}{:02}{:02}Z", d.y, d.m, d.d, s / 3600, s / 60 % 60, s % 60)
}

pub fn format_date_ymd(secs: i64) -> String {
    Date::of(secs).key()
}

/// Parses RFC 3339 / ISO-8601 date or datetime strings into `(local_seconds, all_day)`.
/// Supports `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SSZ`, `YYYY-MM-DDTHH:MM:SS.fffZ`,
/// `YYYY-MM-DDTHH:MM:SS±HH:MM`, and bare `YYYY-MM-DDTHH:MM:SS` (treated as UTC when `assume_utc` is true).
pub fn parse_iso_datetime(s: &str, assume_utc: bool, to_local: &dyn Fn(i64) -> i64) -> Option<(i64, bool)> {
    let s = s.trim();
    let d = Date::parse(s.get(..10)?)?;
    if s.len() <= 10 {
        return Some((d.days() * DAY, true));
    }
    let rest = s.get(11..)?;
    let h: i64 = rest.get(0..2)?.parse().ok()?;
    let m: i64 = rest.get(3..5)?.parse().ok()?;
    let sec: i64 = rest.get(6..8)?.parse().ok()?;
    if h >= 24 || m >= 60 || sec >= 60 {
        return None;
    }
    let base = d.days() * DAY + h * 3600 + m * 60 + sec;
    let mut tail = rest.get(8..).unwrap_or("");
    if tail.starts_with('.') {
        let frac_end = tail[1..].find(|c: char| !c.is_ascii_digit()).map_or(tail.len(), |i| i + 1);
        tail = &tail[frac_end..];
    }
    if tail.eq_ignore_ascii_case("Z") {
        Some((to_local(base), false))
    } else if tail.len() >= 5 && (tail.starts_with('+') || tail.starts_with('-')) {
        let sign = if tail.starts_with('-') { -1i64 } else { 1i64 };
        let oh: i64 = tail.get(1..3)?.parse().ok()?;
        let om_start = if tail.as_bytes().get(3) == Some(&b':') { 4 } else { 3 };
        let om: i64 = tail.get(om_start..om_start + 2)?.parse().ok()?;
        let off = sign * (oh * 3600 + om * 60);
        Some((to_local(base - off), false))
    } else if assume_utc {
        Some((to_local(base), false))
    } else {
        Some((base, false))
    }
}

// ── Google Calendar REST API v3 ───────────────────────────────────────────────

pub fn parse_google_events(json: &str, source_id: &str, to_local: &dyn Fn(i64) -> i64) -> Result<ProviderPage, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("Invalid Google Calendar JSON: {e}"))?;
    let mut page = ProviderPage {
        next_sync_token: v.get("nextSyncToken").and_then(|x| x.as_str()).map(String::from),
        next_page_token: v.get("nextPageToken").and_then(|x| x.as_str()).map(String::from),
        ..Default::default()
    };
    if let Some(items) = v.get("items").and_then(|x| x.as_array()) {
        for item in items {
            let id = item.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if item.get("status").and_then(|x| x.as_str()).is_some_and(|s| s.eq_ignore_ascii_case("cancelled")) {
                if !id.is_empty() {
                    page.removed_uids.push(id);
                }
                continue;
            }
            let start_obj = item.get("start");
            let start_raw = start_obj.and_then(|o| o.get("dateTime").or_else(|| o.get("date"))).and_then(|x| x.as_str());
            let Some((start, all_day)) = start_raw.and_then(|s| parse_iso_datetime(s, true, to_local)) else {
                continue;
            };
            let end_obj = item.get("end");
            let end_raw = end_obj.and_then(|o| o.get("dateTime").or_else(|| o.get("date"))).and_then(|x| x.as_str());
            let end = end_raw.and_then(|s| parse_iso_datetime(s, true, to_local)).map_or(start + if all_day { DAY } else { 0 }, |x| x.0).max(start);

            let title = item.get("summary").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            let place = item.get("location").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            let description = item.get("description").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();

            let conf_entry = item
                .get("conferenceData")
                .and_then(|c| c.get("entryPoints"))
                .and_then(|e| e.as_array())
                .and_then(|arr| arr.iter().find(|ep| ep.get("entryPointType").and_then(|t| t.as_str()) == Some("video")).or_else(|| arr.first()).and_then(|ep| ep.get("uri").and_then(|u| u.as_str())))
                .unwrap_or("");
            let hangout = item.get("hangoutLink").and_then(|x| x.as_str()).unwrap_or("");
            let conf = if !conf_entry.is_empty() { conf_entry } else { hangout };
            let html_link = item.get("htmlLink").and_then(|x| x.as_str()).unwrap_or("");
            let meeting_url = ics::extract_meeting_url(conf, html_link, &place, &description);

            page.events.push(Event { title, place, start, end, all_day, uid: id, source_id: source_id.to_string(), description, meeting_url });
        }
    }
    Ok(page)
}

pub fn build_google_event_body(title: &str, start_utc: i64, end_utc: i64, all_day: bool) -> String {
    let val = if all_day {
        serde_json::json!({
            "summary": title,
            "start": { "date": format_date_ymd(start_utc) },
            "end": { "date": format_date_ymd(end_utc.max(start_utc + DAY)) },
        })
    } else {
        serde_json::json!({
            "summary": title,
            "start": { "dateTime": format_rfc3339_utc(start_utc) },
            "end": { "dateTime": format_rfc3339_utc(end_utc.max(start_utc + 1800)) },
        })
    };
    val.to_string()
}

// ── Microsoft Graph Calendar API ──────────────────────────────────────────────

pub fn parse_outlook_events(json: &str, source_id: &str, to_local: &dyn Fn(i64) -> i64) -> Result<ProviderPage, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("Invalid Outlook Graph JSON: {e}"))?;
    let mut page = ProviderPage {
        next_sync_token: v.get("@odata.deltaLink").and_then(|x| x.as_str()).map(String::from),
        next_page_token: v.get("@odata.nextLink").and_then(|x| x.as_str()).map(String::from),
        ..Default::default()
    };
    if let Some(items) = v.get("value").and_then(|x| x.as_array()) {
        for item in items {
            let id = item.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if item.get("@removed").is_some() || item.get("isCancelled").and_then(|x| x.as_bool()) == Some(true) {
                if !id.is_empty() {
                    page.removed_uids.push(id);
                }
                continue;
            }
            let is_all_day = item.get("isAllDay").and_then(|x| x.as_bool()).unwrap_or(false);
            let start_dt = item.get("start").and_then(|o| o.get("dateTime")).and_then(|x| x.as_str());
            let Some((start, parsed_all_day)) = start_dt.and_then(|s| parse_iso_datetime(s, !is_all_day, to_local)) else {
                continue;
            };
            let all_day = is_all_day || parsed_all_day;
            let end_dt = item.get("end").and_then(|o| o.get("dateTime")).and_then(|x| x.as_str());
            let end = end_dt.and_then(|s| parse_iso_datetime(s, !is_all_day, to_local)).map_or(start + if all_day { DAY } else { 0 }, |x| x.0).max(start);

            let title = item.get("subject").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            let place = item.get("location").and_then(|l| l.get("displayName")).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            let body_preview = item.get("bodyPreview").and_then(|x| x.as_str()).unwrap_or("").trim();
            let body_content = item.get("body").and_then(|b| b.get("content")).and_then(|x| x.as_str()).unwrap_or("");
            let description = if !body_preview.is_empty() { body_preview.to_string() } else { body_content.trim().to_string() };

            let join_url = item.get("onlineMeeting").and_then(|m| m.get("joinUrl")).and_then(|x| x.as_str()).or_else(|| item.get("onlineMeetingUrl").and_then(|x| x.as_str())).unwrap_or("");
            let meeting_url = ics::extract_meeting_url(join_url, "", &place, if !body_content.is_empty() { body_content } else { body_preview });

            page.events.push(Event { title, place, start, end, all_day, uid: id, source_id: source_id.to_string(), description, meeting_url });
        }
    }
    Ok(page)
}

pub fn build_outlook_event_body(title: &str, start_utc: i64, end_utc: i64, all_day: bool) -> String {
    let end_u = if all_day { end_utc.max(start_utc + DAY) } else { end_utc.max(start_utc + 1800) };
    let val = serde_json::json!({
        "subject": title,
        "isAllDay": all_day,
        "start": { "dateTime": format_rfc3339_utc(start_utc), "timeZone": "UTC" },
        "end": { "dateTime": format_rfc3339_utc(end_u), "timeZone": "UTC" },
    });
    val.to_string()
}

// ── CalDAV XML & iCalendar ────────────────────────────────────────────────────

pub fn caldav_propfind_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop>
    <d:getetag/>
    <d:sync-token/>
    <d:displayname/>
  </d:prop>
</d:propfind>"#
}

pub fn caldav_calendar_query_xml(start_utc: i64, end_utc: i64) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data/>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="VEVENT">
        <c:time-range start="{}" end="{}"/>
      </c:comp-filter>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#,
        format_ics_utc(start_utc),
        format_ics_utc(end_utc),
    )
}

pub fn caldav_sync_collection_xml(sync_token: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<d:sync-collection xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:sync-token>{}</d:sync-token>
  <d:sync-level>1</d:sync-level>
  <d:prop>
    <d:getetag/>
    <c:calendar-data/>
  </d:prop>
</d:sync-collection>"#,
        xml_escape(sync_token),
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#13;", "\r").replace("&#10;", "\n").replace("&amp;", "&")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CalDavResource {
    pub href: String,
    pub etag: String,
    pub calendar_data: String,
    pub deleted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CalDavMultiStatus {
    pub sync_token: Option<String>,
    pub display_name: Option<String>,
    pub resources: Vec<CalDavResource>,
}

/// Finds the inner text of the first XML element whose local name matches `local_name` (ignoring namespace prefix).
fn xml_tag_text<'a>(xml: &'a str, local_name: &str) -> Option<&'a str> {
    let lower = xml.to_ascii_lowercase();
    let target = local_name.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(lt) = lower[pos..].find('<') {
        let start = pos + lt;
        let rest = &lower[start + 1..];
        let Some(gt_rel) = rest.find('>') else { break };
        let open_tag = &rest[..gt_rel];
        if !open_tag.starts_with('/') && !open_tag.starts_with('!') && !open_tag.starts_with('?') && !open_tag.ends_with('/') {
            let tag_name = open_tag.split_whitespace().next().unwrap_or("");
            let local = tag_name.rsplit(':').next().unwrap_or(tag_name);
            if local == target {
                let body_start = start + 1 + gt_rel + 1;
                let close_pat = format!("</{tag_name}>");
                if let Some(end_rel) = lower[body_start..].find(&close_pat) {
                    return Some(&xml[body_start..body_start + end_rel]);
                }
            }
        }
        pos = start + 1 + gt_rel + 1;
    }
    None
}

/// Splits `<*:response>...</*:response>` blocks from a WebDAV multistatus XML document.
fn xml_response_blocks(xml: &str) -> Vec<&str> {
    let lower = xml.to_ascii_lowercase();
    let mut blocks = Vec::new();
    let mut pos = 0;
    while let Some(lt) = lower[pos..].find('<') {
        let start = pos + lt;
        let rest = &lower[start + 1..];
        let Some(gt_rel) = rest.find('>') else { break };
        let open_tag = &rest[..gt_rel];
        if !open_tag.starts_with('/') && !open_tag.starts_with('!') && !open_tag.starts_with('?') {
            let tag_name = open_tag.split_whitespace().next().unwrap_or("");
            let local = tag_name.rsplit(':').next().unwrap_or(tag_name);
            if local == "response" {
                let body_start = start + 1 + gt_rel + 1;
                let close_pat = format!("</{tag_name}>");
                if let Some(end_rel) = lower[body_start..].find(&close_pat) {
                    blocks.push(&xml[body_start..body_start + end_rel]);
                    pos = body_start + end_rel + close_pat.len();
                    continue;
                }
            }
        }
        pos = start + 1 + gt_rel + 1;
    }
    blocks
}

pub fn parse_caldav_multistatus(xml: &str) -> CalDavMultiStatus {
    let mut out = CalDavMultiStatus {
        sync_token: xml_tag_text(xml, "sync-token").map(|s| xml_unescape(s.trim())).filter(|s| !s.is_empty()),
        display_name: xml_tag_text(xml, "displayname").map(|s| xml_unescape(s.trim())).filter(|s| !s.is_empty()),
        resources: Vec::new(),
    };
    for block in xml_response_blocks(xml) {
        let href = xml_tag_text(block, "href").map(|s| xml_unescape(s.trim())).unwrap_or_default();
        if href.is_empty() {
            continue;
        }
        let etag = xml_tag_text(block, "getetag").map(|s| xml_unescape(s.trim())).unwrap_or_default();
        let cal_data = xml_tag_text(block, "calendar-data").map(|s| xml_unescape(s.trim())).unwrap_or_default();
        let status = xml_tag_text(block, "status").unwrap_or("");
        let deleted = status.contains(" 404 ") || status.contains(" 410 ");
        out.resources.push(CalDavResource { href, etag, calendar_data: cal_data, deleted });
    }
    out
}

fn ics_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n")
}

/// Builds a valid RFC 5545 `VCALENDAR` containing a single `VEVENT` for CalDAV `PUT`.
pub fn build_vevent_ics(uid: &str, title: &str, start_utc: i64, end_utc: i64, all_day: bool) -> String {
    let dtstamp = format_ics_utc(start_utc);
    let (dtstart, dtend) = if all_day {
        let d0 = Date::of(start_utc);
        let d1 = Date::of(end_utc.max(start_utc + DAY));
        (format!("DTSTART;VALUE=DATE:{:04}{:02}{:02}", d0.y, d0.m, d0.d), format!("DTEND;VALUE=DATE:{:04}{:02}{:02}", d1.y, d1.m, d1.d))
    } else {
        (format!("DTSTART:{}", format_ics_utc(start_utc)), format!("DTEND:{}", format_ics_utc(end_utc.max(start_utc + 1800))))
    };
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Windows Soul//Calendar Sync//EN\r\nBEGIN:VEVENT\r\nUID:{}\r\nDTSTAMP:{}\r\n{}\r\n{}\r\nSUMMARY:{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        uid,
        dtstamp,
        dtstart,
        dtend,
        ics_escape(title),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_matches_rfc7636_vector() {
        // RFC 7636 Appendix B test vector:
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(pkce_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn oauth_callback_parses_code_state_and_errors() {
        let req = "GET /callback?code=abc%2F123&state=xyz+9 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        assert_eq!(parse_oauth_callback(req), Ok(("abc/123".into(), "xyz 9".into())));
        let err = "GET /callback?error=access_denied&error_description=User+cancelled HTTP/1.1\r\n";
        assert_eq!(parse_oauth_callback(err), Err("access_denied: User cancelled".into()));
    }

    #[test]
    fn google_events_parse_conference_and_cancellations() {
        let json = r#"{
            "nextSyncToken": "tok-123",
            "items": [
                {
                    "id": "ev-1",
                    "summary": "Design Review",
                    "location": "Room A",
                    "description": "Weekly sync",
                    "start": { "dateTime": "2026-12-24T14:00:00Z" },
                    "end": { "dateTime": "2026-12-24T15:00:00Z" },
                    "conferenceData": {
                        "entryPoints": [
                            { "entryPointType": "video", "uri": "https://meet.google.com/abc-defg-hij" }
                        ]
                    }
                },
                {
                    "id": "ev-2",
                    "status": "cancelled"
                }
            ]
        }"#;
        let page = parse_google_events(json, "acct-g", &|u| u + 3600).unwrap();
        assert_eq!(page.next_sync_token.as_deref(), Some("tok-123"));
        assert_eq!(page.removed_uids, vec!["ev-2"]);
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].title, "Design Review");
        assert_eq!(page.events[0].source_id, "acct-g");
        assert_eq!(page.events[0].meeting_url.as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(crate::date::clock(crate::date::minutes(page.events[0].start), true), "15:00");
    }

    #[test]
    fn outlook_events_parse_delta_and_teams_join_url() {
        let json = r#"{
            "@odata.deltaLink": "https://graph.microsoft.com/v1.0/me/calendarView/delta?$deltatoken=xyz",
            "value": [
                {
                    "id": "ms-1",
                    "subject": "Sprint Planning",
                    "isAllDay": false,
                    "start": { "dateTime": "2026-12-24T16:00:00.0000000", "timeZone": "UTC" },
                    "end": { "dateTime": "2026-12-24T17:00:00.0000000", "timeZone": "UTC" },
                    "location": { "displayName": "Microsoft Teams" },
                    "onlineMeeting": { "joinUrl": "https://teams.microsoft.com/l/meetup-join/19%3ameeting" },
                    "bodyPreview": "Bring estimates"
                },
                {
                    "id": "ms-old",
                    "@removed": { "reason": "deleted" }
                }
            ]
        }"#;
        let page = parse_outlook_events(json, "acct-ms", &|u| u).unwrap();
        assert!(page.next_sync_token.as_deref().unwrap().contains("deltatoken=xyz"));
        assert_eq!(page.removed_uids, vec!["ms-old"]);
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].meeting_url.as_deref(), Some("https://teams.microsoft.com/l/meetup-join/19%3ameeting"));
        assert_eq!(crate::date::clock(crate::date::minutes(page.events[0].start), true), "16:00");
    }

    #[test]
    fn caldav_multistatus_and_vevent_round_trip() {
        let ics = build_vevent_ics("u-42", "Lunch, team", Date::new(2026, 12, 24).at(12 * 60), Date::new(2026, 12, 24).at(13 * 60), false);
        let xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:sync-token>http://example.com/ns/sync/99</D:sync-token>
  <D:response>
    <D:href>/cal/u-42.ics</D:href>
    <D:propstat>
      <D:prop>
        <D:getetag>"etag-1"</D:getetag>
        <C:calendar-data>{ics}</C:calendar-data>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
  <D:response>
    <D:href>/cal/deleted.ics</D:href>
    <D:status>HTTP/1.1 404 Not Found</D:status>
  </D:response>
</D:multistatus>"#
        );
        let ms = parse_caldav_multistatus(&xml);
        assert_eq!(ms.sync_token.as_deref(), Some("http://example.com/ns/sync/99"));
        assert_eq!(ms.resources.len(), 2);
        assert_eq!(ms.resources[0].etag, "\"etag-1\"");
        assert!(!ms.resources[0].deleted);
        assert!(ms.resources[1].deleted);
        let parsed = ics::events(&ms.resources[0].calendar_data, Date::new(2026, 12, 24), Date::new(2026, 12, 25), &|u| u);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].uid, "u-42");
        assert_eq!(parsed[0].title, "Lunch, team");
    }

    #[test]
    fn offline_sync_queue_cancels_unsent_create_on_delete() {
        let mut q = SyncQueue::default();
        q.enqueue_create("a1".into(), "uid-1".into(), "Call".into(), 1000, 2800, false);
        assert_eq!(q.ops.len(), 1);
        q.enqueue_delete("a1".into(), "uid-1".into());
        assert!(q.ops.is_empty());
        // Deleting an already-synced event enqueues a Delete op.
        q.enqueue_delete("a1".into(), "uid-2".into());
        assert_eq!(q.ops.len(), 1);
        assert!(matches!(&q.ops[0], PendingOp::Delete { account_id, uid } if account_id == "a1" && uid == "uid-2"));
    }
}
