//! How the files of a repository are at some moment, as a tree of git's, so that what changed since
//! can be shown even once it is committed.
//!
//! Git works on a copy of the index and writes its objects into a folder of Karas. Nothing of the
//! user's is written: not the index, no object, no ref, no stash. No program that the repository's
//! settings name runs either: hooks, watchers of files, and filters, of which Git LFS would write
//! into the repository. What such a filter takes care of is left out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail, ensure};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::platform::{command, create_private_dir_all, path_of, size_on_disk};

/// Why it isn't known how the files were.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// It took too long.
    Slow,
    /// There are too many files that git doesn't know.
    Many,
    /// Karas wasn't open, or this began before Karas took note of it.
    Unseen,
    /// The session hadn't touched this repository before.
    New,
    /// What was written down is gone, or its history was cleaned away.
    Gone,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub tree: String,
    /// Files were left out because a filter such as that of Git LFS takes care of them.
    pub leaves_out: bool,
}

/// A file that differs between two trees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    pub rel: String,
    /// `A`, `D`, `M` or `T`, as git has it.
    pub status: char,
    pub added: usize,
    pub removed: usize,
    /// What it was, as git names it. Only zeros if it wasn't there.
    pub from: String,
}

/// Where trees are kept, a folder for each worktree.
pub struct Snapshots {
    pub(super) dir: PathBuf,
    pub(super) limit: Duration,
    pub(super) most_new: usize,
    /// How many bytes all of them may take.
    pub(super) room: u64,
    /// One at a time in each worktree.
    busy: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
}

/// A file git doesn't know is left out if it is bigger.
const BIG: u64 = 8 * 1024 * 1024;
/// A folder is only cleaned up once it takes as much.
const WORTH_CLEANING: u64 = 64 * 1024 * 1024;
const CLEANING: Duration = Duration::from_secs(60);

struct Repo {
    root: PathBuf,
    git_dir: PathBuf,
    /// Where its objects are.
    objects: PathBuf,
    /// The folder of Karas for it.
    own: PathBuf,
}

