//! Conversations of sessions on other machines. herdr-core runs a small shell script there that
//! finds the agent's transcript or gives what is new in it, and a copy grows here for as long as
//! Karas runs. Everything that reads transcripts reads that copy.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use parking_lot::Mutex;

use crate::herdr::core_setup::has_ended;
use crate::herdr::HerdrPane;
use crate::sessions::open_session::session_of;
use crate::transcript::{Found, Places, pick_transcript};

/// Of a longer transcript only its first line and this much of its end are copied.
const MAX_COPY: u64 = 16 * 1024 * 1024;
/// What one call gives at most; herdr-core keeps 8 MB of what a program writes.
const CHUNK: u64 = 6 * 1024 * 1024;
/// An agent goes on in another file after `/new`, so it is looked for again after this long.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// Prints the home, the temporary folder and the folder `$1`, without links, and then which
/// transcripts the process `$2` has open.
const PLACES: &str = r#"cd && pwd -P
(cd "${TMPDIR:-/tmp}" && pwd -P)
(cd "$1" 2>/dev/null && pwd -P) || printf '%s\n' "$1"
if [ -d "/proc/$2/fd" ]; then
  ls -l "/proc/$2/fd" 2>/dev/null | sed -n 's/^.* -> \(.*\.jsonl\)$/\1/p'
elif [ "$2" -gt 0 ]; then
  PATH=$PATH:/usr/sbin lsof -a -p "$2" -Fn 2>/dev/null | sed -n 's/^n\(.*\.jsonl\)$/\1/p'
fi
exit 0"#;

/// Prints the last written files called `$2` up to `$1` levels down in the folders after it: a
/// line with a byte 1, when it was written and its path, and then how it begins.
const LIST: &str = r#"depth=$1; name=$2; shift 2
for dir; do
  [ -d "$dir" ] || continue
  find "$dir" -maxdepth "$depth" -name "$name" -type f -exec ls -t {} + | head -n 20 |
  while IFS= read -r file; do
    at=$(stat -c %Y "$file" 2>/dev/null || stat -f %m "$file") || continue
    printf '\001%s %s\n' "$at" "$file"
    head -n 6 "$file" | head -c 65536
    echo
  done
done"#;

/// Prints the inode and size of `$1` and where what follows begins, and then its bytes from `$3`
/// on, `$5` at most. If it is no longer the file with the inode `$2` it begins anew, and with its
/// first line if that leaves out more than its last `$4` bytes.
const READ: &str = r#"set -- "$@" $(ls -dniL "$1" | awk '{print $1, $6; exit}')
[ $# -eq 7 ] || exit 1
from=$3
if [ "$6" != "$2" ] || [ "$7" -lt "$3" ]; then
  from=0
  [ "$7" -gt "$4" ] && from=$(($7 - $4))
  echo "$6 $7 $from"
  [ "$from" -gt 0 ] && head -n 1 "$1"
else
  echo "$6 $7 $from"
fi
left=$(($7 - from)); [ "$left" -gt "$5" ] && left=$5
[ "$left" -gt 0 ] && tail -c +$((from + 1)) "$1" | head -c "$left"
exit 0"#;

/// Runs a script on the machine with these arguments and gives what it printed.
pub type Run<'a> = &'a dyn Fn(&str, &[&str]) -> Result<Vec<u8>>;

/// The copies of this run, by the address of their terminal.
#[derive(Default)]
pub struct Mirrors {
    folder: Mutex<Option<PathBuf>>,
    copies: Mutex<HashMap<String, Arc<Mutex<Copy>>>>,
}

#[derive(Default)]
struct Copy {
    /// The transcript over there, and when it was looked for.
    from: Option<PathBuf>,
    looked: Option<Instant>,
    inode: u64,
    /// How much of the transcript was read.
    offset: u64,
    here: Option<PathBuf>,
}

impl Drop for Mirrors {
    fn drop(&mut self) {
        self.clear();
    }
}

/// What the folders of copies are called, followed by the process they belong to.
const FOLDER: &str = "karas-far-";

/// A folder for what was copied from another computer, which only this user may read.
pub fn make_folder() -> Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let name = format!("{FOLDER}{}-{}", std::process::id(), uuid::Uuid::new_v4());
    let new = std::env::temp_dir().join(name);
    fs::DirBuilder::new().mode(0o700).create(&new)?;
    Ok(new)
}

/// Removes the copies of a Karas that was ended before it could do so itself.
pub fn remove_left_behind() {
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let owner = name.to_str().and_then(|n| n.strip_prefix(FOLDER)?.split_once('-')?.0.parse().ok());
        if owner.is_some_and(has_ended) && let Err(err) = fs::remove_dir_all(entry.path()) {
            log::warn!("old copies of conversations can't be removed: {err}");
        }
    }
}

impl Mirrors {
    /// Removes every copy.
    pub fn clear(&self) {
        self.copies.lock().clear();
        if let Some(folder) = self.folder.lock().take() {
            let _ = fs::remove_dir_all(folder);
        }
    }

