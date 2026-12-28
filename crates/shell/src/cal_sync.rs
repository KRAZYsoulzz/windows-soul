//! Native two-way calendar sync for Google Calendar, Microsoft Outlook (Graph), and CalDAV,
//! with OAuth 2.0 PKCE loopback sign-in, Windows DPAPI secret encryption, incremental sync,
//! and an offline write-back retry queue.
use soul_core::cal::{
    self, build_google_event_body, build_google_events_url, build_oauth_refresh_form, build_oauth_token_exchange_form, build_outlook_event_body, build_vevent_ics, caldav_calendar_query_xml,
    caldav_propfind_xml, caldav_sync_collection_xml, google_authorize_url, merge_provider_events, outlook_authorize_url, parse_caldav_multistatus, parse_created_event_id, parse_google_events,
    parse_oauth_callback, parse_outlook_events, pkce_challenge, url_encode, CalendarAccount, CalendarSyncStore, PendingOp, ProviderKind, StoredCalendarAccount as StoredAccount, SyncQueue,
};
use soul_core::date::{Date, DAY};
use soul_core::ics::{self, Event};
use soul_platform as os;
use soul_platform::util::{data_dir, local_now, local_to_utc, now, random_bytes, to_local};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const OUTLOOK_TOKEN_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";

/// Process-wide lock serializing calendar credential, cache, and queue file mutations.
static SYNC_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
fn sync_lock() -> &'static Mutex<()> {
    SYNC_LOCK.get_or_init(|| Mutex::new(()))
}

/// Process-wide in-memory OAuth access token cache: account_id -> (access_token, expires_at).
static ACCESS_TOKENS: OnceLock<Mutex<HashMap<String, (String, Instant)>>> = OnceLock::new();
fn token_cache() -> &'static Mutex<HashMap<String, (String, Instant)>> {
    ACCESS_TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn store_path() -> PathBuf {
    data_dir().join("calendar-sync.json")
}
fn cache_path() -> PathBuf {
    data_dir().join("calendars").join("synced-events.json")
}
fn queue_path() -> PathBuf {
    data_dir().join("calendars").join("pending-ops.json")
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn protect_str(plain: &str) -> Result<String, String> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    os::vault::protect_bytes(plain.as_bytes()).map(|b| hex_encode(&b)).ok_or_else(|| "Windows DPAPI encryption failed".to_string())
}

fn unprotect_str(enc: &str) -> String {
    if enc.is_empty() {
        return String::new();
    }
    hex_decode(enc).and_then(|b| os::vault::unprotect_bytes(&b)).and_then(|p| String::from_utf8(p).ok()).unwrap_or_default()
}