impl Snapshots {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            limit: Duration::from_secs(5),
            most_new: 20_000,
            room: 512 * 1024 * 1024,
            busy: Mutex::default(),
        }
    }

    fn turn(&self, root: &Path) -> Arc<Mutex<()>> {
        self.busy.lock().entry(root.to_path_buf()).or_default().clone()
    }

    fn own(&self, root: &Path) -> PathBuf {
        let sum = Sha256::digest(root.as_os_str().as_encoded_bytes());
        self.dir.join(sum[..10].iter().map(|b| format!("{b:02x}")).collect::<String>())
    }

    /// The files of the worktree at `root` as they are now, with those git doesn't know yet but
    /// without those it ignores.
    pub fn take(&self, root: &Path) -> Result<Taken, Why> {
        let turn = self.turn(root);
        let _turn = turn.lock();
        let until = Instant::now() + self.limit;
        let taken = self.open(root, until).and_then(|repo| {
            self.write(&repo, until).or_else(|err| {
                if Instant::now() >= until || err.is::<Why>() {
                    return Err(err);
                }
                // A file went while it was read, or what the index names was cleaned away.
                log::info!("{} is read once more: {err:#}", root.display());
                fs::remove_file(repo.index()).ok();
                self.write(&repo, until)
            })
        });
        taken.map_err(|err| {
            let why = match err.downcast_ref::<Why>() {
                Some(why) => *why,
                None if Instant::now() >= until => Why::Slow,
                None => Why::Failed,
            };
            log::warn!("how {} is can't be noted: {err:#}", root.display());
            why
        })
    }

    fn open(&self, root: &Path, until: Instant) -> Result<Repo> {
        let args = ["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir", "--show-object-format"];
        let out = run(git(root).args(args), &[], until)?;
        let mut lines = out.split(|b| *b == b'\n').map(|line| path_of(line));
        let mut next = || lines.next().filter(|l| !l.as_os_str().is_empty()).context("git doesn't say where it is");
        let (git_dir, common, format) = (next()?, next()?, next()?.to_string_lossy().into_owned());
        let own = self.own(root);
        if !own.join("root").is_file() {
            create_private_dir_all(&own.join("objects"))?;
            fs::create_dir_all(own.join("refs"))?;
            fs::write(own.join("HEAD"), "ref: refs/heads/none\n")?;
            let format = match format.as_str() {
                "sha1" => "repositoryformatversion = 0\n\tbare = true\n".to_string(),
                other => format!("repositoryformatversion = 1\n\tbare = true\n[extensions]\n\tobjectformat = {other}\n"),
            };
            fs::write(own.join("config"), format!("[core]\n\t{format}"))?;
            fs::write(own.join("root"), root.as_os_str().as_encoded_bytes())?;
        }
        Ok(Repo { root: root.to_path_buf(), git_dir, objects: common.join("objects"), own })
    }

    fn write(&self, repo: &Repo, until: Instant) -> Result<Taken> {
        // Only what was killed leaves one, for nobody else is at work here.
        fs::remove_file(repo.own.join("index.lock")).ok();
        repo.copy_index()?;
        let drivers = filters(&repo.root, until)?;
        let args = ["ls-files", "-z", "-t", "-m", "-o", "--exclude-standard"];
        let out = run(repo.git(&drivers).args(args), &[], until)?;
        let mut is_new = BTreeMap::new();
        for entry in out.split(|b| *b == 0) {
            // A folder is another repository.
            if let [tag, b' ', path @ ..] = entry
                && !path.ends_with(b"/")
            {
                is_new.insert(path, *tag == b'?');
            }
        }
        if is_new.values().filter(|new| **new).count() > self.most_new {
            bail!(Why::Many);
        }
        let filtered = repo.filtered(&drivers, is_new.keys().copied(), until)?;
        let (mut there, mut gone) = (Vec::new(), Vec::new());
        let mut linked = HashMap::new();
        for (path, is_new) in is_new.iter().filter(|(path, _)| !filtered.contains(**path)) {
            let file = repo.root.join(path_of(path));
            let about = fs::symlink_metadata(&file).ok().filter(|_| !is_past_link(&repo.root, &file, &mut linked));
            let to = match about {
                None => &mut gone,
                // A folder has taken the place of a file. That of a submodule counts with its commit.
                Some(about) if about.is_dir() && !file.join(".git").exists() => &mut gone,
                // What can't be read would fail all others. It counts as it was.
                Some(about) if about.is_file() && File::open(&file).is_err() => continue,
                Some(about) if *is_new && about.len() > BIG => continue,
                Some(_) => &mut there,
            };
            to.extend_from_slice(path);
            to.push(0);
        }
        let update = |how: &[&str], paths: &[u8]| -> Result<()> {
            if !paths.is_empty() {
                run(repo.git(&drivers).args(["update-index", "-z"]).args(how).arg("--stdin"), paths, until)?;
            }
            Ok(())
        };
        update(&["--force-remove"], &gone)?;
        update(&["--add", "--remove", "--replace"], &there)?;
        let tree = text(run(repo.git(&drivers).arg("write-tree"), &[], until)?);
        Ok(Taken { tree, leaves_out: !filtered.is_empty() })
    }

    fn reader(&self, root: &Path, until: Instant) -> Result<Command> {
        Ok(self.open(root, until)?.git(&[]))
    }

    /// What differs between two trees, or between commits.
    pub fn changed(&self, root: &Path, from: &str, to: &str) -> Result<Vec<Changed>> {
        let until = Instant::now() + self.limit;
        let args = ["diff-tree", "-r", "-z", "--raw", "--numstat", "--no-abbrev", "--no-renames", from, to];
        Ok(read_changed(&run(self.reader(root, until)?.args(args), &[], until)?))
    }

    /// The same of one file, as a diff.
    pub fn diff(&self, root: &Path, from: &str, to: &str, rel: &Path) -> Result<String> {
        let until = Instant::now() + self.limit;
        let args = ["diff-tree", "-p", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", from, to, "--"];
        Ok(text_of(run(self.reader(root, until)?.args(args).arg(rel), &[], until)?))
    }

    /// Lets go of what none of `kept` needs: the trees by the worktree they are of. If that takes
    /// more than there is room for, the worktrees that weren't read for the longest time go first.
    /// Nothing outside of its own folder is touched.
    pub fn clean(&self, kept: &HashMap<PathBuf, Vec<String>>) {
        let Ok(entries) = fs::read_dir(&self.dir) else { return };
        let mut left = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let is_own = name.len() == 20 && name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit);
            // Not where a link leads.
            if !is_own || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let own = entry.path();
            let root = fs::read(own.join("root")).map(|root| path_of(&root));
            let Some((root, trees)) = root.ok().and_then(|root| kept.get_key_value(&root)) else {
                remove(&own);
                continue;
            };
            let turn = self.turn(root);
            let _turn = turn.lock();
            let mut size = size_of(&own);
            if size > WORTH_CLEANING.min(self.room / 2) {
                if let Err(err) = self.prune(root, trees) {
                    log::warn!("{} can't be cleaned up: {err:#}", own.display());
                }
                size = size_of(&own);
            }
            let used = fs::metadata(own.join("index")).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            left.push((used, size, own, root));
        }
        left.sort();
        let mut total: u64 = left.iter().map(|(_, size, ..)| size).sum();
        for (_, size, own, root) in left {
            if total <= self.room {
                break;
            }
            let turn = self.turn(root);
            let _turn = turn.lock();
            remove(&own);
            total -= size;
        }
    }

    fn prune(&self, root: &Path, trees: &[String]) -> Result<()> {
        let until = Instant::now() + CLEANING;
        let repo = self.open(root, until)?;
        let mut git = git(root);
        // Of its own folder, which has no refs: what the index names stays as well.
        git.arg("--git-dir").arg(&repo.own).env("GIT_ALTERNATE_OBJECT_DIRECTORIES", &repo.objects);
        run(git.args(["prune", "--expire=now", "--"]).args(trees), &[], until).map(drop)
    }
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Why {}

