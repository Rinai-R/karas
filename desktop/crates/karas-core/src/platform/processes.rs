//! What is known of other processes on Linux and Windows, told as `ps` does on macOS. That of Linux
//! has the share of a processor since a process was started, and not what it takes now.

use std::io;
use std::time::Duration;

use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub(super) fn look_at(which: ProcessesToUpdate, what: ProcessRefreshKind) -> io::Result<System> {
    let mut system = System::new().map_err(io::Error::other)?;
    system.refresh_processes_specifics(which, true, what.without_tasks());
    Ok(system)
}

/// All processes, a line each with its id, its parent's, how long it has run, the share of a
/// processor it takes and its command line.
pub(crate) fn processes() -> io::Result<String> {
    /// How long it is looked at what they take.
    const WHILE: Duration = Duration::from_millis(500);
    let what = ProcessRefreshKind::nothing().with_cpu().with_cmd(UpdateKind::OnlyIfNotSet);
    let mut system = look_at(ProcessesToUpdate::All, what)?;
    std::thread::sleep(WHILE);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what.without_tasks());
    let line = |process: &Process| {
        let words: Vec<_> = process.cmd().iter().map(|word| word.to_string_lossy()).collect();
        // That of someone else's may not be told.
        let command = if words.is_empty() { process.name().to_string_lossy().into_owned() } else { words.join(" ") };
        let command = command.replace(['\r', '\n'], " ");
        let parent = parent_of(&system, process);
        format!(
            "{} {parent} {} {:.1} {command}\n",
            process.pid(),
            etime(process.run_time()),
            process.cpu_usage()
        )
    };
    Ok(system.processes().values().map(line).collect())
}

/// All processes, each with its parent.
pub(crate) fn parents() -> io::Result<Vec<(i32, i32)>> {
    let system = look_at(ProcessesToUpdate::All, ProcessRefreshKind::nothing())?;
    let pair = |process: &Process| {
        Some((process.pid().as_u32().try_into().ok()?, parent_of(&system, process).try_into().ok()?))
    };
    Ok(system.processes().values().filter_map(pair).collect())
}

/// Zero if it has none. On Windows another process may have the number of a parent that is gone.
fn parent_of(system: &System, process: &Process) -> u32 {
    let parent = process.parent().and_then(|pid| system.process(pid));
    let parent = parent.filter(|parent| parent.start_time() <= process.start_time());
    parent.map_or(0, |parent| parent.pid().as_u32())
}

/// How long a process has run, as `ps` writes it.
pub(crate) fn age_of(pid: &str) -> Option<String> {
    let pid = Pid::from_u32(pid.parse().ok()?);
    let system = look_at(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::nothing()).ok()?;
    Some(etime(system.process(pid)?.run_time()))
}

fn etime(seconds: u64) -> String {
    let (minutes, hours, days) = (seconds / 60, seconds / 3600, seconds / 86_400);
    format!("{days}-{:02}:{:02}:{:02}", hours % 24, minutes % 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{command, end_all, has_ended, set_apart};

    #[test]
    fn a_process_is_found_with_its_parent_until_it_ends() {
        let (program, args): (_, &[&str]) =
            if cfg!(windows) { ("ping.exe", &["-n", "30", "127.0.0.1"]) } else { ("sleep", &["30.0001"]) };
        let mut sleeps = command(program);
        set_apart(&mut sleeps);
        let mut child = sleeps.args(args).stdout(std::process::Stdio::null()).spawn().unwrap();
        let (pid, own) = (child.id(), std::process::id());
        let all = processes().unwrap();
        let line = all.lines().find(|line| line.starts_with(&format!("{pid} {own} "))).expect("the child");
        assert!(line.ends_with(args.last().unwrap()), "{line}");
        assert!(parents().unwrap().contains(&(pid as i32, own as i32)));
        assert!(!has_ended(pid as i32) && age_of(&pid.to_string()).is_some());
        end_all(&mut child);
        child.wait().unwrap();
        assert!(has_ended(pid as i32));
    }
}