fn load_store() -> CalendarSyncStore {
    let Ok(raw) = std::fs::read_to_string(store_path()) else {
        return CalendarSyncStore::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_store(store: &CalendarSyncStore) -> Result<(), String> {
    let json = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
    soul_core::store::write_atomic(&store_path(), json.as_bytes()).map_err(|e| e.to_string())
}

fn load_event_cache() -> BTreeMap<String, Vec<Event>> {
    let Ok(raw) = std::fs::read_to_string(cache_path()) else {
        return BTreeMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_event_cache(cache: &BTreeMap<String, Vec<Event>>) {
    let _ = std::fs::create_dir_all(data_dir().join("calendars"));
    if let Ok(json) = serde_json::to_string(cache) {
        let _ = soul_core::store::write_atomic(&cache_path(), json.as_bytes());
    }
}

fn load_queue() -> SyncQueue {
    let Ok(raw) = std::fs::read_to_string(queue_path()) else {
        return SyncQueue::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_queue(q: &SyncQueue) {
    let _ = std::fs::create_dir_all(data_dir().join("calendars"));
    if let Ok(json) = serde_json::to_string_pretty(q) {
        let _ = soul_core::store::write_atomic(&queue_path(), json.as_bytes());
    }
}

fn random_token(n_bytes: usize) -> String {
    let mut buf = vec![0u8; n_bytes];
    if !random_bytes(&mut buf) {
        let mut seed = (now() as u64) ^ ((std::process::id() as u64) << 32) ^ 0x9E37_79B9_7F4A_7C15;
        for b in &mut buf {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = (seed & 0xff) as u8;
        }
    }
    cal::base64url_encode(&buf)
}

/// Public snapshot of connected accounts (no secrets) for UI startup.
pub fn load_public_state() -> (Vec<CalendarAccount>, Option<String>, usize) {
    let _g = sync_lock().lock().ok();
    let store = load_store();
    let q = load_queue();
    (store.accounts.into_iter().map(|a| a.meta).collect(), store.default_account_id, q.ops.len())
}

/// Generates a unique event UID for two-way creation.
pub fn generate_uid() -> String {
    format!("soul-{}-{}", now(), random_token(8))
}

/// Result of a background calendar sync cycle sent back to the UI thread.
#[derive(Clone, Debug, Default)]
pub struct SyncResult {
    pub events: Vec<Event>,
    pub accounts: Vec<CalendarAccount>,
    pub default_id: Option<String>,
    pub pending: usize,
    /// `(account_id, local_uid)` pairs whose queued `Create` succeeded in this cycle.
    pub completed_creates: Vec<(String, String)>,
    /// `(account_id, local_uid)` pairs whose `Create` is still pending in the offline queue.
    pub pending_creates: Vec<(String, String)>,
}

/// Starts an OAuth 2.0 PKCE loopback sign-in flow for Google Calendar or Microsoft Outlook.
pub fn connect_oauth(provider: ProviderKind, client_id_input: &str, client_secret_input: &str) -> Result<CalendarAccount, String> {
    let env_key = match provider {
        ProviderKind::Google => "SOUL_GOOGLE_CLIENT_ID",
        ProviderKind::Outlook => "SOUL_OUTLOOK_CLIENT_ID",
        ProviderKind::CalDav => return Err("Use CalDAV form for CalDAV accounts".into()),
    };
    let client_id = {
        let trimmed = client_id_input.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            std::env::var(env_key).unwrap_or_default().trim().to_string()
        }
    };
    if client_id.is_empty() {
        return Err(format!("Enter your {} OAuth Client ID first (or set {env_key})", provider.display_name()));
    }
    let client_secret = if provider == ProviderKind::Google {
        let trimmed = client_secret_input.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            std::env::var("SOUL_GOOGLE_CLIENT_SECRET").unwrap_or_default().trim().to_string()
        }
    } else {
        String::new()
    };
    if provider == ProviderKind::Google && client_secret.is_empty() {
        return Err("Enter your Google Calendar OAuth Client Secret first (or set SOUL_GOOGLE_CLIENT_SECRET)".into());
    }

    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Could not bind localhost OAuth callback: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let _ = listener.set_nonblocking(true);

    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let verifier = random_token(32);
    let state = random_token(16);
    let challenge = pkce_challenge(&verifier);

    let auth_url = match provider {
        ProviderKind::Google => google_authorize_url(&client_id, &redirect_uri, &state, &challenge),
        ProviderKind::Outlook => outlook_authorize_url(&client_id, &redirect_uri, &state, &challenge),
        ProviderKind::CalDav => unreachable!(),
    };
    os::util::open(&auth_url);

    // Wait up to 180 seconds for the browser loopback redirect.
    let deadline = Instant::now() + Duration::from_secs(180);
    let (code, returned_state) = loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let parsed = parse_oauth_callback(&req);
                let html = match &parsed {
                    Ok(_) => "<html><body style='font-family:Segoe UI,sans-serif;padding:32px'><h2>Connected to Windows Soul</h2><p>You can close this tab and return to Soul.</p></body></html>",
                    Err(_) => "<html><body style='font-family:Segoe UI,sans-serif;padding:32px'><h2>Sign-in cancelled</h2><p>You can close this tab.</p></body></html>",
                };
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", html.len(), html);
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
                break parsed?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err("Timed out waiting for browser sign-in".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(format!("OAuth callback listener failed: {e}")),
        }
    };

    if returned_state != state {
        return Err("OAuth state mismatch — sign-in rejected".into());
    }

    // Exchange authorization code + PKCE verifier (+ client_secret for Google Desktop OAuth) for tokens.
    let token_url = match provider {
        ProviderKind::Google => GOOGLE_TOKEN_URL,
        ProviderKind::Outlook => OUTLOOK_TOKEN_URL,
        ProviderKind::CalDav => unreachable!(),
    };
    let secret_opt = (!client_secret.is_empty()).then_some(client_secret.as_str());
    let form = build_oauth_token_exchange_form(provider, &client_id, secret_opt, &code, &redirect_uri, &verifier);
    let token_raw =
        os::web::request("POST", token_url, &[("Content-Type", "application/x-www-form-urlencoded")], Some(form.as_bytes())).map_err(|e| format!("Token exchange failed: {}", e.message()))?;
    let token_json: serde_json::Value = serde_json::from_str(&token_raw).map_err(|_| "Invalid OAuth token response".to_string())?;
    let access_token = token_json.get("access_token").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let refresh_token = token_json.get("refresh_token").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let expires_in = token_json.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3600);
    if access_token.is_empty() {
        return Err("OAuth provider did not return an access token".into());
    }

    let auth_hdr = format!("Bearer {access_token}");
    let (label, calendar_id) = match provider {
        ProviderKind::Google => {
            let info = os::web::request("GET", "https://www.googleapis.com/calendar/v3/calendars/primary", &[("Authorization", &auth_hdr)], None)
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
            let name = info.as_ref().and_then(|v| v.get("summary").or_else(|| v.get("id")).and_then(|x| x.as_str())).filter(|s| !s.is_empty()).unwrap_or("Google Calendar").to_string();
            (name, "primary".to_string())
        }
        ProviderKind::Outlook => {
            let info = os::web::request("GET", "https://graph.microsoft.com/v1.0/me", &[("Authorization", &auth_hdr)], None).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
            let name = info
                .as_ref()
                .and_then(|v| v.get("mail").or_else(|| v.get("userPrincipalName")).or_else(|| v.get("displayName")).and_then(|x| x.as_str()))
                .filter(|s| !s.is_empty())
                .unwrap_or("Outlook Calendar")
                .to_string();
            (name, "default".to_string())
        }
        ProviderKind::CalDav => unreachable!(),
    };

    let acct_id = format!(
        "{}-{}",
        match provider {
            ProviderKind::Google => "google",
            ProviderKind::Outlook => "outlook",
            ProviderKind::CalDav => "caldav",
        },
        random_token(6)
    );
    let meta = CalendarAccount { id: acct_id.clone(), provider, label, calendar_id, client_id, ..Default::default() };
    let stored = StoredAccount { meta: meta.clone(), refresh_token_dpapi: protect_str(&refresh_token)?, client_secret_dpapi: protect_str(&client_secret)?, password_dpapi: String::new() };

    if let Ok(mut tc) = token_cache().lock() {
        tc.insert(acct_id.clone(), (access_token, Instant::now() + Duration::from_secs(expires_in.saturating_sub(60))));
    }
    let _g = sync_lock().lock().map_err(|_| "Calendar sync lock poisoned".to_string())?;
    let mut store = load_store();
    store.accounts.push(stored);
    if store.default_account_id.is_none() {
        store.default_account_id = Some(acct_id);
    }
    save_store(&store)?;
    Ok(meta)
}

/// Connects and verifies a CalDAV calendar over HTTPS, encrypting the password with DPAPI.
pub fn connect_caldav(url: &str, username: &str, password: &str) -> Result<CalendarAccount, String> {
    let url = url.trim().trim_end_matches('/').to_string();
    let username = username.trim().to_string();
    if !url.starts_with("https://") {
        return Err("CalDAV server URL must start with https://".into());
    }
    if username.is_empty() || password.is_empty() {
        return Err("Enter both CalDAV username and password".into());
    }
    let basic = format!("Basic {}", cal::base64_encode(format!("{username}:{password}").as_bytes()));
    let resp = os::web::request("PROPFIND", &url, &[("Authorization", &basic), ("Depth", "0"), ("Content-Type", "application/xml; charset=utf-8")], Some(caldav_propfind_xml().as_bytes()))
        .map_err(|e| format!("CalDAV connection failed: {}", e.message()))?;
    let ms = parse_caldav_multistatus(&resp);
    let label = ms.display_name.unwrap_or_else(|| format!("CalDAV ({username})"));
    let acct_id = format!("caldav-{}", random_token(6));
    let meta = CalendarAccount { id: acct_id.clone(), provider: ProviderKind::CalDav, label, caldav_url: url, caldav_username: username, ..Default::default() };
    let stored = StoredAccount { meta: meta.clone(), refresh_token_dpapi: String::new(), client_secret_dpapi: String::new(), password_dpapi: protect_str(password)? };

    let _g = sync_lock().lock().map_err(|_| "Calendar sync lock poisoned".to_string())?;
    let mut store = load_store();
    store.accounts.push(stored);
    if store.default_account_id.is_none() {
        store.default_account_id = Some(acct_id);
    }
    save_store(&store)?;
    Ok(meta)
}

pub fn disconnect_account(account_id: &str) -> (Vec<CalendarAccount>, Option<String>, usize) {
    let _g = sync_lock().lock().ok();
    if let Ok(mut tc) = token_cache().lock() {
        tc.remove(account_id);
    }
    let mut store = load_store();
    store.accounts.retain(|a| a.meta.id != account_id);
    if store.default_account_id.as_deref() == Some(account_id) {
        store.default_account_id = store.accounts.first().map(|a| a.meta.id.clone());
    }
    let _ = save_store(&store);

    let mut cache = load_event_cache();
    cache.remove(account_id);
    save_event_cache(&cache);

    let mut q = load_queue();
    q.remove_account(account_id);
    save_queue(&q);

    (store.accounts.into_iter().map(|a| a.meta).collect(), store.default_account_id, q.ops.len())
}

pub fn set_default_account(account_id: &str) -> (Vec<CalendarAccount>, Option<String>, usize) {
    let _g = sync_lock().lock().ok();
    let mut store = load_store();
    if store.accounts.iter().any(|a| a.meta.id == account_id) {
        store.default_account_id = Some(account_id.to_string());
        let _ = save_store(&store);
    }
    let q = load_queue();
    (store.accounts.into_iter().map(|a| a.meta).collect(), store.default_account_id, q.ops.len())
}

pub fn enqueue_create(account_id: String, uid: String, title: String, start_local: i64, all_day: bool) -> usize {
    let _g = sync_lock().lock().ok();
    let start_utc = if all_day { start_local } else { local_to_utc(start_local) };
    let end_utc = if all_day { start_utc + DAY } else { start_utc + 1800 };
    let mut q = load_queue();
    q.enqueue_create(account_id, uid, title, start_utc, end_utc, all_day);
    save_queue(&q);
    q.ops.len()
}

pub fn enqueue_delete(account_id: String, uid: String) -> usize {
    let _g = sync_lock().lock().ok();
    let mut q = load_queue();
    q.enqueue_delete(account_id.clone(), uid.clone());
    save_queue(&q);
    // Also remove optimistically from the local cache.
    let mut cache = load_event_cache();
    if let Some(list) = cache.get_mut(&account_id) {
        list.retain(|e| e.uid != uid);
        save_event_cache(&cache);
    }
    q.ops.len()
}

// ── OAuth Token Refresh ───────────────────────────────────────────────────────

fn get_access_token(acct: &mut StoredAccount, force_refresh: bool) -> Result<String, String> {
    if !force_refresh {
        if let Ok(tc) = token_cache().lock() {
            if let Some((tok, exp)) = tc.get(&acct.meta.id) {
                if Instant::now() < *exp && !tok.is_empty() {
                    return Ok(tok.clone());
                }
            }
        }
    }
    let refresh = unprotect_str(&acct.refresh_token_dpapi);
    if refresh.is_empty() {
        return Err("Missing refresh token — please reconnect account".into());
    }
    let token_url = match acct.meta.provider {
        ProviderKind::Google => GOOGLE_TOKEN_URL,
        ProviderKind::Outlook => OUTLOOK_TOKEN_URL,
        ProviderKind::CalDav => return Err("CalDAV does not use OAuth".into()),
    };
    let client_secret = if acct.meta.provider == ProviderKind::Google {
        let dec = unprotect_str(&acct.client_secret_dpapi);
        if !dec.is_empty() {
            dec
        } else {
            std::env::var("SOUL_GOOGLE_CLIENT_SECRET").unwrap_or_default().trim().to_string()
        }
    } else {
        String::new()
    };
    let secret_opt = (!client_secret.is_empty()).then_some(client_secret.as_str());
    let form = build_oauth_refresh_form(acct.meta.provider, &acct.meta.client_id, secret_opt, &refresh);
    let raw = os::web::request("POST", token_url, &[("Content-Type", "application/x-www-form-urlencoded")], Some(form.as_bytes())).map_err(|e| format!("Token refresh failed: {}", e.message()))?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "Invalid token refresh response".to_string())?;
    let access = v.get("access_token").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let expires_in = v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3600);
    if access.is_empty() {
        return Err("Provider did not return an access token".into());
    }
    if let Some(new_ref) = v.get("refresh_token").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
        if let Ok(enc) = protect_str(new_ref) {
            acct.refresh_token_dpapi = enc;
        }
    }
    if let Ok(mut tc) = token_cache().lock() {
        tc.insert(acct.meta.id.clone(), (access.clone(), Instant::now() + Duration::from_secs(expires_in.saturating_sub(60))));
    }
    Ok(access)
}