impl Repo {
    fn index(&self) -> PathBuf {
        self.own.join("index")
    }

    /// Git, on the copy of the index, writing to the folder of Karas, without these filters.
    fn git(&self, filters: &[String]) -> Command {
        let mut git = git(&self.root);
        git.env("GIT_INDEX_FILE", self.index())
            .env("GIT_OBJECT_DIRECTORY", self.own.join("objects"))
            .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", &self.objects)
            .env("GIT_LITERAL_PATHSPECS", "1");
        let off = filters.iter().flat_map(|name| {
            [("clean", ""), ("process", ""), ("required", "false")]
                .map(|(key, value)| (format!("filter.{name}.{key}"), value))
        });
        set(&mut git, off.collect());
        git
    }

    /// Begins with the user's own index, which knows which files are as they were committed.
    fn copy_index(&self) -> Result<()> {
        let (from, to) = (self.git_dir.join("index"), self.index());
        if to.exists() || !from.exists() {
            return Ok(());
        }
        let part = self.own.join("index.part");
        fs::copy(&from, &part)?;
        // Files as new as the index are looked at once more, which goes by its time.
        File::options().write(true).open(&part)?.set_modified(fs::metadata(&from)?.modified()?)?;
        Ok(fs::rename(&part, &to)?)
    }

    /// Those of `paths` that a filter takes care of.
    fn filtered<'a>(&self, drivers: &[String], paths: impl Iterator<Item = &'a [u8]>, until: Instant) -> Result<HashSet<Vec<u8>>> {
        let paths: Vec<u8> = paths.flat_map(|path| path.iter().copied().chain([0])).collect();
        if drivers.is_empty() || paths.is_empty() {
            return Ok(HashSet::new());
        }
        let out = run(self.git(drivers).args(["check-attr", "-z", "--stdin", "filter"]), &paths, until)?;
        let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
        let has = |value: &[u8]| drivers.iter().any(|driver| driver.as_bytes() == value);
        Ok(fields.chunks_exact(3).filter(|f| has(f[2])).map(|f| f[0].to_vec()).collect())
    }
}

/// The commit a worktree was at, and whether that is exactly how it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    /// The worktree, or the repository, was only made after that moment.
    pub is_start: bool,
}