    pub fn look_again(&self, address: &str) {
        let copy = self.copies.lock().get(address).cloned();
        if let Some(copy) = copy {
            copy.lock().looked = None;
        }
    }

    /// Brings the copy of `pane`'s transcript up to date. Gives where it is here and where the
    /// transcript is there, or `None` if there is none. While the machine can't be reached the
    /// copy stays as it is.
    pub fn update(&self, pane: &HerdrPane, run: Run) -> Option<(PathBuf, PathBuf)> {
        let copy = self.copies.lock().entry(pane.address.clone()).or_default().clone();
        let mut copy = copy.lock();
        if pane.cut_off.is_none()
            && let Err(err) = self.bring_up(&mut copy, pane, run)
        {
            log::warn!("the conversation of {} can't be read: {err:#}", pane.address);
        }
        Some((copy.here.clone()?, copy.from.clone()?))
    }

    fn bring_up(&self, copy: &mut Copy, pane: &HerdrPane, run: Run) -> Result<()> {
        if copy.looked.is_none_or(|at| at.elapsed() > LOOK_AGAIN) {
            let found = find(pane, run)?;
            copy.looked = Some(Instant::now());
            // Not found again, an agent that has ended still has its conversation.
            if found.is_some() && found != copy.from {
                self.forget(copy);
                copy.from = found;
            }
        }
        let Some(from) = copy.from.clone() else { return Ok(()) };
        let from = from.to_str().context("its name isn't UTF-8")?;
        loop {
            let (inode, offset) = (copy.inode.to_string(), copy.offset.to_string());
            let limits = (MAX_COPY.to_string(), CHUNK.to_string());
            let out = run(READ, &[from, &inode, &offset, &limits.0, &limits.1])?;
            let part = Part::parse(&out)?;
            if part.inode != copy.inode || part.size < copy.offset {
                self.forget(copy);
                copy.inode = part.inode;
                copy.offset = part.from;
            }
            let here = match &copy.here {
                Some(here) => here.clone(),
                None => self.new_file()?,
            };
            OpenOptions::new().append(true).open(&here)?.write_all(part.bytes)?;
            copy.here = Some(here);
            copy.offset += part.advance;
            if copy.offset >= part.size || part.advance == 0 {
                return Ok(());
            }
        }
    }

    fn forget(&self, copy: &mut Copy) {
        if let Some(here) = copy.here.take() {
            let _ = fs::remove_file(here);
        }
        (copy.inode, copy.offset) = (0, 0);
    }

    /// Every copy that begins anew gets another name, so nobody takes it for the one before.
    fn new_file(&self) -> Result<PathBuf> {
        use std::os::unix::fs::OpenOptionsExt;
        let mut folder = self.folder.lock();
        let folder = match &*folder {
            Some(folder) => folder.clone(),
            None => folder.insert(make_folder()?).clone(),
        };
        let file = folder.join(format!("{}.jsonl", uuid::Uuid::new_v4()));
        let _: File = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&file)?;
        Ok(file)
    }
}

/// What `READ` printed.
struct Part<'a> {
    inode: u64,
    size: u64,
    from: u64,
    /// How much further this gets in the transcript.
    advance: u64,
    bytes: &'a [u8],
}

impl<'a> Part<'a> {
    fn parse(out: &'a [u8]) -> Result<Self> {
        let end = out.iter().position(|&b| b == b'\n').context("no answer")?;
        let head = std::str::from_utf8(&out[..end])?;
        let numbers: Vec<u64> = head.split(' ').map(str::parse).collect::<Result<_, _>>()?;
        let [inode, size, from] = numbers[..] else { bail!("unexpected answer {head:?}") };
        let bytes = &out[end + 1..];
        // The first line in front of the end doesn't count.
        let left = size.saturating_sub(from).min(CHUNK);
        let advance = left.min(bytes.len() as u64);
        Ok(Self { inode, size, from, advance, bytes })
    }
}

fn find(pane: &HerdrPane, run: Run) -> Result<Option<PathBuf>> {
    let out = String::from_utf8(run(PLACES, &[&pane.cwd, &pane.pid.to_string()])?)?;
    let lines: Vec<&str> = out.lines().collect();
    let [home, tmp, cwd, open @ ..] = &lines[..] else { bail!("unexpected places {out:?}") };
    // Of several sessions in one folder nothing else tells for certain whose is whose.
    if let Some(own) = open.iter().map(Path::new).find(|path| session_of(path).is_some()) {
        return Ok(Some(own.to_path_buf()));
    }
    let places = Places { home: Path::new(home), tmp: Path::new(tmp), cwd: Path::new(cwd) };
    pick_transcript(pane, &places, |depth, name, folders| {
        let folders = folders.iter().filter_map(|f| f.to_str());
        let depth = depth.to_string();
        let args: Vec<&str> = [depth.as_str(), name].into_iter().chain(folders).collect();
        Ok(listed(&run(LIST, &args)?))
    })
}

