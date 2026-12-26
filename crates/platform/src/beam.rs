//! Soul Beam: Zero-app local Wi-Fi "AirDrop" (Phone <-> PC) using a tiny pure-Rust HTTP server + session PIN.
use crate::Post;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_UPLOAD_BYTES: u64 = 512 * 1024 * 1024;
const IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BeamReceived {
    pub name: String,
    pub path: Option<String>,
    pub text: Option<String>,
    pub size: u64,
    pub at: i64,
}

#[derive(Clone, Debug)]
pub enum BeamEvent {
    Started { url: String, token: String, port: u16 },
    Received(BeamReceived),
    Stopped(String),
}

#[derive(Clone, Default)]
pub struct SharedBeamData {
    /// Files currently parked in the PC Drop Shelf (path, name, size).
    pub shelf: Vec<(String, String, u64)>,
    /// Most recent PC clipboard text offered for 1-tap phone copy.
    pub clipboard_text: String,
}

pub struct BeamHandle {
    running: Arc<AtomicBool>,
    addr: String,
    pub shared: Arc<Mutex<SharedBeamData>>,
}

impl BeamHandle {
    pub fn stop(&self) {
        if self.running.swap(false, Ordering::SeqCst) {
            // Wake the blocking accept loop cleanly.
            let _ = TcpStream::connect(&self.addr);
        }
    }
}

impl Drop for BeamHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Detect the active LAN IPv4 address without sending any network packets.
pub fn lan_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("1.1.1.1:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    Some(ip.to_string())
}

fn random_token() -> String {
    const ALPH: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(42, |d| d.as_nanos() as u64) ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9);
    let mut x = seed | 1;
    (0..6)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ALPH[(x as usize) % ALPH.len()] as char
        })
        .collect()
}

pub fn start(initial: SharedBeamData, post: Post<BeamEvent>) -> Option<BeamHandle> {
    let ip = lan_ip().unwrap_or_else(|| "127.0.0.1".into());
    let listener = TcpListener::bind("0.0.0.0:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let _ = listener.set_nonblocking(false);
    let token = random_token();
    let url = format!("http://{ip}:{port}/?t={token}");
    let running = Arc::new(AtomicBool::new(true));
    let shared = Arc::new(Mutex::new(initial));

    let r_flag = running.clone();
    let s_ref = shared.clone();
    let tok = token.clone();
    let p_cb = post.clone();
    let url_send = url.clone();
    crate::util::thread("soul-beam", move || {
        p_cb(BeamEvent::Started { url: url_send, token: tok.clone(), port });
        let _ = listener.set_nonblocking(true);
        let mut last_hit = Instant::now();
        while r_flag.load(Ordering::SeqCst) {
            if last_hit.elapsed() > IDLE_TIMEOUT {
                r_flag.store(false, Ordering::SeqCst);
                p_cb(BeamEvent::Stopped("Timed out after 15m idle".into()));
                return;
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    if !r_flag.load(Ordering::SeqCst) {
                        break;
                    }
                    last_hit = Instant::now();
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(120)));
                    let tok2 = tok.clone();
                    let s2 = s_ref.clone();
                    let cb2 = p_cb.clone();
                    crate::util::thread("beam-req", move || handle_client(stream, &tok2, &s2, &cb2));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(80));
                }
                Err(_) => break,
            }
        }
        p_cb(BeamEvent::Stopped(String::new()));
    });

    Some(BeamHandle { running, addr: format!("127.0.0.1:{port}"), shared })
}

