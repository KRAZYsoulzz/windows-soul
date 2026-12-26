//! Developer utilities: live localhost listening TCP ports radar (`GetExtendedTcpTable`)
//! and local Git repository branch/dirty status.
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::AF_INET;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevPort {
    pub port: u16,
    pub pid: u32,
    pub process: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoStatus {
    pub path: String,
    pub name: String,
    pub branch: String,
    pub dirty: usize,
}

/// Inspect active IPv4 listening TCP ports in common developer ranges (80, 443, 1400..=10000, 30000..=60000).
pub fn dev_ports() -> Vec<DevPort> {
    let mut size = 0u32;
    unsafe {
        let _ = GetExtendedTcpTable(None, &mut size, true, AF_INET.0 as u32, TCP_TABLE_OWNER_PID_LISTENER, 0);
        if size == 0 || size > 4 * 1024 * 1024 {
            return vec![];
        }
        let mut buf = vec![0u8; size as usize];
        if GetExtendedTcpTable(Some(buf.as_mut_ptr() as _), &mut size, true, AF_INET.0 as u32, TCP_TABLE_OWNER_PID_LISTENER, 0) != 0 {
            return vec![];
        }
        let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
        let rows = std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
        let mut seen: HashMap<u16, DevPort> = HashMap::new();
        for row in rows {
            let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
            let is_dev = matches!(port, 80 | 443 | 1433 | 3000..=9999 | 11434 | 27017);
            if !is_dev || row.dwOwningPid <= 4 {
                continue;
            }
            seen.entry(port).or_insert_with(|| {
                let proc_name = crate::util::process_path(row.dwOwningPid)
                    .map(|p| crate::util::file_stem(&p))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("PID {}", row.dwOwningPid));
                DevPort { port, pid: row.dwOwningPid, process: proc_name }
            });
        }
        let mut out: Vec<_> = seen.into_values().collect();
        out.sort_by_key(|p| p.port);
        out
    }
}

/// Read branch name from `.git/HEAD` without spawning a process, plus quick dirty file count via headless `git status`.
pub fn repo_status(path: &str) -> Option<RepoStatus> {
    let root = Path::new(path);
    let head_path = root.join(".git").join("HEAD");
    if !head_path.exists() {
        return None;
    }
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
    let head = std::fs::read_to_string(&head_path).unwrap_or_default();
    let branch = parse_git_head(&head);
    let dirty = Command::new("git")
        .args(["-C", path, "status", "--porcelain", "--untracked-files=normal"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);
    Some(RepoStatus { path: path.to_string(), name, branch, dirty })
}

pub fn parse_git_head(content: &str) -> String {
    let s = content.trim();
    if let Some(r) = s.strip_prefix("ref:") {
        let r = r.trim();
        r.strip_prefix("refs/heads/").unwrap_or(r).to_string()
    } else if s.len() >= 7 {
        s[..7].to_string()
    } else {
        "HEAD".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_git_head() {
        assert_eq!(parse_git_head("ref: refs/heads/main\n"), "main");
        assert_eq!(parse_git_head("ref: refs/heads/feat/glass-board\n"), "feat/glass-board");
        assert_eq!(parse_git_head("b1de8f2349a01234567890"), "b1de8f2");
        assert_eq!(parse_git_head(""), "HEAD");
    }
}