fn caldav_auth_header(acct: &StoredAccount) -> Result<String, String> {
    let pass = unprotect_str(&acct.password_dpapi);
    if pass.is_empty() {
        return Err("Missing CalDAV password — please reconnect account".into());
    }
    Ok(format!("Basic {}", cal::base64_encode(format!("{}:{}", acct.meta.caldav_username, pass).as_bytes())))
}

// ── Provider Write-Back (Queue Flush) ─────────────────────────────────────────

fn execute_op(acct: &mut StoredAccount, op: &PendingOp) -> Result<Option<Event>, String> {
    match (acct.meta.provider, op) {
        (ProviderKind::Google, PendingOp::Create { account_id, uid, title, start_utc, end_utc, all_day }) => {
            let tok = get_access_token(acct, false)?;
            let cal_id = if acct.meta.calendar_id.is_empty() { "primary" } else { &acct.meta.calendar_id };
            let url = format!("https://www.googleapis.com/calendar/v3/calendars/{}/events", url_encode(cal_id));
            let body = build_google_event_body(title, *start_utc, *end_utc, *all_day);
            let auth = format!("Bearer {tok}");
            let resp = os::web::request("POST", &url, &[("Authorization", &auth), ("Content-Type", "application/json")], Some(body.as_bytes())).map_err(|e| e.message())?;
            let remote_id = parse_created_event_id(&resp).unwrap_or_else(|| uid.clone());
            Ok(Some(Event {
                title: title.clone(),
                place: String::new(),
                start: if *all_day { *start_utc } else { to_local(*start_utc) },
                end: if *all_day { *end_utc } else { to_local(*end_utc) },
                all_day: *all_day,
                uid: remote_id,
                source_id: account_id.clone(),
                description: String::new(),
                meeting_url: None,
            }))
        }
        (ProviderKind::Google, PendingOp::Delete { uid, .. }) => {
            let tok = get_access_token(acct, false)?;
            let cal_id = if acct.meta.calendar_id.is_empty() { "primary" } else { &acct.meta.calendar_id };
            let url = format!("https://www.googleapis.com/calendar/v3/calendars/{}/events/{}", url_encode(cal_id), url_encode(uid));
            let auth = format!("Bearer {tok}");
            match os::web::request("DELETE", &url, &[("Authorization", &auth)], None) {
                Ok(_) => Ok(None),
                Err(e) if os::web::missing(&e) || os::web::is_status(&e, 410) => Ok(None),
                Err(e) => Err(e.message()),
            }
        }
        (ProviderKind::Outlook, PendingOp::Create { account_id, uid, title, start_utc, end_utc, all_day }) => {
            let tok = get_access_token(acct, false)?;
            let body = build_outlook_event_body(title, *start_utc, *end_utc, *all_day);
            let auth = format!("Bearer {tok}");
            let resp = os::web::request("POST", "https://graph.microsoft.com/v1.0/me/events", &[("Authorization", &auth), ("Content-Type", "application/json")], Some(body.as_bytes()))
                .map_err(|e| e.message())?;
            let remote_id = parse_created_event_id(&resp).unwrap_or_else(|| uid.clone());
            Ok(Some(Event {
                title: title.clone(),
                place: String::new(),
                start: if *all_day { *start_utc } else { to_local(*start_utc) },
                end: if *all_day { *end_utc } else { to_local(*end_utc) },
                all_day: *all_day,
                uid: remote_id,
                source_id: account_id.clone(),
                description: String::new(),
                meeting_url: None,
            }))
        }
        (ProviderKind::Outlook, PendingOp::Delete { uid, .. }) => {
            let tok = get_access_token(acct, false)?;
            let url = format!("https://graph.microsoft.com/v1.0/me/events/{}", url_encode(uid));
            let auth = format!("Bearer {tok}");
            match os::web::request("DELETE", &url, &[("Authorization", &auth)], None) {
                Ok(_) => Ok(None),
                Err(e) if os::web::missing(&e) => Ok(None),
                Err(e) => Err(e.message()),
            }
        }
        (ProviderKind::CalDav, PendingOp::Create { account_id, uid, title, start_utc, end_utc, all_day }) => {
            let auth = caldav_auth_header(acct)?;
            let url = format!("{}/{}.ics", acct.meta.caldav_url.trim_end_matches('/'), url_encode(uid));
            let body = build_vevent_ics(uid, title, *start_utc, *end_utc, *all_day);
            os::web::request("PUT", &url, &[("Authorization", &auth), ("Content-Type", "text/calendar; charset=utf-8")], Some(body.as_bytes())).map_err(|e| e.message())?;
            Ok(Some(Event {
                title: title.clone(),
                place: String::new(),
                start: if *all_day { *start_utc } else { to_local(*start_utc) },
                end: if *all_day { *end_utc } else { to_local(*end_utc) },
                all_day: *all_day,
                uid: uid.clone(),
                source_id: account_id.clone(),
                description: String::new(),
                meeting_url: None,
            }))
        }
        (ProviderKind::CalDav, PendingOp::Delete { uid, .. }) => {
            let auth = caldav_auth_header(acct)?;
            let url = format!("{}/{}.ics", acct.meta.caldav_url.trim_end_matches('/'), url_encode(uid));
            match os::web::request("DELETE", &url, &[("Authorization", &auth)], None) {
                Ok(_) => Ok(None),
                Err(e) if os::web::missing(&e) => Ok(None),
                Err(e) => Err(e.message()),
            }
        }
    }
}

