//! Floating Drop Shelf: park files from any app or folder, drag them out as a batch, or bundle into a ZIP.
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Maximum files kept on the shelf at once.
const MAX_ITEMS: usize = 64;
/// Safety caps when bundling directories into a ZIP archive.
const MAX_ZIP_FILES: usize = 2000;
const MAX_ZIP_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfItem {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub added_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub items: Vec<ShelfItem>,
}

impl Shelf {
    /// Add one or more filesystem paths, deduplicating case-insensitively and dropping missing paths.
    pub fn add_paths(&mut self, paths: &[String], now: i64) -> usize {
        let mut added = 0;
        for raw in paths {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let norm = trimmed.replace('/', "\\");
            if self.items.iter().any(|i| i.path.eq_ignore_ascii_case(&norm)) {
                continue;
            }
            let p = Path::new(&norm);
            let Ok(meta) = std::fs::metadata(p) else { continue };
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| norm.clone());
            self.items.insert(0, ShelfItem { path: norm, name, size: if meta.is_dir() { 0 } else { meta.len() }, is_dir: meta.is_dir(), added_at: now });
            added += 1;
        }
        self.items.truncate(MAX_ITEMS);
        added
    }

    pub fn remove(&mut self, path: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|i| !i.path.eq_ignore_ascii_case(path));
        self.items.len() != before
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Remove entries that no longer exist on disk.
    pub fn prune_missing(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|i| Path::new(&i.path).exists());
        self.items.len() != before
    }

    pub fn paths(&self) -> Vec<String> {
        self.items.iter().map(|i| i.path.clone()).collect()
    }

    pub fn total_size(&self) -> u64 {
        self.items.iter().map(|i| i.size).sum()
    }
}

/// Human-friendly byte formatter (e.g. `14.2 MB`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut u = 0;
    while val >= 1024.0 && u + 1 < UNITS.len() {
        val /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else if val >= 100.0 {
        format!("{val:.0} {}", UNITS[u])
    } else {
        format!("{val:.1} {}", UNITS[u])
    }
}

/// Standard IEEE 802.3 CRC-32 used by PKZIP headers.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

struct ZipEntry {
    name: Vec<u8>,
    crc: u32,
    size: u32,
    offset: u32,
}

fn collect_files(root: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>, total_bytes: &mut u64) {
    if out.len() >= MAX_ZIP_FILES || *total_bytes >= MAX_ZIP_BYTES {
        return;
    }
    let Ok(meta) = std::fs::metadata(root) else { return };
    if meta.is_file() {
        let len = meta.len();
        if *total_bytes + len <= MAX_ZIP_BYTES && len <= u32::MAX as u64 {
            *total_bytes += len;
            out.push((root.to_path_buf(), prefix.to_string()));
        }
    } else if meta.is_dir() {
        let Ok(rd) = std::fs::read_dir(root) else { return };
        let mut children: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        children.sort();
        for child in children {
            let Some(name) = child.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            let next = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            collect_files(&child, &next, out, total_bytes);
        }
    }
}