/// What the worktree at `root` had checked out at a moment, in milliseconds, as far as its own
/// notes say.
pub fn commit_at(root: &Path, at: i64) -> Option<Commit> {
    let until = Instant::now() + Duration::from_secs(5);
    let made = fs::metadata(root.join(".git")).and_then(|m| m.created()).ok();
    let made = made.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|t| t.as_millis() as i64);
    let is_new = made.is_some_and(|made| made >= at);
    let empty = || {
        let id = run(git(root).args(["hash-object", "-t", "tree", "--stdin"]), &[], until).ok()?;
        Some(Commit { id: text(id), is_start: is_new })
    };
    let args = ["log", "-g", "--format=%H%x09%gd%x09%gs", "--date=unix", "HEAD", "--"];
    let Ok(log) = run(git(root).args(args), &[], until) else {
        // There is no commit yet.
        return run(git(root).args(["rev-parse", "--verify", "-q", "HEAD"]), &[], until).is_err().then(empty)?;
    };
    let log = text_of(log);
    let mut first = None;
    for line in log.lines() {
        let mut parts = line.splitn(3, '\t');
        let (id, when, what) = (parts.next()?, parts.next()?, parts.next()?);
        let when: i64 = when.rsplit_once("@{")?.1.strip_suffix('}')?.parse().ok()?;
        if when * 1000 <= at {
            return Some(Commit { id: id.to_string(), is_start: false });
        }
        first = Some((id, what));
    }
    let (id, what) = first?;
    if what.starts_with("commit (initial)") {
        return empty();
    }
    is_new.then(|| Commit { id: id.to_string(), is_start: true })
}

/// Reads what `git diff --raw --numstat -z` prints.
pub fn read_changed(out: &[u8]) -> Vec<Changed> {
    let mut all: Vec<Changed> = Vec::new();
    let mut at = HashMap::new();
    let mut parts = out.split(|b| *b == 0).map(String::from_utf8_lossy);
    while let Some(part) = parts.next() {
        if let Some(raw) = part.strip_prefix(':') {
            let mut fields = raw.split(' ').skip(2);
            let (from, status) = (fields.next(), fields.nth(1));
            let Some(((from, status), rel)) = from.zip(status).zip(parts.next()) else { break };
            at.insert(rel.to_string(), all.len());
            all.push(Changed {
                rel: rel.into_owned(),
                status: status.chars().next().unwrap_or('M'),
                added: 0,
                removed: 0,
                from: from.to_string(),
            });
            continue;
        }
        let mut fields = part.splitn(3, '\t');
        if let (Some(added), Some(removed), Some(rel)) = (fields.next(), fields.next(), fields.next())
            && let Some(at) = at.get(rel)
        {
            // Not numbers for what isn't text.
            (all[*at].added, all[*at].removed) = (added.parse().unwrap_or(0), removed.parse().unwrap_or(0));
        }
    }
    all
}

/// The worktree a path is in.
pub fn worktree_of(path: &Path) -> Option<PathBuf> {
    path.ancestors().find(|dir| dir.join(".git").exists()).map(Path::to_path_buf)
}

/// Git in a folder, without anything that the environment or the repository would have it do.
fn git(root: &Path) -> Command {
    let mut git = command("git");
    for name in [
        "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_NAMESPACE", "GIT_CONFIG_PARAMETERS",
    ] {
        git.env_remove(name);
    }
    git.arg("-C").arg(root).env("GIT_OPTIONAL_LOCKS", "0").env("LC_ALL", "C");
    set(&mut git, Vec::new());
    git
}

fn set(git: &mut Command, more: Vec<(String, &str)>) {
    let own = [
        ("core.fsmonitor", "false"),
        ("core.hooksPath", "/dev/null"),
        ("core.splitIndex", "false"),
        ("core.safecrlf", "false"),
    ];
    let all: Vec<_> = own.into_iter().map(|(key, value)| (key.to_string(), value)).chain(more).collect();
    git.env("GIT_CONFIG_COUNT", all.len().to_string());
    for (n, (key, value)) in all.into_iter().enumerate() {
        git.env(format!("GIT_CONFIG_KEY_{n}"), key).env(format!("GIT_CONFIG_VALUE_{n}"), value);
    }
}