// ── Incremental Provider Sync ─────────────────────────────────────────────────

fn sync_google(acct: &mut StoredAccount, cached: &mut Vec<Event>, from: Date, to: Date) -> Result<(), String> {
    let mut tok = get_access_token(acct, false)?;
    let cal_id = if acct.meta.calendar_id.is_empty() { "primary".to_string() } else { acct.meta.calendar_id.clone() };
    let mut full_sync = acct.meta.sync_token.is_empty();
    let mut page_token: Option<String> = None;
    let mut refreshed_once = false;

    loop {
        let sync_tok = (!full_sync).then_some(acct.meta.sync_token.as_str());
        let url = build_google_events_url(&cal_id, sync_tok, page_token.as_deref());
        let auth = format!("Bearer {tok}");
        let raw = match os::web::request("GET", &url, &[("Authorization", &auth)], None) {
            Ok(s) => s,
            Err(e) if os::web::is_status(&e, 410) && !full_sync => {
                // Sync token expired: fall back to a clean full sync.
                acct.meta.sync_token.clear();
                cached.clear();
                full_sync = true;
                page_token = None;
                continue;
            }
            Err(e) if os::web::is_status(&e, 401) && !refreshed_once => {
                refreshed_once = true;
                tok = get_access_token(acct, true)?;
                continue;
            }
            Err(e) => return Err(e.message()),
        };
        if full_sync && page_token.is_none() {
            cached.clear();
        }
        let page = parse_google_events(&raw, &acct.meta.id, from, to, &to_local)?;
        merge_provider_events(cached, &page);
        if let Some(st) = page.next_sync_token {
            acct.meta.sync_token = st;
        }
        page_token = page.next_page_token;
        if page_token.is_none() {
            break;
        }
    }
    Ok(())
}

