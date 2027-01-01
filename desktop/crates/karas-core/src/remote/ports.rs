//! Which programs on this computer wait for connections, and which of them belong to a session.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

/// Programs whose ports are for themselves alone, as well as those of this process.
const OURS: [&str; 5] = ["Karas", "Karas Dev", "karas-gpui", "herdr-core", "hc"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Listener {
    pub pid: i32,
    pub program: String,
    pub port: u16,
}

/// Those of the user's own programs.
pub(super) fn listeners() -> Result<Vec<Listener>> {
    let mut lsof = Command::new("/usr/sbin/lsof");
    let out = lsof.args(["-nP", "-w", "+c0", "-iTCP", "-sTCP:LISTEN", "-Fpcn"]).output();
    // It ends with an error if there are none.
    Ok(read(&String::from_utf8_lossy(&out.context("lsof can't be run")?.stdout)))
}

fn read(text: &str) -> Vec<Listener> {
    let (mut pid, mut program) = (0, String::new());
    let mut found: Vec<Listener> = Vec::new();
    for line in text.lines().filter(|line| line.is_char_boundary(1)) {
        match line.split_at(1) {
            ("p", value) => pid = value.parse().unwrap_or(0),
            // Characters such as spaces are written as `\x20`.
            ("c", value) => program = value.replace("\\x20", " "),
            ("n", value) => {
                let port = value.rsplit_once(':').and_then(|(_, port)| port.parse().ok());
                let Some(port) = port else { continue };
                let new = Listener { pid, program: program.clone(), port };
                if !found.contains(&new) {
                    found.push(new);
                }
            }
            _ => {}
        }
    }
    found
}

impl Listener {
    /// Whether it is Karas or its core.
    pub fn is_ours(&self) -> bool {
        self.pid.unsigned_abs() == std::process::id() || OURS.contains(&self.program.as_str())
    }
}

/// What runs in a session's terminal or in its folder, by port. What an agent starts in the
/// background is often no child of it anymore, and then only its folder tells. `folder` is `None` if
/// it is too wide to tell anything.
pub(super) fn of_session(root: Option<i32>, folder: Option<&Path>) -> Result<BTreeMap<u16, String>> {
    let mut all = listeners()?;
    all.retain(|l| !l.is_ours());
    if all.is_empty() {
        return Ok(BTreeMap::new());
    }
    let family = root.map(family_of).transpose()?.unwrap_or_default();
    let pids: Vec<String> = all.iter().map(|l| l.pid.to_string()).collect();
    let out = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-w", "-a", "-d", "cwd", "-p", &pids.join(","), "-Fpn"])
        .output()
        .context("lsof can't be run")?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut pid = 0;
    let mut near = HashSet::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.parse().unwrap_or(0);
        } else if let Some(at) = line.strip_prefix('n')
            && folder.is_some_and(|folder| Path::new(at).starts_with(folder))
        {
            near.insert(pid);
        }
    }
    let of_it = all.into_iter().filter(|l| family.contains(&l.pid) || near.contains(&l.pid));
    Ok(of_it.map(|l| (l.port, l.program)).collect())
}

/// A process and all it started, as far as they are still its children.
fn family_of(root: i32) -> Result<HashSet<i32>> {
    let out = Command::new("/bin/ps").args(["-axo", "pid=,ppid="]).output().context("ps can't be run")?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for line in text.lines() {
        let mut numbers = line.split_whitespace().filter_map(|n| n.parse::<i32>().ok());
        if let (Some(pid), Some(parent)) = (numbers.next(), numbers.next()) {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut family = HashSet::new();
    let mut next = vec![root];
    while let Some(pid) = next.pop() {
        if family.insert(pid) {
            next.extend(children.remove(&pid).unwrap_or_default());
        }
    }
    Ok(family)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_listens_is_read_with_its_program() {
        let text = "p12\ncnode\nf20\nn127.0.0.1:5173\nf21\nn[::1]:5173\nf22\nn*:24678\np9\ncKaras\\x20Dev\nf3\nn*:47821\n";
        let of = |pid, program: &str, port| Listener { pid, program: program.into(), port };
        let read = read(text);
        assert_eq!(read, [of(12, "node", 5173), of(12, "node", 24678), of(9, "Karas Dev", 47821)]);
        assert_eq!(read.iter().map(Listener::is_ours).collect::<Vec<_>>(), [false, false, true]);
    }

    #[test]
    fn a_port_of_this_process_is_its_own() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(listeners().unwrap().iter().any(|l| l.port == port && l.is_ours()));
    }
}