/// The filters that the settings name.
fn filters(root: &Path, until: Instant) -> Result<Vec<String>> {
    let mut git = git(root);
    let args = ["config", "-z", "--name-only", "--get-regexp", r"^filter\..*\.(clean|process|smudge)$"];
    // It fails if there are none.
    let Ok(out) = run(git.args(args), &[], until) else {
        ensure!(Instant::now() < until, Why::Slow);
        return Ok(Vec::new());
    };
    let name = |key: &[u8]| {
        let key = String::from_utf8_lossy(key);
        Some(key.strip_prefix("filter.")?.rsplit_once('.')?.0.to_string())
    };
    let mut names: Vec<String> = out.split(|b| *b == 0).filter_map(name).collect();
    names.sort();
    names.dedup();
    Ok(names)
}

/// Runs git with `input`, and gives what it prints. It is ended when its time is up.
fn run(git: &mut Command, input: &[u8], until: Instant) -> Result<Vec<u8>> {
    let what = git.get_args().nth(2).unwrap_or_default().to_string_lossy().into_owned();
    let mut child = git
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("git can't be run")?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    std::thread::scope(|scope| {
        // It may end without reading all.
        scope.spawn(move || stdin.map(|mut pipe| pipe.write_all(input)));
        let out = scope.spawn(move || read_all(stdout));
        let err = scope.spawn(move || read_all(stderr));
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= until {
                child.kill().ok();
                child.wait().ok();
                bail!(Why::Slow);
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
        ensure!(status.success(), "git {what}: {}", String::from_utf8_lossy(&err).trim());
        Ok(out)
    })
}

fn read_all(pipe: Option<impl Read>) -> Vec<u8> {
    let mut all = Vec::new();
    if let Some(mut pipe) = pipe {
        pipe.read_to_end(&mut all).ok();
    }
    all
}

fn text_of(out: Vec<u8>) -> String {
    String::from_utf8(out).unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
}

fn text(out: Vec<u8>) -> String {
    text_of(out).trim().to_string()
}

/// A folder above `file` is a link by now, so git no longer has it there.
fn is_past_link(root: &Path, file: &Path, known: &mut HashMap<PathBuf, bool>) -> bool {
    let above = file.ancestors().skip(1).take_while(|dir| *dir != root);
    above.into_iter().any(|dir| {
        *known.entry(dir.to_path_buf()).or_insert_with(|| fs::symlink_metadata(dir).is_ok_and(|m| m.is_symlink()))
    })
}

fn size_of(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    let sizes = entries.flatten().map(|entry| match entry.metadata() {
        Ok(about) if about.is_dir() => size_of(&entry.path()),
        // What it takes on the disk.
        Ok(about) => size_on_disk(&about),
        Err(_) => 0,
    });
    sizes.sum()
}

fn remove(own: &Path) {
    if let Err(err) = fs::remove_dir_all(own) {
        log::warn!("{} can't be removed: {err}", own.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, link};

    struct Place {
        folder: Folder,
        snapshots: Snapshots,
    }

    impl Place {
        fn new() -> Self {
            let folder = Folder::new();
            let repo = folder.join("repo");
            fs::create_dir(&repo).unwrap();
            let snapshots = Snapshots::new(folder.join("starts"));
            let place = Self { folder, snapshots };
            place.git(&["init", "-q", "-b", "main"]);
            place.git(&["config", "user.name", "t"]);
            place.git(&["config", "user.email", "t@t"]);
            place
        }

        fn root(&self) -> PathBuf {
            self.folder.join("repo")
        }

        fn git(&self, args: &[&str]) -> String {
            self.git_in(&self.root(), args)
        }

        fn git_in(&self, dir: &Path, args: &[&str]) -> String {
            let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            text(out.stdout)
        }

        fn write(&self, file: &str, text: &str) {
            let file = self.root().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }

        fn take(&self) -> String {
            self.snapshots.take(&self.root()).unwrap().tree
        }

        /// What changed since, as `M file +1 -0`.
        fn since(&self, from: &str) -> Vec<String> {
            let changed = self.snapshots.changed(&self.root(), from, &self.take()).unwrap();
            changed.iter().map(|c| format!("{} {} +{} -{}", c.status, c.rel, c.added, c.removed)).collect()
        }

        /// Every file of the repository's own, with what is in it.
        fn own_files(&self) -> Vec<(PathBuf, Vec<u8>)> {
            fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
                for entry in fs::read_dir(dir).unwrap().flatten() {
                    match entry.file_type().unwrap().is_dir() {
                        true => walk(&entry.path(), out),
                        false => out.push((entry.path(), fs::read(entry.path()).unwrap_or_default())),
                    }
                }
            }
            let mut all = Vec::new();
            walk(&self.root(), &mut all);
            all.sort();
            all
        }
    }

    /// Nobody can read the file as long as there is what this gives.
    fn lock(file: &Path) -> Option<File> {
        #[cfg(unix)]
        {
            let none = std::os::unix::fs::PermissionsExt::from_mode(0o000);
            fs::set_permissions(file, none).unwrap();
            None
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            Some(File::options().read(true).share_mode(0).open(file).unwrap())
        }
    }

    #[test]
    fn what_changed_is_told_from_any_start_also_once_it_is_committed() {
        let p = Place::new();
        for file in ["kept", "mine", "gone", "staged", "done"] {
            p.write(file, "one\ntwo\nthree\n");
        }
        p.git(&["add", "."]);
        p.git(&["commit", "-qm", "0"]);
        // What the user had before it began is no part of it.
        p.write("mine", "one\ntwo\nthree\nmine\n");
        p.write("staged", "one\n");
        p.git(&["add", "staged"]);
        p.write("中文 new", "a\n");
        p.write("new then gone", "a\n");
        p.write("later ignored.log", "a\n");
        let before = (p.git(&["status", "--porcelain"]), p.own_files());
        let start = p.take();
        assert_eq!((p.git(&["status", "--porcelain"]), p.own_files()), before);
        assert_eq!(p.since(&start), [""; 0]);

        p.write("done", "one\nTWO\nthree\n");
        p.git(&["commit", "-qm", "1", "done"]);
        p.write("done", "zero\none\nTWO\nthree\n");
        p.write("中文 new", "a\nb\n");
        p.git(&["add", "中文 new"]);
        p.git(&["commit", "-qm", "2"]);
        p.write("sub/made", "x\n");
        p.write(".gitignore", "*.log\n");
        fs::remove_file(p.root().join("gone")).unwrap();
        fs::remove_file(p.root().join("new then gone")).unwrap();
        let all = [
            "A .gitignore +1 -0",
            "M done +2 -1",
            "D gone +0 -3",
            "D new then gone +0 -1",
            "A sub/made +1 -0",
            "M 中文 new +1 -0",
        ];
        assert_eq!(p.since(&start), all);
        let diff = p.snapshots.diff(&p.root(), &start, &p.take(), Path::new("done")).unwrap();
        assert!(diff.ends_with("@@ -1,3 +1,4 @@\n+zero\n one\n-two\n+TWO\n three\n"), "{diff}");

        // A history that is written anew, and cleaned away, leaves the start.
        p.git(&["commit", "-q", "--amend", "-m", "other"]);
        p.git(&["reflog", "expire", "--expire=now", "--all"]);
        p.git(&["gc", "-q", "--prune=now"]);
        assert_eq!(p.since(&start), all);
    }

    #[test]
    fn odd_things_in_a_worktree_dont_keep_it_from_being_noted() {
        let p = Place::new();
        p.write("dir/a", "a\n");
        p.write("file", "a\n");
        p.write("locked", "a\n");
        p.write("clash", "a\n");
        p.git(&["add", "."]);
        p.git(&["commit", "-qm", "0"]);
        p.git(&["checkout", "-qb", "other"]);
        p.write("clash", "b\n");
        p.git(&["commit", "-qam", "1"]);
        p.git(&["checkout", "-q", "main"]);
        p.write("clash", "c\n");
        p.git(&["commit", "-qam", "2"]);
        let start = p.take();
        // A merge that isn't settled, a folder that became a link, a file that became a folder.
        let merge = Command::new("git").arg("-C").arg(p.root()).args(["merge", "-q", "other"]).output().unwrap();
        assert!(!merge.status.success());
        fs::rename(p.root().join("dir"), p.folder.join("elsewhere")).unwrap();
        link(p.folder.join("elsewhere"), p.root().join("dir"));
        fs::remove_file(p.root().join("file")).unwrap();
        p.write("file/inside", "x\n");
        p.write("unreadable", "x\n");
        let locked = ["locked", "unreadable"].map(|file| lock(&p.root().join(file)));
        File::create(p.root().join("big")).unwrap().set_len(BIG + 1).unwrap();
        let nested = p.root().join("nested");
        fs::create_dir(&nested).unwrap();
        p.git_in(&nested, &["init", "-q"]);
        fs::write(nested.join("x"), "x").unwrap();
        let got = p.since(&start);
        let names: Vec<_> = got.iter().map(|line| line.split(" +").next().unwrap()).collect();
        assert_eq!(names, ["M clash", "A dir", "D dir/a", "D file", "A file/inside"]);
        drop(locked);
    }

    #[test]
    fn a_submodule_counts_with_its_commit_and_its_files_are_its_own() {
        let p = Place::new();
        let other = p.folder.join("other");
        fs::create_dir(&other).unwrap();
        p.git_in(&other, &["init", "-q"]);
        p.git_in(&other, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "0"]);
        p.git(&["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", other.to_str().unwrap(), "sub"]);
        p.git(&["commit", "-qm", "0"]);
        let start = p.take();
        let sub = p.root().join("sub");
        assert_eq!(worktree_of(&sub.join("x/y")), Some(sub.clone()));
        let inner = p.snapshots.take(&sub).unwrap().tree;
        fs::write(sub.join("new"), "x\n").unwrap();
        assert_eq!(p.since(&start), [""; 0]);
        let now = p.snapshots.take(&sub).unwrap().tree;
        assert_eq!(p.snapshots.changed(&sub, &inner, &now).unwrap()[0].rel, "new");
        p.git_in(&sub, &["add", "."]);
        p.git_in(&sub, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "1"]);
        assert_eq!(p.since(&start), ["M sub +1 -1"]);
    }

    #[test]
    fn nothing_that_the_repository_names_runs_and_nothing_is_written_to_it() {
        let p = Place::new();
        let ran = p.folder.join("ran");
        let script = p.folder.join("script");
        let writes = format!("#!/bin/sh\necho x >> '{}'\nmkdir -p .git/lfs; echo x > .git/lfs/object\ncat\n", ran.display());
        fs::write(&script, writes).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        p.write(".gitattributes", "*.bin filter=lfs -text\n*.odd filter=a.b=c\n");
        p.write("a.bin", "one\n");
        p.write("text", "one\n");
        p.git(&["add", "."]);
        p.git(&["commit", "-qm", "0"]);
        let script = script.to_str().unwrap();
        for key in ["filter.lfs.clean", "filter.lfs.process", "filter.a.b=c.clean", "core.fsmonitor"] {
            p.git(&["config", key, script]);
        }
        p.git(&["config", "filter.lfs.required", "true"]);
        for hook in ["pre-commit", "post-index-change", "reference-transaction", "pre-auto-gc"] {
            fs::copy(script, p.root().join(".git/hooks").join(hook)).unwrap();
        }
        let start = p.take();
        p.write("a.bin", "two\n");
        p.write("b.bin", "new\n");
        p.write("c.odd", "new\n");
        p.write("text", "two\n");
        let before = p.own_files();
        assert_eq!(p.since(&start), ["M text +1 -1"]);
        assert!(p.snapshots.take(&p.root()).unwrap().leaves_out);
        let kept = HashMap::from([(p.root(), vec![start])]);
        p.snapshots.clean(&kept);
        assert_eq!(p.own_files(), before);
        assert!(!ran.exists());
    }

    #[test]
    fn it_gives_up_on_what_takes_too_long_or_is_too_much() {
        let mut p = Place::new();
        p.write("a", "a\n");
        p.write("b", "a\n");
        p.snapshots.most_new = 1;
        assert_eq!(p.snapshots.take(&p.root()), Err(Why::Many));
        p.snapshots.most_new = 2;
        assert!(p.snapshots.take(&p.root()).is_ok());
        // One that was ended in the middle leaves its lock.
        fs::write(p.snapshots.own(&p.root()).join("index.lock"), "").unwrap();
        p.snapshots.limit = Duration::ZERO;
        assert_eq!(p.snapshots.take(&p.root()), Err(Why::Slow));
        p.snapshots.limit = Duration::from_secs(5);
        p.write("c", "a\n");
        p.git(&["add", "."]);
        assert!(p.snapshots.take(&p.root()).is_ok());
        assert_eq!(p.snapshots.take(p.folder.as_ref()), Err(Why::Failed));
    }

    #[test]
    fn only_its_own_folders_are_cleaned_up_and_the_least_used_go_first() {
        let mut p = Place::new();
        p.write("a", "a\n");
        let start = p.take();
        let other = p.folder.join("other");
        fs::create_dir(&other).unwrap();
        p.git_in(&other, &["init", "-q"]);
        fs::write(other.join("x"), "x").unwrap();
        let second = p.snapshots.take(&other).unwrap().tree;
        // Things that aren't from here, one of them behind a link that is named like its own.
        let dir = p.snapshots.dir.clone();
        fs::write(dir.join("starts.json"), "{}").unwrap();
        fs::create_dir(dir.join("not-its-own")).unwrap();
        let outside = p.folder.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("precious"), "x").unwrap();
        link(&outside, dir.join("0123456789abcdef0123"));

        // Random, so that it doesn't get smaller.
        let noise: String = (0..40_000).map(|_| uuid::Uuid::new_v4().to_string()).collect();
        p.write("noise", &noise);
        p.take();
        fs::remove_file(p.root().join("noise")).unwrap();
        p.take();
        let kept = HashMap::from([(p.root(), vec![start.clone()]), (other.clone(), vec![second])]);
        let own = p.snapshots.own(&p.root());
        assert!(size_of(&own) > 700_000);
        p.snapshots.room = 1_000_000;
        p.snapshots.clean(&kept);
        assert!(size_of(&own) < 200_000, "what no start needs is gone");
        assert_eq!(p.since(&start), [""; 0]);

        let old = SystemTime::now() - Duration::from_secs(3600);
        File::options().write(true).open(own.join("index")).unwrap().set_modified(old).unwrap();
        p.snapshots.room = size_of(&p.snapshots.own(&other));
        p.snapshots.clean(&kept);
        assert!(!own.exists() && p.snapshots.own(&other).exists());
        p.snapshots.clean(&HashMap::new());
        assert!(!p.snapshots.own(&other).exists());
        assert!(dir.join("starts.json").exists() && dir.join("not-its-own").exists());
        assert!(outside.join("precious").exists());
        assert!(p.root().join("a").exists());
    }

    #[test]
    fn where_nobody_took_note_the_repository_may_know_its_commit() {
        let p = Place::new();
        let now = || chrono::Utc::now().timestamp_millis();
        let began = now() - 60_000;
        let empty = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
        assert_eq!(commit_at(&p.root(), began), Some(Commit { id: empty.into(), is_start: true }));
        // Notes are of whole seconds.
        let commit = |text: &str| {
            p.write("a", text);
            p.git(&["add", "."]);
            p.git(&["commit", "-qm", text]);
            let after = now();
            std::thread::sleep(Duration::from_millis(1100));
            (p.git(&["rev-parse", "HEAD"]), after)
        };
        let (first, after_first) = commit("1");
        commit("2");
        assert_eq!(commit_at(&p.root(), after_first), Some(Commit { id: first, is_start: false }));
        assert_eq!(commit_at(&p.root(), began), Some(Commit { id: empty.into(), is_start: true }));
        // A worktree that was made meanwhile began with what it was made from.
        let made = p.folder.join("made");
        p.git(&["worktree", "add", "-q", made.to_str().unwrap(), "-b", "made"]);
        let head = p.git(&["rev-parse", "HEAD"]);
        p.git_in(&made, &["commit", "-q", "--allow-empty", "-m", "3"]);
        assert_eq!(commit_at(&made, after_first), Some(Commit { id: head, is_start: true }));
    }
}
