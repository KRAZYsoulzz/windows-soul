//! Pure-Rust Windows Jump List (`AutomaticDestinations` & `CustomDestinations`) parsers
//! and AppID CRC64 hashing. Zero Windows APIs; every binary parser rejects malformed
//! inputs without panicking.

use std::collections::HashMap;

/// Kind of Jump List entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpKind {
    Pinned,
    Recent,
    Task,
    Custom,
}

/// A single launchable item from a Jump List.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpItem {
    pub title: String,
    pub target: String,
    pub args: String,
    pub working_dir: String,
    pub category: String,
    pub kind: JumpKind,
}

/// Parsed Jump List for an application.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JumpList {
    pub pinned: Vec<JumpItem>,
    pub recent: Vec<JumpItem>,
    pub tasks: Vec<JumpItem>,
    pub custom: Vec<(String, Vec<JumpItem>)>,
}

impl JumpList {
    pub fn is_empty(&self) -> bool {
        self.pinned.is_empty() && self.recent.is_empty() && self.tasks.is_empty() && self.custom.iter().all(|(_, v)| v.is_empty())
    }
}

/// Merge AutomaticDestinations and CustomDestinations Jump Lists for the same app.
pub fn merge(mut auto: JumpList, custom: JumpList) -> JumpList {
    for item in custom.pinned {
        if !auto.pinned.iter().any(|x| x.target.eq_ignore_ascii_case(&item.target) && x.args == item.args) {
            auto.pinned.push(item);
        }
    }
    for item in custom.recent {
        if !auto.recent.iter().any(|x| x.target.eq_ignore_ascii_case(&item.target) && x.args == item.args) {
            auto.recent.push(item);
        }
    }
    for item in custom.tasks {
        if !auto.tasks.iter().any(|x| x.title == item.title && x.target.eq_ignore_ascii_case(&item.target) && x.args == item.args) {
            auto.tasks.push(item);
        }
    }
    for (name, items) in custom.custom {
        if items.is_empty() {
            continue;
        }
        if let Some((_, existing)) = auto.custom.iter_mut().find(|(n, _)| n == &name) {
            for item in items {
                if !existing.iter().any(|x| x.target.eq_ignore_ascii_case(&item.target) && x.args == item.args) {
                    existing.push(item);
                }
            }
        } else {
            auto.custom.push((name, items));
        }
    }
    auto
}

// ---------------------------------------------------------------------------
// AppID CRC64 hashing (Windows shell32 HashAppID)
// ---------------------------------------------------------------------------

const CRC64_POLY: u64 = 0x92C6_4265_D321_39A4;

const fn build_crc64_table() -> [u64; 256] {
    let mut table = [0u64; 256];
    let mut i = 0;
    while i < 256 {
        let mut v = i as u64;
        let mut bit = 0;
        while bit < 8 {
            if v & 1 != 0 {
                v = (v >> 1) ^ CRC64_POLY;
            } else {
                v >>= 1;
            }
            bit += 1;
        }
        table[i] = v;
        i += 1;
    }
    table
}

const CRC64_TABLE: [u64; 256] = build_crc64_table();

/// Compute the 64-bit Windows Jump List AppID hash from a string (UTF-16LE encoded).
pub fn appid_hash(input: &str) -> u64 {
    let mut crc = u64::MAX;
    for unit in input.encode_utf16() {
        for b in unit.to_le_bytes() {
            crc = CRC64_TABLE[((crc as u8) ^ b) as usize] ^ (crc >> 8);
        }
    }
    crc
}

/// Format the 16-character lowercase hex AppID hash used in Jump List filenames.
pub fn appid_hex(input: &str) -> String {
    format!("{:016x}", appid_hash(input))
}

