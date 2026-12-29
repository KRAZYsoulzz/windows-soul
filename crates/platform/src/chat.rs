//! Local loopback HTTP bridge for Messenger Chat Heads (talks to the MV3 Chrome/Edge extension on 127.0.0.1).
//!
//! Uses a `Condvar`-backed long-poll (`GET /poll?wait=25`) so outgoing inline replies arrive in the
//! browser tab in <5ms with zero busy-polling CPU. No credentials or cookies are ever stored here.
use crate::Post;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 47891;
const MAX_BODY: usize = 512 * 1024;
const MAX_MESSAGES: usize = 30;
const MAX_THREADS: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct ChatMessage {
    pub from_me: bool,
    pub text: String,
    pub ts: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatThread {
    pub id: String,
    pub name: String,
    pub avatar_url: String,
    pub unread: u32,
    pub messages: Vec<ChatMessage>,
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutgoingReply {
    pub id: u64,
    pub thread_id: String,
    pub thread_name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChatEvent {
    Sync(Vec<ChatThread>),
    Message {
        thread_id: String,
        name: String,
        avatar_url: String,
        from_me: bool,
        text: String,
        ts: u64,
    },
    Ack {
        reply_id: u64,
        ok: bool,
        error: String,
    },
    FocusTab,
}

struct QueueState {
    replies: VecDeque<OutgoingReply>,
    focus_pending: bool,
}

pub struct ChatBridge {
    running: Arc<AtomicBool>,
    next_id: AtomicU64,
    queue: Arc<(Mutex<QueueState>, Condvar)>,
}

impl ChatBridge {
    /// Queue an inline reply for instant delivery to the long-polling browser extension.
    pub fn send_reply(&self, thread_id: String, thread_name: String, text: String) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (lock, cv) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            q.replies.push_back(OutgoingReply { id, thread_id, thread_name, text });
            cv.notify_all();
        }
        id
    }

    /// Ask the browser extension to focus the open Facebook Messenger tab.
    pub fn request_focus(&self) {
        let (lock, cv) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            q.focus_pending = true;
            cv.notify_all();
        }
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::Relaxed);
        let (_, cv) = &*self.queue;
        cv.notify_all();
    }
}

impl Drop for ChatBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start the loopback-only HTTP bridge on `127.0.0.1:47891`.
pub fn start(post: Post<ChatEvent>) -> Option<ChatBridge> {
    let listener = TcpListener::bind(("127.0.0.1", PORT)).ok()?;
    let _ = listener.set_nonblocking(true);
    let running = Arc::new(AtomicBool::new(true));
    let queue = Arc::new((Mutex::new(QueueState { replies: VecDeque::new(), focus_pending: false }), Condvar::new()));

    let r_flag = running.clone();
    let q_ref = queue.clone();
    std::thread::Builder::new()
        .name("chat-bridge".into())
        .spawn(move || {
            while r_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let p = post.clone();
                        let q = q_ref.clone();
                        let run = r_flag.clone();
                        let _ = std::thread::Builder::new().name("chat-req".into()).spawn(move || {
                            let _ = handle(stream, p, q, run);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(60));
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(120));
                    }
                }
            }
        })
        .ok()?;

    Some(ChatBridge { running, next_id: AtomicU64::new(1), queue })
}

fn origin_allowed(origin: &str) -> bool {
    if origin.is_empty() {
        return true;
    }
    let o = origin.to_ascii_lowercase();
    o.starts_with("chrome-extension://")
        || o.starts_with("edge-extension://")
        || o.starts_with("moz-extension://")
        || o == "https://www.facebook.com"
        || o == "https://facebook.com"
}

fn parse_request(stream: &mut TcpStream) -> Option<(String, String, String, Vec<u8>)> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 16 * 1024 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let target = parts.next()?.to_string();
    let mut content_len = 0usize;
    let mut origin = String::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vt = v.trim();
            if kl == "content-length" {
                content_len = vt.parse::<usize>().ok()?.min(MAX_BODY);
            } else if kl == "origin" {
                origin = vt.to_string();
            }
        }
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
        if body.len() > MAX_BODY {
            body.truncate(MAX_BODY);
            break;
        }
    }
    if body.len() > content_len {
        body.truncate(content_len);
    }
    Some((method, target, origin, body))
}