fn sync_outlook(acct: &mut StoredAccount, cached: &mut Vec<Event>, from_utc: i64, to_utc: i64) -> Result<(), String> {
    let mut tok = get_access_token(acct, false)?;
    let mut full_sync = acct.meta.sync_token.is_empty();
    let mut next_url = if full_sync {
        format!("https://graph.microsoft.com/v1.0/me/calendarView/delta?startDateTime={}&endDateTime={}", url_encode(&cal::format_rfc3339_utc(from_utc)), url_encode(&cal::format_rfc3339_utc(to_utc)),)
    } else {
        acct.meta.sync_token.clone()
    };
    let mut first_page = true;
    let mut refreshed_once = false;

    loop {
        let auth = format!("Bearer {tok}");
        let raw = match os::web::request("GET", &next_url, &[("Authorization", &auth), ("Prefer", "outlook.timezone=\"UTC\"")], None) {
            Ok(s) => s,
            Err(e) if os::web::is_status(&e, 410) && !full_sync => {
                acct.meta.sync_token.clear();
                cached.clear();
                full_sync = true;
                first_page = true;
                next_url = format!(
                    "https://graph.microsoft.com/v1.0/me/calendarView/delta?startDateTime={}&endDateTime={}",
                    url_encode(&cal::format_rfc3339_utc(from_utc)),
                    url_encode(&cal::format_rfc3339_utc(to_utc)),
                );
                continue;
            }
            Err(e) if os::web::is_status(&e, 401) && !refreshed_once => {
                refreshed_once = true;
                tok = get_access_token(acct, true)?;
                continue;
            }
            Err(e) => return Err(e.message()),
        };
        if full_sync && first_page {
            cached.clear();
        }
        first_page = false;
        let page = parse_outlook_events(&raw, &acct.meta.id, &to_local)?;
        merge_provider_events(cached, &page);
        if let Some(dl) = page.next_sync_token {
            acct.meta.sync_token = dl;
        }
        match page.next_page_token {
            Some(nl) if !nl.is_empty() => next_url = nl,
            _ => break,
        }
    }
    Ok(())
}