/// Bundle files/folders into a standard PKZIP archive (STORE method + UTF-8 flag, zero external deps).
/// Returns the number of archived files.
pub fn zip_paths(paths: &[String], dest: &Path) -> io::Result<usize> {
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    let mut total_bytes = 0u64;
    let mut used_names = std::collections::HashSet::new();

    for raw in paths {
        let p = Path::new(raw);
        let Some(base) = p.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        let mut unique = base.clone();
        let mut n = 2u32;
        while !used_names.insert(unique.to_ascii_lowercase()) {
            unique = format!("{n}_{base}");
            n += 1;
        }
        collect_files(p, &unique, &mut files, &mut total_bytes);
    }
    if files.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no files to archive"));
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut out = io::BufWriter::new(File::create(dest)?);
    let mut entries = Vec::with_capacity(files.len());
    let mut offset = 0u64;
    let mut buf = Vec::new();

    for (src, rel_name) in &files {
        buf.clear();
        File::open(src)?.read_to_end(&mut buf)?;
        let size = u32::try_from(buf.len()).map_err(|_| io::Error::other("file exceeds 4 GiB zip limit"))?;
        let offset32 = u32::try_from(offset).map_err(|_| io::Error::other("archive exceeds 4 GiB"))?;
        let name = rel_name.as_bytes().to_vec();
        let name_len = u16::try_from(name.len()).map_err(|_| io::Error::other("filename too long"))?;
        let crc = crc32(&buf);

        // Local file header (PK\x03\x04)
        out.write_all(&0x0403_4B50u32.to_le_bytes())?;
        out.write_all(&20u16.to_le_bytes())?; // version needed: 2.0
        out.write_all(&0x0800u16.to_le_bytes())?; // UTF-8 flag
        out.write_all(&0u16.to_le_bytes())?; // STORE (no compression)
        out.write_all(&0u16.to_le_bytes())?; // mod time
        out.write_all(&0x5821u16.to_le_bytes())?; // mod date
        out.write_all(&crc.to_le_bytes())?;
        out.write_all(&size.to_le_bytes())?;
        out.write_all(&size.to_le_bytes())?;
        out.write_all(&name_len.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?; // extra len
        out.write_all(&name)?;
        out.write_all(&buf)?;

        offset += 30 + name.len() as u64 + buf.len() as u64;
        entries.push(ZipEntry { name, crc, size, offset: offset32 });
    }

    let cd_offset = u32::try_from(offset).map_err(|_| io::Error::other("archive exceeds 4 GiB"))?;
    let mut cd_size = 0u32;
    for e in &entries {
        let name_len = e.name.len() as u16;
        // Central directory file header (PK\x01\x02)
        out.write_all(&0x0201_4B50u32.to_le_bytes())?;
        out.write_all(&20u16.to_le_bytes())?; // version made by
        out.write_all(&20u16.to_le_bytes())?; // version needed
        out.write_all(&0x0800u16.to_le_bytes())?; // UTF-8 flag
        out.write_all(&0u16.to_le_bytes())?; // STORE
        out.write_all(&0u16.to_le_bytes())?;
        out.write_all(&0x5821u16.to_le_bytes())?;
        out.write_all(&e.crc.to_le_bytes())?;
        out.write_all(&e.size.to_le_bytes())?;
        out.write_all(&e.size.to_le_bytes())?;
        out.write_all(&name_len.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?; // extra
        out.write_all(&0u16.to_le_bytes())?; // comment
        out.write_all(&0u16.to_le_bytes())?; // disk start
        out.write_all(&0u16.to_le_bytes())?; // internal attrs
        out.write_all(&0u32.to_le_bytes())?; // external attrs
        out.write_all(&e.offset.to_le_bytes())?;
        out.write_all(&e.name)?;
        cd_size += 46 + e.name.len() as u32;
    }

    // End of central directory record (PK\x05\x06)
    let count = u16::try_from(entries.len()).map_err(|_| io::Error::other("too many zip entries"))?;
    out.write_all(&0x0605_4B50u32.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&cd_size.to_le_bytes())?;
    out.write_all(&cd_offset.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.flush()?;
    Ok(entries.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_ieee_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0x0000_0000);
    }

    #[test]
    fn format_bytes_human_readable() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn shelf_deduplicates_and_zips_cleanly() {
        let dir = std::env::temp_dir().join(format!("soul-shelf-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f1 = dir.join("hello.txt");
        let f2 = dir.join("data.json");
        std::fs::write(&f1, b"Windows Soul Drop Shelf").unwrap();
        std::fs::write(&f2, b"{\"ok\":true}").unwrap();

        let mut shelf = Shelf::default();
        let p1 = f1.to_string_lossy().into_owned();
        let p2 = f2.to_string_lossy().into_owned();
        assert_eq!(shelf.add_paths(&[p1.clone(), p1.to_uppercase(), p2.clone()], 100), 2);
        assert_eq!(shelf.items.len(), 2);
        assert!(shelf.total_size() > 20);

        let zip_path = dir.join("bundle.zip");
        let count = zip_paths(&shelf.paths(), &zip_path).unwrap();
        assert_eq!(count, 2);
        let raw = std::fs::read(&zip_path).unwrap();
        // Starts with PK\x03\x04 local header and ends with PK\x05\x06 EOCD record
        assert_eq!(&raw[0..4], &[0x50, 0x4B, 0x03, 0x04]);
        assert_eq!(&raw[raw.len() - 22..raw.len() - 18], &[0x50, 0x4B, 0x05, 0x06]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