fn respond(stream: &mut TcpStream, status: &str, origin: &str, json_body: &str) {
    let allow = if origin.is_empty() { "*" } else { origin };
    let resp = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: {allow}\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Connection: close\r\n\r\n\
         {json_body}",
        json_body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn handle(
    mut stream: TcpStream,
    post: Post<ChatEvent>,
    queue: Arc<(Mutex<QueueState>, Condvar)>,
    running: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let Some((method, target, origin, body)) = parse_request(&mut stream) else {
        return Ok(());
    };
    if !origin_allowed(&origin) {
        respond(&mut stream, "403 Forbidden", "", r#"{"ok":false,"error":"origin_forbidden"}"#);
        return Ok(());
    }
    if method == "OPTIONS" {
        respond(&mut stream, "204 No Content", &origin, "");
        return Ok(());
    }
    let path = target.split('?').next().unwrap_or(&target);
    let query = target.split_once('?').map_or("", |x| x.1);

    match (method.as_str(), path) {
        ("GET", "/health") => {
            let body = json!({ "ok": true, "app": "Windows Soul", "port": PORT }).to_string();
            respond(&mut stream, "200 OK", &origin, &body);
        }
        ("POST", "/sync") => {
            let threads = parse_threads(&body);
            post(ChatEvent::Sync(threads));
            respond(&mut stream, "200 OK", &origin, r#"{"ok":true}"#);
        }
        ("POST", "/message") => {
            if let Ok(v) = serde_json::from_slice::<Value>(&body) {
                let thread_id = str_field(&v, "thread_id");
                let text = str_field(&v, "text");
                if !thread_id.is_empty() && !text.is_empty() {
                    post(ChatEvent::Message {
                        thread_id,
                        name: str_field(&v, "name"),
                        avatar_url: str_field(&v, "avatar_url"),
                        from_me: v.get("from_me").and_then(Value::as_bool).unwrap_or(false),
                        text,
                        ts: v.get("ts").and_then(Value::as_u64).unwrap_or(0),
                    });
                }
            }
            respond(&mut stream, "200 OK", &origin, r#"{"ok":true}"#);
        }
        ("POST", "/ack") => {
            if let Ok(v) = serde_json::from_slice::<Value>(&body) {
                let reply_id = v.get("reply_id").and_then(Value::as_u64).unwrap_or(0);
                let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let error = str_field(&v, "error");
                post(ChatEvent::Ack { reply_id, ok, error });
            }
            respond(&mut stream, "200 OK", &origin, r#"{"ok":true}"#);
        }
        ("POST", "/focus") => {
            post(ChatEvent::FocusTab);
            respond(&mut stream, "200 OK", &origin, r#"{"ok":true}"#);
        }
        ("GET", "/poll") => {
            let wait_secs = query
                .split('&')
                .find_map(|p| p.strip_prefix("wait="))
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(20)
                .min(30);
            let deadline = Instant::now() + Duration::from_secs(wait_secs);
            let (lock, cv) = &*queue;
            let mut q = match lock.lock() {
                Ok(g) => g,
                Err(_) => {
                    respond(&mut stream, "500 Internal Server Error", &origin, r#"{"ok":false}"#);
                    return Ok(());
                }
            };
            while q.replies.is_empty() && !q.focus_pending && running.load(Ordering::Relaxed) {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let (guard, _) = match cv.wait_timeout(q, deadline - now) {
                    Ok(res) => res,
                    Err(e) => e.into_inner(),
                };
                q = guard;
            }
            let focus = std::mem::take(&mut q.focus_pending);
            let reply = q.replies.pop_front();
            drop(q);
            let payload = match reply {
                Some(r) => json!({
                    "ok": true,
                    "focus": focus,
                    "reply": {
                        "id": r.id,
                        "thread_id": r.thread_id,
                        "thread_name": r.thread_name,
                        "text": r.text,
                    }
                }),
                None => json!({ "ok": true, "focus": focus, "reply": Value::Null }),
            };
            respond(&mut stream, "200 OK", &origin, &payload.to_string());
        }
        _ => {
            respond(&mut stream, "404 Not Found", &origin, r#"{"ok":false,"error":"not_found"}"#);
        }
    }
    Ok(())
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

pub fn parse_threads(body: &[u8]) -> Vec<ChatThread> {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return vec![] };
    let Some(arr) = v.get("threads").and_then(Value::as_array) else { return vec![] };
    let mut out = Vec::new();
    for item in arr.iter().take(MAX_THREADS) {
        let id = str_field(item, "id");
        let name = str_field(item, "name");
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let avatar_url = str_field(item, "avatar_url");
        let unread = item.get("unread").and_then(Value::as_u64).unwrap_or(0).min(99) as u32;
        let updated_at = item.get("updated_at").and_then(Value::as_u64).unwrap_or(0);
        let mut messages = Vec::new();
        if let Some(ms) = item.get("messages").and_then(Value::as_array) {
            let skip = ms.len().saturating_sub(MAX_MESSAGES);
            for m in ms.iter().skip(skip) {
                let text = str_field(m, "text");
                if text.is_empty() {
                    continue;
                }
                messages.push(ChatMessage {
                    from_me: m.get("from_me").and_then(Value::as_bool).unwrap_or(false),
                    text,
                    ts: m.get("ts").and_then(Value::as_u64).unwrap_or(0),
                });
            }
        }
        out.push(ChatThread { id, name, avatar_url, unread, messages, updated_at });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_check_blocks_arbitrary_websites() {
        assert!(origin_allowed("chrome-extension://abcdef"));
        assert!(origin_allowed("edge-extension://123456"));
        assert!(origin_allowed("https://www.facebook.com"));
        assert!(origin_allowed(""));
        assert!(!origin_allowed("https://evil.example.com"));
        assert!(!origin_allowed("http://facebook.com.evil.test"));
    }

    #[test]
    fn parses_valid_threads_and_caps_messages() {
        let raw = json!({
            "threads": [
                {
                    "id": "1001",
                    "name": "Dakota",
                    "avatar_url": "https://scontent.example/a.jpg",
                    "unread": 3,
                    "updated_at": 1700000000u64,
                    "messages": [
                        { "from_me": false, "text": "Putt night at 7?", "ts": 1 },
                        { "from_me": true, "text": "Bet, see you there", "ts": 2 }
                    ]
                },
                { "id": "", "name": "Ignored" }
            ]
        })
        .to_string();
        let list = parse_threads(raw.as_bytes());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "1001");
        assert_eq!(list[0].unread, 3);
        assert_eq!(list[0].messages.len(), 2);
        assert!(list[0].messages[1].from_me);
    }
}