fn resolve_caldav_href(base_url: &str, href: &str) -> String {
    if href.starts_with("https://") {
        return href.to_string();
    }
    // Extract scheme://host[:port] from base_url.
    let origin = if let Some(after) = base_url.strip_prefix("https://") {
        let host = after.split('/').next().unwrap_or(after);
        format!("https://{host}")
    } else {
        base_url.trim_end_matches('/').to_string()
    };
    if href.starts_with('/') {
        format!("{origin}{href}")
    } else {
        format!("{}/{href}", base_url.trim_end_matches('/'))
    }
}

fn sync_caldav(acct: &mut StoredAccount, cached: &mut Vec<Event>, from: Date, to: Date) -> Result<(), String> {
    let auth = caldav_auth_header(acct)?;
    let base_url = acct.meta.caldav_url.trim_end_matches('/').to_string();
    let from_utc = from.days() * DAY;
    let to_utc = to.days() * DAY;

    // Prefer incremental RFC 6578 sync-collection when we have a sync_token; fall back to calendar-query REPORT.
    let (raw, incremental) = if !acct.meta.sync_token.is_empty() {
        let xml = caldav_sync_collection_xml(&acct.meta.sync_token);
        match os::web::request("REPORT", &base_url, &[("Authorization", &auth), ("Depth", "1"), ("Content-Type", "application/xml; charset=utf-8")], Some(xml.as_bytes())) {
            Ok(s) => (s, true),
            Err(_) => {
                acct.meta.sync_token.clear();
                let q = caldav_calendar_query_xml(from_utc, to_utc);
                let s = os::web::request("REPORT", &base_url, &[("Authorization", &auth), ("Depth", "1"), ("Content-Type", "application/xml; charset=utf-8")], Some(q.as_bytes()))
                    .map_err(|e| e.message())?;
                (s, false)
            }
        }
    } else {
        let q = caldav_calendar_query_xml(from_utc, to_utc);
        let s = os::web::request("REPORT", &base_url, &[("Authorization", &auth), ("Depth", "1"), ("Content-Type", "application/xml; charset=utf-8")], Some(q.as_bytes())).map_err(|e| e.message())?;
        (s, false)
    };

    let ms = parse_caldav_multistatus(&raw);
    if let Some(st) = ms.sync_token {
        acct.meta.sync_token = st;
    }

    if !incremental {
        let mut next_etags = BTreeMap::new();
        let mut fresh = Vec::new();
        for res in &ms.resources {
            if res.deleted {
                continue;
            }
            if !res.etag.is_empty() {
                next_etags.insert(res.href.clone(), res.etag.clone());
            }
            if !res.calendar_data.is_empty() {
                for mut ev in ics::events(&res.calendar_data, from, to, &to_local) {
                    ev.source_id = acct.meta.id.clone();
                    fresh.push(ev);
                }
            }
        }
        acct.meta.etags = next_etags;
        *cached = fresh;
    } else {
        for res in &ms.resources {
            if res.deleted {
                acct.meta.etags.remove(&res.href);
                let stem = res.href.rsplit('/').next().unwrap_or("").trim_end_matches(".ics");
                if !stem.is_empty() {
                    cached.retain(|e| e.uid != stem);
                }
                continue;
            }
            if !res.etag.is_empty() && acct.meta.etags.get(&res.href).is_some_and(|e| e == &res.etag) {
                continue;
            }
            let body = if !res.calendar_data.is_empty() {
                res.calendar_data.clone()
            } else {
                let item_url = resolve_caldav_href(&base_url, &res.href);
                os::web::request("GET", &item_url, &[("Authorization", &auth)], None).unwrap_or_default()
            };
            if !body.is_empty() {
                let parsed = ics::events(&body, from, to, &to_local);
                for mut ev in parsed {
                    ev.source_id = acct.meta.id.clone();
                    if !ev.uid.is_empty() {
                        cached.retain(|e| e.uid != ev.uid);
                    }
                    cached.push(ev);
                }
            }
            if !res.etag.is_empty() {
                acct.meta.etags.insert(res.href.clone(), res.etag.clone());
            }
        }
    }
    cached.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
    Ok(())
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Runs a full background sync cycle: flushes offline write queue, polls connected accounts
/// incrementally (falling back to cached events when offline), and refreshes legacy `.ics` URLs.
pub fn sync_all(legacy_urls: &[String]) -> SyncResult {
    let _g = sync_lock().lock().ok();
    let today = Date::of(local_now());
    let from = today.add(-60);
    let to = today.add(370);
    let from_utc = from.days() * DAY;
    let to_utc = to.days() * DAY;

    let mut store = load_store();
    let mut cache = load_event_cache();
    let mut queue = load_queue();

    // 1. Flush pending offline write-back operations.
    let mut completed_creates = Vec::new();
    if !queue.ops.is_empty() {
        let mut remaining = Vec::new();
        for op in queue.ops.drain(..) {
            if let Some(acct) = store.accounts.iter_mut().find(|a| a.meta.id == op.account_id()) {
                match execute_op(acct, &op) {
                    Ok(created) => {
                        if let PendingOp::Create { account_id, uid, .. } = &op {
                            completed_creates.push((account_id.clone(), uid.clone()));
                        }
                        if let Some(ev) = created {
                            let entry = cache.entry(ev.source_id.clone()).or_default();
                            if !ev.uid.is_empty() {
                                entry.retain(|e| e.uid != ev.uid);
                            }
                            entry.push(ev);
                        }
                    }
                    Err(_) => remaining.push(op),
                }
            }
        }
        queue.ops = remaining;
        save_queue(&queue);
    }
    let pending_creates: Vec<(String, String)> = queue
        .ops
        .iter()
        .filter_map(|op| match op {
            PendingOp::Create { account_id, uid, .. } => Some((account_id.clone(), uid.clone())),
            PendingOp::Delete { .. } => None,
        })
        .collect();

    // 2. Sync each connected account incrementally, falling back to cached events on offline/error.
    let mut all = Vec::new();
    let now_utc = now();
    for acct in &mut store.accounts {
        let entry = cache.entry(acct.meta.id.clone()).or_default();
        let res = match acct.meta.provider {
            ProviderKind::Google => sync_google(acct, entry, from, to),
            ProviderKind::Outlook => sync_outlook(acct, entry, from_utc, to_utc),
            ProviderKind::CalDav => sync_caldav(acct, entry, from, to),
        };
        match res {
            Ok(()) => {
                acct.meta.last_sync = now_utc;
                acct.meta.last_error.clear();
            }
            Err(e) => {
                // Keep cached events on offline/error; store sanitized message (never tokens/passwords).
                acct.meta.last_error = e;
            }
        }
        all.extend(entry.iter().cloned());
    }
    if !store.accounts.is_empty() {
        let _ = save_store(&store);
        save_event_cache(&cache);
    }

    // 3. Preserve existing legacy read-only .ics / webcal:// feeds.
    let dir = data_dir().join("calendars");
    let _ = std::fs::create_dir_all(&dir);
    for u in legacy_urls {
        let h = hash(u);
        let copy = dir.join(format!("{h:016x}.ics"));
        let text = match os::web::get(u) {
            Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                let _ = soul_core::store::write_atomic(&copy, t.as_bytes());
                t
            }
            _ => std::fs::read_to_string(&copy).unwrap_or_default(),
        };
        let src = format!("ics:{h:016x}");
        for mut ev in ics::events(&text, from, to, &to_local) {
            ev.source_id = src.clone();
            all.push(ev);
        }
    }

    all.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
    let public_accounts: Vec<CalendarAccount> = store.accounts.into_iter().map(|a| a.meta).collect();
    SyncResult { events: all, accounts: public_accounts, default_id: store.default_account_id, pending: queue.ops.len(), completed_creates, pending_creates }
}