fn handle_client(mut stream: TcpStream, token: &str, shared: &Arc<Mutex<SharedBeamData>>, post: &Post<BeamEvent>) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let (method, target) = (parts[0], parts[1]);
    let mut content_len = 0u64;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let q_token = query_param(query, "t").unwrap_or_default();
    if q_token != token {
        send_resp(&mut stream, "403 Forbidden", "text/plain; charset=utf-8", b"Invalid or expired Soul Beam PIN");
        return;
    }

    match (method, path) {
        ("GET", "/") => {
            let html = page_html(token);
            send_resp(&mut stream, "200 OK", "text/html; charset=utf-8", html.as_bytes());
        }
        ("GET", "/shelf") => {
            let data = shared.lock().map(|g| g.clone()).unwrap_or_default();
            let shelf_json: Vec<serde_json::Value> = data.shelf.iter().enumerate().map(|(i, (_, name, size))| serde_json::json!({ "idx": i, "name": name, "size": size })).collect();
            let body = serde_json::json!({ "shelf": shelf_json, "clipboard": data.clipboard_text }).to_string();
            send_resp(&mut stream, "200 OK", "application/json; charset=utf-8", body.as_bytes());
        }
        ("GET", p) if p.starts_with("/file/") => {
            let idx = p.trim_start_matches("/file/").parse::<usize>().ok();
            let entry = idx.and_then(|i| shared.lock().ok()?.shelf.get(i).cloned());
            if let Some((fpath, fname, _)) = entry {
                if let Ok(mut file) = std::fs::File::open(&fpath) {
                    if let Ok(meta) = file.metadata() {
                        if meta.is_file() {
                            let safe = sanitize_filename(&fname);
                            let hdr = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"{safe}\"\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                                meta.len()
                            );
                            if stream.write_all(hdr.as_bytes()).is_ok() {
                                let _ = std::io::copy(&mut file, &mut stream);
                            }
                            return;
                        }
                    }
                }
            }
            send_resp(&mut stream, "404 Not Found", "text/plain", b"File not found");
        }
        ("POST", "/upload") => {
            if content_len == 0 || content_len > MAX_UPLOAD_BYTES {
                send_resp(&mut stream, "413 Payload Too Large", "text/plain", b"File must be 1 B - 512 MB");
                return;
            }
            let raw_name = query_param(query, "name").unwrap_or_else(|| "beam-file.bin".into());
            let safe_name = sanitize_filename(&raw_name);
            let dest = unique_beam_path(&safe_name);
            if let Some(parent) = dest.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let Ok(mut out) = std::fs::File::create(&dest) else {
                send_resp(&mut stream, "500 Internal Server Error", "text/plain", b"Failed to save file");
                return;
            };
            let copied = {
                let mut limited = (&mut reader).take(content_len);
                std::io::copy(&mut limited, &mut out)
            };
            drop(out);
            match copied {
                Ok(n) if n == content_len => {
                    let final_name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(safe_name);
                    let path_str = dest.to_string_lossy().into_owned();
                    post(BeamEvent::Received(BeamReceived { name: final_name, path: Some(path_str), text: None, size: n, at: crate::util::now() }));
                    send_resp(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#);
                }
                _ => {
                    let _ = std::fs::remove_file(&dest);
                    send_resp(&mut stream, "400 Bad Request", "text/plain", b"Incomplete upload");
                }
            }
        }
        ("POST", "/text") => {
            if content_len == 0 || content_len > 256 * 1024 {
                send_resp(&mut stream, "400 Bad Request", "text/plain", b"Empty or oversized text");
                return;
            }
            let mut body = vec![0u8; content_len as usize];
            if reader.read_exact(&mut body).is_err() {
                return;
            }
            let text = String::from_utf8_lossy(&body).trim().to_string();
            if text.is_empty() {
                send_resp(&mut stream, "400 Bad Request", "text/plain", b"Empty text");
                return;
            }
            let preview: String = text.chars().take(48).collect();
            post(BeamEvent::Received(BeamReceived { name: preview, path: None, text: Some(text.clone()), size: text.len() as u64, at: crate::util::now() }));
            send_resp(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#);
        }
        _ => send_resp(&mut stream, "404 Not Found", "text/plain", b"Not found"),
    }
}

fn send_resp(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let hdr = format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else { continue };
        if k == key {
            return Some(pct_decode(v));
        }
    }
    None
}