fn listed(out: &[u8]) -> Vec<Found> {
    let parts = out.split(|&b| b == 1).filter_map(|part| {
        let text = String::from_utf8_lossy(part);
        let (head, begins) = text.split_once('\n')?;
        let (at, path) = head.split_once(' ')?;
        Some(Found {
            path: PathBuf::from(path),
            // To the end of that second.
            written_ms: at.parse::<i64>().ok()? * 1000 + 999,
            head: begins.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect(),
        })
    });
    parts.collect()
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn a_far_transcript_is_found_and_followed() {
        const USUAL: &str = "/usr/bin:/bin";
        follow_with("/bin/sh", USUAL);
        // As on Debian, with its tools where there are any.
        follow_with("/bin/dash", USUAL);
        follow_with("/bin/dash", &format!("/opt/homebrew/opt/coreutils/libexec/gnubin:{USUAL}"));
    }

    #[test]
    fn only_copies_nobody_uses_anymore_are_removed() {
        let mut ended = Command::new("/usr/bin/true").spawn().unwrap();
        ended.wait().unwrap();
        let folder = |pid: u32| {
            let folder = std::env::temp_dir().join(format!("{FOLDER}{pid}-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&folder).unwrap();
            folder
        };
        let (old, used) = (folder(ended.id()), folder(std::process::id()));
        remove_left_behind();
        assert!(!old.exists() && used.exists());
        fs::remove_dir(used).unwrap();
    }

    fn follow_with(shell: &str, tools: &str) {
        let home = std::env::temp_dir().join(format!("karas far {}", uuid::Uuid::new_v4()));
        let work = home.join("work");
        let folder = home.join(".omp/agent/sessions/-work");
        fs::create_dir_all(&work).unwrap();
        fs::create_dir_all(folder.join("nested")).unwrap();
        // Another temporary folder than the one this home is in.
        fs::create_dir_all(home.join("tmp")).unwrap();
        let run = |script: &str, args: &[&str]| {
            let mut sh = Command::new(shell);
            sh.args(["-c", script, "sh"]).args(args).env("PATH", tools);
            let out = sh.env("HOME", &home).env("TMPDIR", home.join("tmp")).output()?;
            anyhow::ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            Ok(out.stdout)
        };
        let title = |text: &str| format!("{{\"type\":\"session\",\"title\":\"{text}\"}}\n");
        let file = folder.join("a b.jsonl");
        fs::write(&file, title("Fix the parser")).unwrap();
        fs::write(folder.join("nested/sub.jsonl"), title("Fix the parser")).unwrap();
        fs::write(folder.join("later.jsonl"), title("Something else")).unwrap();
        let pane = HerdrPane {
            address: "box/t1".into(),
            agent: "omp".into(),
            cwd: work.to_string_lossy().into_owned(),
            title: "Fix the parser".into(),
            ..Default::default()
        };

        let mirrors = Mirrors::default();
        let (here, from) = mirrors.update(&pane, &run).unwrap();
        assert_eq!(from.file_name(), file.file_name());
        let add = |text: &str| {
            OpenOptions::new().append(true).open(&file).unwrap().write_all(text.as_bytes()).unwrap();
        };
        add("one\n");
        add("tw");
        mirrors.update(&pane, &run).unwrap();
        add("o\n");
        assert_eq!(mirrors.update(&pane, &run).unwrap().0, here);
        assert_eq!(fs::read(&here).unwrap(), fs::read(&file).unwrap());

        // Out of reach the copy stays.
        let gone = |_: &str, _: &[&str]| bail!("no line");
        assert_eq!(mirrors.update(&pane, &gone).unwrap().0, here);

        // Replaced by a long one: its first line and its end.
        let long = format!("{}{}last\n", title("Fix the parser"), "a line\n".repeat(3_000_000));
        fs::write(folder.join("new"), &long).unwrap();
        fs::rename(folder.join("new"), &file).unwrap();
        let (anew, _) = mirrors.update(&pane, &run).unwrap();
        let copied = fs::read_to_string(&anew).unwrap();
        assert!(anew != here && !here.exists());
        assert!(copied.starts_with(&title("Fix the parser")) && copied.ends_with("a line\nlast\n"));
        assert_eq!(copied.len() as u64, MAX_COPY + title("Fix the parser").len() as u64);

        // What its agent has open is its own, whatever it is called.
        let open = folder.join(format!("2027_{}.jsonl", uuid::Uuid::new_v4()));
        fs::write(&open, title("Another")).unwrap();
        let mut agent = Command::new("/usr/bin/tail").arg("-f").arg(&open).stdout(Stdio::null()).spawn().unwrap();
        let pane = HerdrPane { pid: agent.id().into(), ..pane };
        mirrors.look_again(&pane.address);
        // It may only be starting.
        let since = Instant::now();
        let own = loop {
            let (_, from) = mirrors.update(&pane, &run).unwrap();
            if from.file_name() == open.file_name() || since.elapsed() > Duration::from_secs(5) {
                break from;
            }
            mirrors.look_again(&pane.address);
        };
        agent.kill().unwrap();
        agent.wait().unwrap();
        assert_eq!(own.file_name(), open.file_name());

        drop(mirrors);
        assert!(!anew.exists());
        fs::remove_dir_all(&home).unwrap();
    }
}