/// Known Folder GUID substitutions Windows applies before hashing executable paths into AppIDs.
const KNOWN_FOLDERS: &[(&str, &str)] = &[
    (r"C:\WINDOWS\SYSTEM32", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"),
    (r"C:\WINDOWS\SYSWOW64", "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}"),
    (r"C:\WINDOWS", "{F38BF404-1D43-42F2-9305-67DE0B28FC23}"),
    (r"C:\PROGRAM FILES (X86)", "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"),
    (r"C:\PROGRAM FILES", "{6D809377-6AF0-444B-8957-A3773F02200E}"),
];

/// Generate candidate AppID strings for hashing (original, uppercase, and Known Folder GUID forms).
pub fn known_folder_candidates(id_or_path: &str, local_app_data: Option<&str>, roaming_app_data: Option<&str>) -> Vec<String> {
    let trimmed = id_or_path.trim();
    if trimmed.is_empty() {
        return vec![];
    }
    let mut out = vec![trimmed.to_string()];
    let upper = trimmed.to_ascii_uppercase();
    if upper != trimmed {
        out.push(upper.clone());
    }
    for (prefix, guid) in KNOWN_FOLDERS {
        if let Some(rest) = strip_prefix_path(&upper, prefix) {
            let sub = format!("{guid}{rest}");
            if !out.contains(&sub) {
                out.push(sub);
            }
            // Also try preserving original casing of the suffix after the GUID.
            if let Some(orig_rest) = trimmed.get(prefix.len()..) {
                let sub_orig = format!("{guid}{orig_rest}");
                if !out.contains(&sub_orig) {
                    out.push(sub_orig);
                }
            }
        }
    }
    let env_folders = [(local_app_data, "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}"), (roaming_app_data, "{3EB685DB-65F9-4CF6-A03A-E3EF65729F3D}")];
    for (env_path, guid) in env_folders {
        if let Some(base) = env_path.filter(|s| !s.is_empty()) {
            let base_upper = base.trim_end_matches('\\').to_ascii_uppercase();
            if let Some(rest) = strip_prefix_path(&upper, &base_upper) {
                let sub = format!("{guid}{rest}");
                if !out.contains(&sub) {
                    out.push(sub);
                }
                if let Some(orig_rest) = trimmed.get(base_upper.len()..) {
                    let sub_orig = format!("{guid}{orig_rest}");
                    if !out.contains(&sub_orig) {
                        out.push(sub_orig);
                    }
                }
            }
        }
    }
    out
}

fn strip_prefix_path<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(prefix)?;
    if rest.is_empty() || rest.starts_with('\\') {
        Some(rest)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Little-endian binary helpers
// ---------------------------------------------------------------------------

fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}
fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}
fn rd_i32(b: &[u8], off: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}
fn rd_u64(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

fn read_utf16le_slice(b: &[u8]) -> String {
    let mut units = Vec::with_capacity(b.len() / 2);
    for chunk in b.as_chunks::<2>().0 {
        let u = u16::from_le_bytes(*chunk);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

fn read_cstr(b: &[u8], off: usize) -> String {
    let Some(slice) = b.get(off..) else { return String::new() };
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

fn read_wstr(b: &[u8], off: usize) -> String {
    let Some(slice) = b.get(off..) else { return String::new() };
    read_utf16le_slice(slice)
}

fn file_title(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    let name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    name.to_string()
}

// ---------------------------------------------------------------------------
// Shell Link (.lnk) binary parser (MS-SHLLINK)
// ---------------------------------------------------------------------------

/// Standard Shell Link CLSID `{00021401-0000-0000-C000-000000000046}`.
pub const SHELL_LINK_CLSID: [u8; 16] = [0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];

/// Extracted fields from a binary `.lnk` stream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LnkInfo {
    pub title: String,
    pub target: String,
    pub args: String,
    pub working_dir: String,
}

const FLAG_HAS_IDLIST: u32 = 0x0001;
const FLAG_HAS_LINKINFO: u32 = 0x0002;
const FLAG_HAS_NAME: u32 = 0x0004;
const FLAG_HAS_RELPATH: u32 = 0x0008;
const FLAG_HAS_WORKDIR: u32 = 0x0010;
const FLAG_HAS_ARGS: u32 = 0x0020;
const FLAG_HAS_ICON: u32 = 0x0040;
const FLAG_IS_UNICODE: u32 = 0x0080;

/// Parse a binary Shell Link (`.lnk`) starting at `bytes[0]`.
/// Returns `(LnkInfo, bytes_consumed)` if valid.
pub fn parse_lnk(bytes: &[u8]) -> Option<(LnkInfo, usize)> {
    if bytes.len() < 76 {
        return None;
    }
    if rd_u32(bytes, 0)? != 0x4C || bytes.get(4..20)? != SHELL_LINK_CLSID {
        return None;
    }
    let flags = rd_u32(bytes, 20)?;
    let unicode = flags & FLAG_IS_UNICODE != 0;
    let mut pos = 76usize;
    let mut info = LnkInfo::default();

    // 1. LinkTargetIDList
    if flags & FLAG_HAS_IDLIST != 0 {
        let idlist_size = rd_u16(bytes, pos)? as usize;
        pos = pos.checked_add(2)?;
        if pos.checked_add(idlist_size)? > bytes.len() {
            return None;
        }
        pos += idlist_size;
    }

    // 2. LinkInfo
    if flags & FLAG_HAS_LINKINFO != 0 {
        let li_size = rd_u32(bytes, pos)? as usize;
        if li_size < 28 || pos.checked_add(li_size)? > bytes.len() {
            return None;
        }
        let li = &bytes[pos..pos + li_size];
        let hdr_size = rd_u32(li, 4).unwrap_or(0) as usize;
        let li_flags = rd_u32(li, 8).unwrap_or(0);
        let local_off = rd_u32(li, 16).unwrap_or(0) as usize;
        let suffix_off = rd_u32(li, 24).unwrap_or(0) as usize;
        let mut target = String::new();
        if li_flags & 1 != 0 {
            if hdr_size >= 0x24 {
                let u_local = rd_u32(li, 28).unwrap_or(0) as usize;
                let u_suffix = rd_u32(li, 32).unwrap_or(0) as usize;
                if u_local > 0 && u_local < li.len() {
                    target = read_wstr(li, u_local);
                }
                if u_suffix > 0 && u_suffix < li.len() {
                    let suf = read_wstr(li, u_suffix);
                    if !suf.is_empty() {
                        target.push_str(&suf);
                    }
                }
            }
            if target.is_empty() && local_off > 0 && local_off < li.len() {
                target = read_cstr(li, local_off);
                if suffix_off > 0 && suffix_off < li.len() {
                    let suf = read_cstr(li, suffix_off);
                    if !suf.is_empty() {
                        target.push_str(&suf);
                    }
                }
            }
        }
        if !target.is_empty() {
            info.target = target;
        }
        pos += li_size;
    }

    // 3. StringData
    let read_str = |pos: &mut usize| -> Option<String> {
        let count = rd_u16(bytes, *pos)? as usize;
        *pos = pos.checked_add(2)?;
        let byte_len = if unicode { count.checked_mul(2)? } else { count };
        let slice = bytes.get(*pos..pos.checked_add(byte_len)?)?;
        *pos += byte_len;
        Some(if unicode { read_utf16le_slice(slice) } else { String::from_utf8_lossy(slice).into_owned() })
    };

    if flags & FLAG_HAS_NAME != 0 {
        let s = read_str(&mut pos)?;
        if !s.is_empty() {
            info.title = s;
        }
    }
    if flags & FLAG_HAS_RELPATH != 0 {
        let s = read_str(&mut pos)?;
        if info.target.is_empty() && !s.is_empty() {
            info.target = s;
        }
    }
    if flags & FLAG_HAS_WORKDIR != 0 {
        info.working_dir = read_str(&mut pos)?;
    }
    if flags & FLAG_HAS_ARGS != 0 {
        info.args = read_str(&mut pos)?;
    }
    if flags & FLAG_HAS_ICON != 0 {
        let _ = read_str(&mut pos)?;
    }

    // 4. ExtraData blocks
    let mut env_target = String::new();
    let mut prop_title = String::new();
    let mut prop_target = String::new();
    while pos + 4 <= bytes.len() {
        let block_size = rd_u32(bytes, pos)? as usize;
        if block_size < 4 {
            pos += 4;
            break;
        }
        if block_size < 8 || pos.checked_add(block_size)? > bytes.len() {
            break;
        }
        let sig = rd_u32(bytes, pos + 4).unwrap_or(0);
        let block = &bytes[pos..pos + block_size];
        match sig {
            // EnvironmentVariableDataBlock
            0xA000_0001 if block.len() >= 788 => {
                let u = read_wstr(block, 268);
                if !u.is_empty() {
                    env_target = u;
                } else {
                    let a = read_cstr(block, 8);
                    if !a.is_empty() {
                        env_target = a;
                    }
                }
            }
            // PropertyStoreDataBlock
            0xA000_0009 if block.len() > 8 => {
                parse_property_store(&block[8..], &mut prop_title, &mut prop_target);
            }
            _ => {}
        }
        pos += block_size;
    }

    if info.target.is_empty() {
        if !prop_target.is_empty() {
            info.target = prop_target;
        } else if !env_target.is_empty() {
            info.target = env_target;
        }
    }
    if !prop_title.is_empty() {
        info.title = prop_title;
    }
    if info.title.is_empty() && !info.target.is_empty() {
        info.title = file_title(&info.target);
    }

    Some((info, pos))
}

/// FMTID for SummaryInformation (`{F29F85E0-4FF9-1068-AB91-08002B27B3D9}`), PID 2 = Title.
const FMTID_SUMMARY: [u8; 16] = [0xE0, 0x85, 0x9F, 0xF2, 0xF9, 0x4F, 0x68, 0x10, 0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9];
/// FMTID for Link (`{B9B4B3FC-2B51-4A42-B5D8-324146AFCF25}`), PID 2 = TargetParsingPath.
const FMTID_LINK: [u8; 16] = [0xFC, 0xB3, 0xB4, 0xB9, 0x51, 0x2B, 0x42, 0x4A, 0xB5, 0xD8, 0x32, 0x41, 0x46, 0xAF, 0xCF, 0x25];

fn parse_property_store(data: &[u8], title: &mut String, target: &mut String) {
    let mut pos = 0usize;
    while pos + 24 <= data.len() {
        let storage_size = rd_u32(data, pos).unwrap_or(0) as usize;
        if storage_size < 24 || pos.saturating_add(storage_size) > data.len() {
            break;
        }
        let storage = &data[pos..pos + storage_size];
        if storage.get(4..8) == Some(b"1SPS") {
            let fmtid = &storage[8..24];
            let mut p = 24usize;
            while p + 9 <= storage.len() {
                let val_size = rd_u32(storage, p).unwrap_or(0) as usize;
                if val_size < 9 || p.saturating_add(val_size) > storage.len() {
                    break;
                }
                let pid = rd_u32(storage, p + 4).unwrap_or(0);
                // Byte at p+8 is reserved; serialized typed property value starts at p+9.
                let v = &storage[p + 9..p + val_size];
                if let Some(s) = parse_vt_lpwstr(v) {
                    if !s.is_empty() {
                        if fmtid == FMTID_SUMMARY && pid == 2 && title.is_empty() {
                            *title = s;
                        } else if fmtid == FMTID_LINK && pid == 2 && target.is_empty() {
                            *target = s;
                        }
                    }
                }
                p += val_size;
            }
        }
        pos += storage_size;
    }
}

fn parse_vt_lpwstr(v: &[u8]) -> Option<String> {
    if v.len() < 8 {
        return None;
    }
    let vt = rd_u16(v, 0)?;
    if vt != 31 {
        // VT_LPWSTR
        return None;
    }
    let chars = rd_u32(v, 4)? as usize;
    let byte_len = chars.checked_mul(2)?;
    let slice = v.get(8..8usize.checked_add(byte_len)?)?;
    Some(read_utf16le_slice(slice))
}

// ---------------------------------------------------------------------------
// Minimal OLE2 Compound File Binary (CFB) reader for .automaticDestinations-ms
// ---------------------------------------------------------------------------

const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const MAXREGSECT: u32 = 0xFFFF_FFFA;

fn parse_cfb(data: &[u8]) -> Option<HashMap<String, Vec<u8>>> {
    if data.len() < 512 || data.get(0..8)? != CFB_MAGIC {
        return None;
    }
    let sector_shift = rd_u16(data, 0x1E)? as u32;
    let mini_shift = rd_u16(data, 0x20)? as u32;
    if !(9..=12).contains(&sector_shift) || !(4..=8).contains(&mini_shift) {
        return None;
    }
    let sector_size = 1usize << sector_shift;
    let mini_size = 1usize << mini_shift;
    if data.len() < sector_size {
        return None;
    }
    let dir_first = rd_u32(data, 0x30)?;
    let mini_cutoff = rd_u32(data, 0x38)? as usize;
    let minifat_first = rd_u32(data, 0x3C)?;
    let difat_first = rd_u32(data, 0x44)?;
    let difat_count = rd_u32(data, 0x48)? as usize;

    let sector_slice = |sec: u32| -> Option<&[u8]> {
        let start = (sec as usize).checked_add(1)?.checked_mul(sector_size)?;
        data.get(start..start.checked_add(sector_size)?)
    };

    // Build DIFAT -> list of FAT sector indices.
    let mut fat_sectors: Vec<u32> = Vec::new();
    for i in 0..109 {
        let s = rd_u32(data, 0x4C + i * 4)?;
        if s <= MAXREGSECT {
            fat_sectors.push(s);
        }
    }
    let mut difat_sec = difat_first;
    let entries_per_sec = sector_size / 4;
    for _ in 0..difat_count.min(1024) {
        if difat_sec > MAXREGSECT {
            break;
        }
        let Some(buf) = sector_slice(difat_sec) else { break };
        for i in 0..entries_per_sec.saturating_sub(1) {
            let s = rd_u32(buf, i * 4).unwrap_or(FREESECT);
            if s <= MAXREGSECT {
                fat_sectors.push(s);
            }
        }
        difat_sec = rd_u32(buf, (entries_per_sec - 1) * 4).unwrap_or(ENDOFCHAIN);
    }

    // Build FAT table.
    let mut fat: Vec<u32> = Vec::with_capacity(fat_sectors.len().saturating_mul(entries_per_sec));
    for s in fat_sectors {
        if let Some(buf) = sector_slice(s) {
            for i in 0..entries_per_sec {
                fat.push(rd_u32(buf, i * 4).unwrap_or(FREESECT));
            }
        }
    }
    if fat.is_empty() {
        return None;
    }

    let read_chain = |first: u32, max_bytes: usize| -> Vec<u8> {
        let mut out = Vec::new();
        let mut cur = first;
        let max_steps = fat.len().min(65536);
        let mut steps = 0usize;
        while cur <= MAXREGSECT && steps < max_steps && out.len() < max_bytes {
            let Some(buf) = sector_slice(cur) else { break };
            let take = (max_bytes - out.len()).min(buf.len());
            out.extend_from_slice(&buf[..take]);
            let Some(&next) = fat.get(cur as usize) else { break };
            cur = next;
            steps += 1;
        }
        out
    };

    // Read directory stream.
    let dir_bytes = read_chain(dir_first, 1024 * 1024);
    let mut root_start = ENDOFCHAIN;
    let mut root_size = 0usize;

    struct DirEntry {
        name: String,
        obj_type: u8,
        start: u32,
        size: usize,
    }
    let mut entries = Vec::new();
    for chunk in dir_bytes.as_chunks::<128>().0 {
        let obj_type = chunk[66];
        if obj_type == 0 {
            continue;
        }
        let name_len = (rd_u16(chunk, 64).unwrap_or(0) as usize).min(64);
        let name = read_utf16le_slice(&chunk[..name_len]);
        let start = rd_u32(chunk, 116).unwrap_or(ENDOFCHAIN);
        let size = if sector_size >= 4096 { rd_u64(chunk, 120).unwrap_or(0) as usize } else { rd_u32(chunk, 120).unwrap_or(0) as usize };
        if obj_type == 5 {
            root_start = start;
            root_size = size;
        } else if obj_type == 2 && !name.is_empty() {
            entries.push(DirEntry { name, obj_type, start, size });
        }
    }

    // Build MiniFAT & MiniStream if needed.
    let mini_stream = if root_start <= MAXREGSECT && root_size > 0 { read_chain(root_start, root_size.min(8 * 1024 * 1024)) } else { Vec::new() };
    let minifat_bytes = if minifat_first <= MAXREGSECT { read_chain(minifat_first, 256 * 1024) } else { Vec::new() };
    let minifat: Vec<u32> = minifat_bytes.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();

    let read_mini_chain = |first: u32, max_bytes: usize| -> Vec<u8> {
        let mut out = Vec::new();
        let mut cur = first;
        let max_steps = minifat.len().min(65536);
        let mut steps = 0usize;
        while cur <= MAXREGSECT && steps < max_steps && out.len() < max_bytes {
            let off = (cur as usize).saturating_mul(mini_size);
            let Some(buf) = mini_stream.get(off..off.saturating_add(mini_size)) else { break };
            let take = (max_bytes - out.len()).min(buf.len());
            out.extend_from_slice(&buf[..take]);
            let Some(&next) = minifat.get(cur as usize) else { break };
            cur = next;
            steps += 1;
        }
        out
    };

    let mut streams = HashMap::new();
    for e in entries {
        if e.obj_type != 2 || e.size == 0 || e.size > 4 * 1024 * 1024 {
            continue;
        }
        let content = if e.size < mini_cutoff && !mini_stream.is_empty() && !minifat.is_empty() { read_mini_chain(e.start, e.size) } else { read_chain(e.start, e.size) };
        streams.insert(e.name, content);
    }
    Some(streams)
}

// ---------------------------------------------------------------------------
// AutomaticDestinations parser
// ---------------------------------------------------------------------------

struct DestEntry {
    entry_id: u64,
    pin_pos: i32,
    path: String,
}

fn parse_dest_list(data: &[u8]) -> Vec<DestEntry> {
    if data.len() < 32 {
        return vec![];
    }
    let version = rd_u32(data, 0).unwrap_or(0);
    let total = rd_u32(data, 4).unwrap_or(0).min(512) as usize;
    let (fixed_before_len, trailing) = match version {
        1 => (112usize, 0usize),
        3 | 4 => (128usize, 4usize),
        _ => return vec![],
    };
    let mut pos = 32usize;
    let mut out = Vec::with_capacity(total);
    for _ in 0..total {
        if pos.saturating_add(fixed_before_len + 2) > data.len() {
            break;
        }
        let entry_id = rd_u64(data, pos + 88).unwrap_or(0);
        let pin_pos = rd_i32(data, pos + 108).unwrap_or(-1);
        let path_chars = rd_u16(data, pos + fixed_before_len).unwrap_or(0) as usize;
        pos += fixed_before_len + 2;
        let path_bytes = path_chars.saturating_mul(2);
        if pos.saturating_add(path_bytes) > data.len() {
            break;
        }
        let path = read_utf16le_slice(&data[pos..pos + path_bytes]);
        pos += path_bytes;
        if pos.saturating_add(trailing) > data.len() {
            break;
        }
        pos += trailing;
        out.push(DestEntry { entry_id, pin_pos, path });
    }
    out
}

/// Parse an `.automaticDestinations-ms` binary file.
pub fn parse_automatic(bytes: &[u8]) -> JumpList {
    let Some(streams) = parse_cfb(bytes) else {
        return JumpList::default();
    };
    let mut out = JumpList::default();
    let Some(dest_bytes) = streams.get("DestList") else {
        return out;
    };
    let entries = parse_dest_list(dest_bytes);
    let mut pinned: Vec<(i32, JumpItem)> = Vec::new();
    for entry in entries {
        let key_lower = format!("{:x}", entry.entry_id);
        let key_upper = format!("{:X}", entry.entry_id);
        let lnk = streams.get(&key_lower).or_else(|| streams.get(&key_upper)).and_then(|b| parse_lnk(b).map(|(l, _)| l));
        let (title, target, args, working_dir) = match lnk {
            Some(l) => {
                let target = if !l.target.is_empty() { l.target } else { entry.path.clone() };
                let title = if !l.title.is_empty() { l.title } else { file_title(&target) };
                (title, target, l.args, l.working_dir)
            }
            None if !entry.path.is_empty() => (file_title(&entry.path), entry.path.clone(), String::new(), String::new()),
            None => continue,
        };
        if target.is_empty() {
            continue;
        }
        let is_pinned = entry.pin_pos >= 0;
        let item = JumpItem { title, target, args, working_dir, category: String::new(), kind: if is_pinned { JumpKind::Pinned } else { JumpKind::Recent } };
        if is_pinned {
            pinned.push((entry.pin_pos, item));
        } else {
            out.recent.push(item);
        }
    }
    pinned.sort_by_key(|(pos, _)| *pos);
    out.pinned = pinned.into_iter().map(|(_, item)| item).collect();
    out
}

// ---------------------------------------------------------------------------
// CustomDestinations parser
// ---------------------------------------------------------------------------

/// Parse a `.customDestinations-ms` binary file.
pub fn parse_custom(bytes: &[u8]) -> JumpList {
    let mut out = JumpList::default();
    if bytes.len() < 16 {
        return out;
    }
    let category_count = rd_u32(bytes, 4).unwrap_or(0).min(32) as usize;
    let mut pos = 12usize;
    let mut parsed_any = false;

    for _ in 0..category_count {
        if pos + 4 > bytes.len() {
            break;
        }
        let cat_type = rd_u32(bytes, pos).unwrap_or(u32::MAX);
        pos += 4;
        match cat_type {
            // 0 = Custom named category
            0 => {
                let Some(title_chars) = rd_u16(bytes, pos).map(|n| n as usize) else { break };
                pos += 2;
                let title_bytes = title_chars.saturating_mul(2);
                if pos.saturating_add(title_bytes + 4) > bytes.len() {
                    break;
                }
                let cat_name = read_utf16le_slice(&bytes[pos..pos + title_bytes]);
                pos += title_bytes;
                let item_count = rd_u32(bytes, pos).unwrap_or(0).min(64) as usize;
                pos += 4;
                let items = read_custom_items(bytes, &mut pos, item_count, JumpKind::Custom, &cat_name);
                if !items.is_empty() {
                    parsed_any = true;
                    out.custom.push((cat_name, items));
                }
            }
            // 1 = Known category (Frequent / Recent placeholder)
            1 => {
                if pos + 4 > bytes.len() {
                    break;
                }
                pos += 4;
            }
            // 2 = Tasks category
            2 => {
                let Some(item_count) = rd_u32(bytes, pos).map(|n| n.min(64) as usize) else { break };
                pos += 4;
                let items = read_custom_items(bytes, &mut pos, item_count, JumpKind::Task, "");
                if !items.is_empty() {
                    parsed_any = true;
                    out.tasks.extend(items);
                }
            }
            _ => break,
        }
        // Optional category footer (0xABFB3132 or 0xBABAF00D).
        if pos + 4 <= bytes.len() {
            let magic = rd_u32(bytes, pos).unwrap_or(0);
            if magic == 0xABFB_3132 || magic == 0xBABA_F00D {
                pos += 4;
            }
        }
    }

    // Defensive fallback: if header/category framing differed (e.g. Windows build variation),
    // scan for embedded Shell Link headers so tasks/items are still recovered cleanly.
    if !parsed_any {
        let mut scan = 0usize;
        while scan + 76 <= bytes.len() {
            if bytes[scan..scan + 4] == [0x4C, 0x00, 0x00, 0x00] && bytes[scan + 4..scan + 20] == SHELL_LINK_CLSID {
                if let Some((lnk, consumed)) = parse_lnk(&bytes[scan..]) {
                    if !lnk.target.is_empty() {
                        out.tasks.push(JumpItem { title: lnk.title, target: lnk.target, args: lnk.args, working_dir: lnk.working_dir, category: String::new(), kind: JumpKind::Task });
                    }
                    scan += consumed.max(76);
                    continue;
                }
            }
            scan += 1;
        }
    }

    out
}

fn read_custom_items(bytes: &[u8], pos: &mut usize, count: usize, kind: JumpKind, category: &str) -> Vec<JumpItem> {
    let mut items = Vec::new();
    for _ in 0..count {
        if pos.saturating_add(16) > bytes.len() {
            break;
        }
        if bytes[*pos..*pos + 16] == SHELL_LINK_CLSID {
            *pos += 16;
            if let Some((lnk, consumed)) = parse_lnk(&bytes[*pos..]) {
                *pos += consumed;
                if !lnk.target.is_empty() {
                    items.push(JumpItem { title: lnk.title, target: lnk.target, args: lnk.args, working_dir: lnk.working_dir, category: category.into(), kind });
                }
            } else {
                break;
            }
        } else {
            break;
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(v: &mut Vec<u8>, x: u16) {
        v.extend_from_slice(&x.to_le_bytes());
    }
    fn put_u32(v: &mut Vec<u8>, x: u32) {
        v.extend_from_slice(&x.to_le_bytes());
    }
    fn put_wstr_counted(v: &mut Vec<u8>, s: &str) {
        let units: Vec<u16> = s.encode_utf16().collect();
        put_u16(v, units.len() as u16);
        for u in units {
            put_u16(v, u);
        }
    }

    /// Build a valid binary Shell Link (`.lnk`) for testing.
    fn make_lnk(target: &str, title: &str, args: &str, workdir: &str) -> Vec<u8> {
        let mut b = Vec::new();
        put_u32(&mut b, 0x4C);
        b.extend_from_slice(&SHELL_LINK_CLSID);
        let mut flags = FLAG_HAS_LINKINFO | FLAG_IS_UNICODE;
        if !title.is_empty() {
            flags |= FLAG_HAS_NAME;
        }
        if !workdir.is_empty() {
            flags |= FLAG_HAS_WORKDIR;
        }
        if !args.is_empty() {
            flags |= FLAG_HAS_ARGS;
        }
        put_u32(&mut b, flags);
        b.resize(76, 0);

        // LinkInfo (ANSI local base path)
        let mut li = Vec::new();
        let local_off = 28u32;
        let suffix_off = local_off + target.len() as u32 + 1;
        let li_size = suffix_off + 1;
        put_u32(&mut li, li_size);
        put_u32(&mut li, 28); // header size
        put_u32(&mut li, 1); // VolumeIDAndLocalBasePath
        put_u32(&mut li, 0);
        put_u32(&mut li, local_off);
        put_u32(&mut li, 0);
        put_u32(&mut li, suffix_off);
        li.extend_from_slice(target.as_bytes());
        li.push(0);
        li.push(0);
        b.extend_from_slice(&li);

        if !title.is_empty() {
            put_wstr_counted(&mut b, title);
        }
        if !workdir.is_empty() {
            put_wstr_counted(&mut b, workdir);
        }
        if !args.is_empty() {
            put_wstr_counted(&mut b, args);
        }
        put_u32(&mut b, 0); // ExtraData terminal block
        b
    }

    /// Build a minimal valid OLE2 Compound File containing the given named streams (all >= 4096 bytes or using regular sectors via mini_cutoff = 0).
    fn make_cfb(streams: &[(&str, &[u8])]) -> Vec<u8> {
        const SEC: usize = 512;
        // Layout:
        // Header (512 bytes)
        // Sector 0: FAT
        // Sector 1: Directory (4 entries of 128 bytes: Root + up to 3 streams)
        // Sector 2..: stream data sectors
        let mut fat = vec![FREESECT; SEC / 4];
        fat[0] = 0xFFFF_FFFD; // FATSECT
        fat[1] = ENDOFCHAIN; // Directory

        let mut dir = vec![0u8; SEC];
        // Entry 0: Root Entry
        let write_dir = |dir: &mut [u8], idx: usize, name: &str, obj_type: u8, start: u32, size: u32| {
            let off = idx * 128;
            let units: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            for (i, u) in units.iter().enumerate() {
                dir[off + i * 2..off + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
            }
            dir[off + 64..off + 66].copy_from_slice(&((units.len() * 2) as u16).to_le_bytes());
            dir[off + 66] = obj_type;
            dir[off + 116..off + 120].copy_from_slice(&start.to_le_bytes());
            dir[off + 120..off + 124].copy_from_slice(&size.to_le_bytes());
        };
        write_dir(&mut dir, 0, "Root Entry", 5, ENDOFCHAIN, 0);

        let mut data_sectors: Vec<Vec<u8>> = Vec::new();
        let mut next_sec = 2u32;
        for (i, (name, content)) in streams.iter().enumerate() {
            let start = next_sec;
            let num_secs = content.len().div_ceil(SEC).max(1);
            for s in 0..num_secs {
                let cur = start + s as u32;
                fat[cur as usize] = if s + 1 == num_secs { ENDOFCHAIN } else { cur + 1 };
                let mut page = vec![0u8; SEC];
                let slice_start = s * SEC;
                let slice_end = (slice_start + SEC).min(content.len());
                if slice_start < content.len() {
                    page[..slice_end - slice_start].copy_from_slice(&content[slice_start..slice_end]);
                }
                data_sectors.push(page);
            }
            next_sec += num_secs as u32;
            write_dir(&mut dir, i + 1, name, 2, start, content.len() as u32);
        }

        let mut hdr = vec![0u8; SEC];
        hdr[0..8].copy_from_slice(&CFB_MAGIC);
        hdr[0x1E..0x20].copy_from_slice(&9u16.to_le_bytes()); // sector_shift = 9 (512)
        hdr[0x20..0x22].copy_from_slice(&6u16.to_le_bytes()); // mini_shift = 6 (64)
        hdr[0x30..0x34].copy_from_slice(&1u32.to_le_bytes()); // dir_first = 1
        hdr[0x38..0x3C].copy_from_slice(&0u32.to_le_bytes()); // mini_cutoff = 0 (always regular sectors)
        hdr[0x3C..0x40].copy_from_slice(&ENDOFCHAIN.to_le_bytes());
        hdr[0x44..0x48].copy_from_slice(&ENDOFCHAIN.to_le_bytes());
        for i in 0..109 {
            let v = if i == 0 { 0u32 } else { FREESECT };
            hdr[0x4C + i * 4..0x4C + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }

        let mut out = hdr;
        for f in fat {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&dir);
        for page in data_sectors {
            out.extend_from_slice(&page);
        }
        out
    }

    #[test]
    fn appid_crc64_matches_known_windows_vector() {
        // Known Windows AppID hash for System32 Notepad (Windows uppercases paths before hashing):
        // {1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\NOTEPAD.EXE -> 9b9cdc69c1c24e2b
        assert_eq!(appid_hex(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\NOTEPAD.EXE"), "9b9cdc69c1c24e2b");
    }

    #[test]
    fn known_folder_candidates_substitute_system_paths() {
        let c = known_folder_candidates(r"C:\Windows\System32\notepad.exe", Some(r"C:\Users\Alex\AppData\Local"), None);
        assert!(c.iter().any(|s| s == r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe"));
    }

    #[test]
    fn parses_automatic_destinations_pinned_and_recent() {
        // Build DestList v3 with 2 entries: entry 1 (recent), entry 2 (pinned at pos 0)
        let mut dest = vec![0u8; 32];
        dest[0..4].copy_from_slice(&3u32.to_le_bytes()); // version 3
        dest[4..8].copy_from_slice(&2u32.to_le_bytes()); // total 2
        dest[8..12].copy_from_slice(&1u32.to_le_bytes()); // pinned 1

        let add_entry = |dest: &mut Vec<u8>, id: u64, pin: i32, path: &str| {
            let mut e = vec![0u8; 128];
            e[88..96].copy_from_slice(&id.to_le_bytes());
            e[108..112].copy_from_slice(&pin.to_le_bytes());
            dest.extend_from_slice(&e);
            put_wstr_counted(dest, path);
            put_u32(dest, 0); // trailing 4 bytes in v3
        };
        add_entry(&mut dest, 1, -1, r"C:\Work\notes.txt");
        add_entry(&mut dest, 2, 0, r"C:\Work\pinned.rs");

        let lnk1 = make_lnk(r"C:\Work\notes.txt", "", "", "");
        let lnk2 = make_lnk(r"C:\Work\pinned.rs", "Pinned Rust", "", "");

        let cfb = make_cfb(&[("DestList", &dest), ("1", &lnk1), ("2", &lnk2)]);
        let jl = parse_automatic(&cfb);
        assert_eq!(jl.pinned.len(), 1);
        assert_eq!(jl.pinned[0].title, "Pinned Rust");
        assert_eq!(jl.pinned[0].target, r"C:\Work\pinned.rs");
        assert_eq!(jl.pinned[0].kind, JumpKind::Pinned);

        assert_eq!(jl.recent.len(), 1);
        assert_eq!(jl.recent[0].title, "notes.txt");
        assert_eq!(jl.recent[0].target, r"C:\Work\notes.txt");
        assert_eq!(jl.recent[0].kind, JumpKind::Recent);
    }

    #[test]
    fn parses_custom_destinations_tasks_and_categories() {
        let mut buf = Vec::new();
        put_u32(&mut buf, 2); // version
        put_u32(&mut buf, 2); // 2 categories
        put_u32(&mut buf, 0); // reserved

        // Category 0: Custom named "Workspaces"
        put_u32(&mut buf, 0);
        put_wstr_counted(&mut buf, "Workspaces");
        put_u32(&mut buf, 1);
        buf.extend_from_slice(&SHELL_LINK_CLSID);
        buf.extend_from_slice(&make_lnk(r"C:\Projects\soul", "Windows Soul", "", ""));
        put_u32(&mut buf, 0xABFB_3132);

        // Category 1: Tasks
        put_u32(&mut buf, 2);
        put_u32(&mut buf, 1);
        buf.extend_from_slice(&SHELL_LINK_CLSID);
        buf.extend_from_slice(&make_lnk(r"C:\Program Files\App\app.exe", "New Private Window", "--incognito", r"C:\Program Files\App"));
        put_u32(&mut buf, 0xBABA_F00D);

        let jl = parse_custom(&buf);
        assert_eq!(jl.custom.len(), 1);
        assert_eq!(jl.custom[0].0, "Workspaces");
        assert_eq!(jl.custom[0].1[0].title, "Windows Soul");
        assert_eq!(jl.tasks.len(), 1);
        assert_eq!(jl.tasks[0].title, "New Private Window");
        assert_eq!(jl.tasks[0].args, "--incognito");
        assert_eq!(jl.tasks[0].working_dir, r"C:\Program Files\App");
        assert_eq!(jl.tasks[0].kind, JumpKind::Task);
    }

    #[test]
    fn malformed_inputs_never_panic() {
        for bad in [&[][..], &[0xFF; 16], &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1], &[0x4C, 0x00, 0x00, 0x00]] {
            assert!(parse_automatic(bad).is_empty());
            assert!(parse_custom(bad).is_empty());
            assert!(parse_lnk(bad).is_none());
        }
        // Truncated CFB with cyclic FAT
        let mut cyclic = make_cfb(&[("DestList", &[3, 0, 0, 0, 1, 0, 0, 0])]);
        // Corrupt FAT entry 1 to point to itself
        cyclic[512 + 4..512 + 8].copy_from_slice(&1u32.to_le_bytes());
        assert!(parse_automatic(&cyclic).is_empty());
    }
}
