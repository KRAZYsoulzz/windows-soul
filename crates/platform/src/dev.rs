//! Developer utilities: live localhost listening TCP ports radar (`GetExtendedTcpTable`)
//! and local Git repository branch/dirty status.
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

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

fn is_dev_port(port: u16) -> bool {
    matches!(port, 80 | 443 | 1433 | 3000..=9999 | 11434 | 27017)
}

fn record_dev_port<F>(seen: &mut HashMap<u16, DevPort>, raw_port: u32, pid: u32, resolve_name: F)
where
    F: FnOnce(u32) -> String,
{
    let port = u16::from_be((raw_port & 0xFFFF) as u16);
    if !is_dev_port(port) || pid <= 4 {
        return;
    }
    seen.entry(port).or_insert_with(|| DevPort { port, pid, process: resolve_name(pid) });
}

fn process_label(pid: u32) -> String {
    crate::util::process_path(pid).map(|p| crate::util::file_stem(&p)).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("PID {pid}"))
}

/// Inspect active IPv4 and IPv6 listening TCP ports in common developer ranges (80, 443, 1433, 3000..=9999, 11434, 27017).
pub fn dev_ports() -> Vec<DevPort> {
    let mut seen: HashMap<u16, DevPort> = HashMap::new();
    unsafe {
        let mut size = 0u32;
        let _ = GetExtendedTcpTable(None, &mut size, true, AF_INET.0 as u32, TCP_TABLE_OWNER_PID_LISTENER, 0);
        if size > 0 && size <= 4 * 1024 * 1024 {
            let mut buf = vec![0u8; size as usize];
            if GetExtendedTcpTable(Some(buf.as_mut_ptr() as _), &mut size, true, AF_INET.0 as u32, TCP_TABLE_OWNER_PID_LISTENER, 0) == 0 {
                let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
                let rows = std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
                for row in rows {
                    record_dev_port(&mut seen, row.dwLocalPort, row.dwOwningPid, process_label);
                }
            }
        }

        let mut size6 = 0u32;
        let _ = GetExtendedTcpTable(None, &mut size6, true, AF_INET6.0 as u32, TCP_TABLE_OWNER_PID_LISTENER, 0);
        if size6 > 0 && size6 <= 4 * 1024 * 1024 {
            let mut buf6 = vec![0u8; size6 as usize];
            if GetExtendedTcpTable(Some(buf6.as_mut_ptr() as _), &mut size6, true, AF_INET6.0 as u32, TCP_TABLE_OWNER_PID_LISTENER, 0) == 0 {
                let table6 = &*(buf6.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
                let rows6 = std::slice::from_raw_parts(table6.table.as_ptr(), table6.dwNumEntries as usize);
                for row in rows6 {
                    record_dev_port(&mut seen, row.dwLocalPort, row.dwOwningPid, process_label);
                }
            }
        }
    }
    let mut out: Vec<_> = seen.into_values().collect();
    out.sort_by_key(|p| p.port);
    out
}

/// Resolve the path to `HEAD` for both standard `.git` directories and worktree/submodule `.git` files containing `gitdir:`.
pub fn resolve_git_head(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else if dot_git.is_file() {
        let content = std::fs::read_to_string(&dot_git).ok()?;
        let target = content.lines().find_map(|l| l.trim().strip_prefix("gitdir:"))?.trim();
        if target.is_empty() {
            return None;
        }
        let target_path = Path::new(target);
        if target_path.is_absolute() {
            target_path.to_path_buf()
        } else {
            root.join(target_path)
        }
    } else {
        return None;
    };
    let head = git_dir.join("HEAD");
    head.is_file().then_some(head)
}

/// Read branch name from `.git/HEAD` (including worktree/submodule `gitdir:` pointers) without spawning a process, plus quick dirty file count via headless `git status`.
pub fn repo_status(path: &str) -> Option<RepoStatus> {
    let root = Path::new(path);
    let head_path = resolve_git_head(root)?;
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

    #[test]
    fn resolves_standard_and_worktree_gitdir() {
        let base = std::env::temp_dir().join(format!("soul-dev-gitdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        // Standard .git directory
        let std_repo = base.join("standard");
        std::fs::create_dir_all(std_repo.join(".git")).unwrap();
        std::fs::write(std_repo.join(".git").join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let std_head = resolve_git_head(&std_repo).expect("standard .git/HEAD");
        assert_eq!(parse_git_head(&std::fs::read_to_string(std_head).unwrap()), "main");

        // Relative gitdir: pointer (worktree / submodule)
        let actual_rel = base.join("main-git").join("worktrees").join("wt-rel");
        std::fs::create_dir_all(&actual_rel).unwrap();
        std::fs::write(actual_rel.join("HEAD"), "ref: refs/heads/feat/rel\n").unwrap();
        let wt_rel = base.join("wt-rel");
        std::fs::create_dir_all(&wt_rel).unwrap();
        std::fs::write(wt_rel.join(".git"), "gitdir: ../main-git/worktrees/wt-rel\n").unwrap();
        let rel_head = resolve_git_head(&wt_rel).expect("relative gitdir HEAD");
        assert_eq!(parse_git_head(&std::fs::read_to_string(rel_head).unwrap()), "feat/rel");

        // Absolute gitdir: pointer
        let actual_abs = base.join("main-git").join("worktrees").join("wt-abs");
        std::fs::create_dir_all(&actual_abs).unwrap();
        std::fs::write(actual_abs.join("HEAD"), "ref: refs/heads/feat/abs\n").unwrap();
        let wt_abs = base.join("wt-abs");
        std::fs::create_dir_all(&wt_abs).unwrap();
        std::fs::write(wt_abs.join(".git"), format!("gitdir: {}\n", actual_abs.display())).unwrap();
        let abs_head = resolve_git_head(&wt_abs).expect("absolute gitdir HEAD");
        assert_eq!(parse_git_head(&std::fs::read_to_string(abs_head).unwrap()), "feat/abs");

        // Invalid .git file
        let bad = base.join("bad");
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(bad.join(".git"), "not a gitdir pointer").unwrap();
        assert!(resolve_git_head(&bad).is_none());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn merges_dual_stack_ports_once() {
        let mut seen = HashMap::new();
        let p3000 = 3000u16.to_be() as u32;
        let p5173 = 5173u16.to_be() as u32;
        record_dev_port(&mut seen, p3000, 1234, |_| "node".into());
        // Same port on IPv6 should not duplicate
        record_dev_port(&mut seen, p3000, 1234, |_| "node".into());
        // IPv6-only Vite server
        record_dev_port(&mut seen, p5173, 5678, |_| "vite".into());
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[&3000].process, "node");
        assert_eq!(seen[&5173].process, "vite");
    }
}