fn pct_decode(s: &str) -> String {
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
        } else if b[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_reserved_windows_name(stem: &str) -> bool {
    let up = stem.to_ascii_uppercase();
    matches!(
        up.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

pub fn sanitize_filename(raw: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or("file.bin");
    let clean: String = leaf.chars().filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control()).take(120).collect();
    let trimmed = clean.trim().trim_matches('.');
    if trimmed.is_empty() {
        return "beam-file.bin".into();
    }
    let stem = trimmed.split('.').next().unwrap_or(trimmed).trim();
    if is_reserved_windows_name(stem) {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

fn unique_beam_path(name: &str) -> PathBuf {
    let base = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Downloads").join("Soul Beam");
    let candidate = base.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for i in 2..1000 {
        let next = base.join(format!("{stem}-{i}{ext}"));
        if !next.exists() {
            return next;
        }
    }
    base.join(format!("{stem}-{}{ext}", crate::util::now()))
}

fn page_html(token: &str) -> String {
    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Windows Soul Beam</title>
<style>
  :root {{ color-scheme: dark; }}
  body {{ margin:0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; background:#0d1016; color:#f2f5fb; padding:20px; }}
  .wrap {{ max-width:460px; margin:0 auto; display:flex; flex-direction:column; gap:16px; }}
  h1 {{ margin:0; font-size:22px; letter-spacing:-0.02em; }}
  .sub {{ color:#9aa4b5; font-size:13px; margin-top:-10px; }}
  .card {{ background:rgba(255,255,255,0.06); border:1px solid rgba(255,255,255,0.12); border-radius:16px; padding:16px; }}
  .drop {{ display:block; text-align:center; padding:26px 14px; border:1.5px dashed rgba(246,196,110,0.55); border-radius:12px; color:#f6c46e; font-weight:600; cursor:pointer; }}
  input[type=file] {{ display:none; }}
  textarea {{ width:100%; box-sizing:border-box; min-height:76px; border-radius:10px; border:1px solid rgba(255,255,255,0.14); background:rgba(0,0,0,0.35); color:#fff; padding:10px; font:inherit; }}
  button {{ margin-top:10px; width:100%; padding:11px; border:0; border-radius:10px; background:#f6c46e; color:#111; font-weight:700; font-size:15px; cursor:pointer; }}
  .status {{ font-size:13px; color:#8ef0b2; min-height:18px; margin-top:8px; }}
  .item {{ display:flex; justify-content:space-between; align-items:center; gap:8px; padding:9px 0; border-top:1px solid rgba(255,255,255,0.08); }}
  .item a {{ color:#f6c46e; text-decoration:none; font-weight:600; }}
</style>
</head>
<body>
<div class="wrap">
  <h1>Soul Beam</h1>
  <div class="sub">Local Wi-Fi transfer with your PC &middot; Zero cloud</div>
  <div class="card">
    <label class="drop" for="files">Tap to send photos or files to PC</label>
    <input id="files" type="file" multiple>
    <div id="fstatus" class="status"></div>
  </div>
  <div class="card">
    <textarea id="txt" placeholder="Paste a link or note to send to your PC clipboard..."></textarea>
    <button onclick="sendText()">Send to PC Clipboard</button>
    <div id="tstatus" class="status"></div>
  </div>
  <div class="card">
    <div style="font-weight:600;margin-bottom:8px;">From your PC</div>
    <div id="pc">Loading...</div>
  </div>
</div>
<script>
const T = "{token}";
document.getElementById('files').addEventListener('change', async (e) => {{
  const st = document.getElementById('fstatus');
  const list = Array.from(e.target.files || []);
  for (let i = 0; i < list.length; i++) {{
    const f = list[i];
    st.textContent = 'Sending ' + f.name + ' (' + (i+1) + '/' + list.length + ')...';
    const r = await fetch('/upload?t=' + encodeURIComponent(T) + '&name=' + encodeURIComponent(f.name), {{ method:'POST', body: f }});
    if (!r.ok) {{ st.textContent = 'Failed: ' + f.name; return; }}
  }}
  st.textContent = 'Beamed ' + list.length + ' file(s) to PC Drop Shelf!';
  e.target.value = '';
}});
async function sendText() {{
  const el = document.getElementById('txt');
  const st = document.getElementById('tstatus');
  if (!el.value.trim()) return;
  const r = await fetch('/text?t=' + encodeURIComponent(T), {{ method:'POST', body: el.value }});
  if (r.ok) {{ st.textContent = 'Copied to PC clipboard!'; el.value = ''; }}
}}
async function copyText(str) {{
  if (navigator.clipboard && window.isSecureContext) {{
    try {{ await navigator.clipboard.writeText(str); return true; }} catch (_) {{}}
  }}
  const ta = document.createElement('textarea');
  ta.value = str;
  ta.setAttribute('readonly', '');
  ta.style.position = 'fixed';
  ta.style.opacity = '0';
  document.body.appendChild(ta);
  ta.select();
  let ok = false;
  try {{ ok = document.execCommand('copy'); }} catch (_) {{}}
  document.body.removeChild(ta);
  return ok;
}}
async function loadPc() {{
  const r = await fetch('/shelf?t=' + encodeURIComponent(T));
  if (!r.ok) return;
  const d = await r.json();
  const box = document.getElementById('pc');
  box.textContent = '';
  let count = 0;
  if (d.clipboard) {{
    count++;
    const row = document.createElement('div');
    row.className = 'item';
    const sp = document.createElement('span');
    sp.style.cssText = 'font-size:13px;color:#cfd6e4;word-break:break-word';
    sp.textContent = d.clipboard.slice(0, 180);
    const a = document.createElement('a');
    a.href = '#';
    a.textContent = 'Copy';
    a.addEventListener('click', async (ev) => {{
      ev.preventDefault();
      const ok = await copyText(d.clipboard);
      a.textContent = ok ? 'Copied' : 'Select';
    }});
    row.appendChild(sp);
    row.appendChild(a);
    box.appendChild(row);
  }}
  (d.shelf || []).forEach(f => {{
    count++;
    const row = document.createElement('div');
    row.className = 'item';
    const sp = document.createElement('span');
    sp.textContent = f.name;
    const a = document.createElement('a');
    a.href = '/file/' + f.idx + '?t=' + encodeURIComponent(T);
    a.textContent = 'Download';
    row.appendChild(sp);
    row.appendChild(a);
    box.appendChild(row);
  }});
  if (count === 0) {{
    const empty = document.createElement('div');
    empty.style.cssText = 'color:#8b95a7;font-size:13px';
    empty.textContent = 'Park files in Windows Soul Drop Shelf to download them here.';
    box.appendChild(empty);
  }}
}}
loadPc();
</script>
</body>
</html>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_traversal_and_illegal_chars() {
        assert_eq!(sanitize_filename(r"..\..\evil<file>:name?.png"), "evilfilename.png");
        assert_eq!(sanitize_filename("..."), "beam-file.bin");
        assert_eq!(sanitize_filename("IMG_2048.JPG"), "IMG_2048.JPG");
        assert_eq!(sanitize_filename("CON"), "_CON");
        assert_eq!(sanitize_filename("nul.txt"), "_nul.txt");
        assert_eq!(sanitize_filename("com1.log"), "_com1.log");
        assert_eq!(sanitize_filename("LPT9"), "_LPT9");
    }

    #[test]
    fn page_html_uses_safe_dom_and_lan_copy_fallback() {
        let html = page_html("ABCDEF");
        assert!(!html.contains("box.innerHTML"), "must build DOM safely without innerHTML XSS");
        assert!(!html.contains("JSON.stringify(d.clipboard)"), "must not embed clipboard text in inline onclick");
        assert!(html.contains("execCommand('copy')"), "must provide HTTP LAN clipboard fallback");
    }
}
