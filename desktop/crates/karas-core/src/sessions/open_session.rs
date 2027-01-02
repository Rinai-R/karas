//! Which session a running omp or Pi is in, going by the file it has open. Its terminal's label
//! may be of an earlier one: nothing renews it if the agent was started without an extension
//! that does.

use std::path::Path;

use crate::platform::{has_ended, open_files};

/// What is known of the session a process is in.
pub(crate) enum Told {
    Is(String),
    /// It has none open, as with an agent that opens it only to add to it.
    None,
    /// The system doesn't say which files it has open.
    Untold,
}

pub(crate) fn of_process(pid: i32) -> Told {
    let Some(mut files) = open_files(pid) else { return Told::Untold };
    files.find_map(|path| session_of(&path)).map_or(Told::None, Told::Is)
}

/// Whether the label of a terminal is of the agent that is in it now, going by the process that
/// wrote it. One that was ended without a word leaves its label behind.
pub(crate) fn is_of_now(writer: &str) -> bool {
    writer.parse().is_ok_and(|pid| pid > 0 && !has_ended(pid))
}

/// The id in `sessions/<folder>/<time>_<id>.jsonl`. Files of subagents are named otherwise, and one
/// kept elsewhere isn't found by this id.
fn session_of(path: &Path) -> Option<String> {
    let (_, id) = path.file_name()?.to_str()?.strip_suffix(".jsonl")?.rsplit_once('_')?;
    let kept = path.parent()?.parent()?.ends_with("agent/sessions");
    (kept && uuid::Uuid::parse_str(id).is_ok()).then(|| id.to_owned())
}
