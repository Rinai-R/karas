//! Which programs on this computer wait for connections, and which of them belong to a session.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};

use crate::platform::{Listener, folders_of, listeners, processes};

/// Programs whose ports are for themselves alone, as well as those of this process.
const OURS: [&str; 5] = ["Karas", "Karas Dev", "karas-gpui", "herdr-core", "hc"];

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
    let mut all = listeners().context("what listens isn't known")?;
    all.retain(|l| !l.is_ours());
    if all.is_empty() {
        return Ok(BTreeMap::new());
    }
    let family = root.map(family_of).transpose()?.unwrap_or_default();
    let pids: Vec<i32> = all.iter().map(|l| l.pid).collect();
    let folders = folders_of(&pids).context("the folders of programs aren't known")?;
    let is_near = |at: &Path| folder.is_some_and(|folder| at.starts_with(folder));
    let near: HashSet<i32> = folders.into_iter().filter(|(_, at)| is_near(at)).map(|(pid, _)| pid).collect();
    let of_it = all.into_iter().filter(|l| family.contains(&l.pid) || near.contains(&l.pid));
    Ok(of_it.map(|l| (l.port, l.program)).collect())
}

/// A process and all it started, as far as they are still its children.
fn family_of(root: i32) -> Result<HashSet<i32>> {
    let text = processes().context("the processes aren't known")?;
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for line in text.lines() {
        let mut numbers = line.split_whitespace().map(|n| n.parse::<i32>());
        if let (Some(Ok(pid)), Some(Ok(parent))) = (numbers.next(), numbers.next()) {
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
    fn karas_and_its_core_are_told_from_other_programs() {
        let of = |program: &str| Listener { pid: 9, program: program.into(), port: 1 };
        assert!(of("Karas Dev").is_ours() && of("hc").is_ours() && !of("node").is_ours());
    }

    #[test]
    fn a_port_of_this_process_is_its_own() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(listeners().unwrap().iter().any(|l| l.port == port && l.is_ours()));
    }
}
