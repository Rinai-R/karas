//! Reads what the panel shows: what changed in the repositories of a session since its turn, the
//! last commit or the session itself began, and the files of its folder.
//!
//! Changes come from every repository the session edited files in, not only the one it was started
//! in. Whatever they are compared with, they end with the files as they are now, so the numbers of
//! lines are those that the agent finds.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use karas_core::herdr::HerdrPane;
use karas_core::platform::command;
use karas_core::review::review_drafts::Compared;
use karas_core::review::snapshot::{Changed, Snapshots, Why, read_changed, worktree_of};
use karas_core::review::starts::{Base, Scope, Starts};
use karas_core::transcript::{Edited, TranscriptStore, git_branch_of};
use serde::{Deserialize, Serialize};

use super::files_panel::{
    CodeRow, FileEntry, MAX_DIFF_ROWS, MAX_FILE_ROWS, OpenFile, RowKind, code_rows, collect_tree,
    file_print, highlight_rows, load_file, parse_diff, read_text,
};

/// What two states of a repository are compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Between {
    pub root: PathBuf,
    pub from: Compared,
    /// The files as they are, written down as a tree. Without it the user's own git looks at them.
    now: Option<String>,
}

impl Default for Between {
    fn default() -> Self {
        Self { root: PathBuf::new(), from: Compared::Commit("HEAD".into()), now: None }
    }
}

/// Who changed a file, as far as the sessions in its folder tell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    Own,
    Both,
    /// None of them tells of it: a command did, or the user.
    Unsure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChange {
    /// `M`, `A`, `D`, …; `A` for files git doesn't track yet.
    pub status: char,
    pub path: PathBuf,
    /// Relative to the repository.
    pub rel: String,
    pub added: usize,
    pub removed: usize,
    /// What it was, as git names it.
    pub from: String,
    pub by: By,
}

/// Something about the changes of a repository that the user has to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// They begin with a commit, as it isn't known how the files were.
    Since { why: Why, commit: String },
    /// There wasn't even a commit, so every file is listed.
    SinceNothing(Why),
    /// It isn't known where they begin, so those are shown that aren't committed.
    NoStart(Scope),
    /// The files can't be read.
    Unread(Why),
    /// These sessions were at work here as well.
    Others(Vec<String>),
    /// The agent had begun before the files were written down.
    Early,
    /// A filter takes care of some files.
    LeavesOut,
}

#[derive(Debug, Clone, Default)]
pub struct RepoChanges {
    pub name: String,
    pub branch: String,
    pub changes: Vec<GitChange>,
    /// How many more there are than `changes` lists.
    pub more: usize,
    /// Those that only other sessions tell of, by their names.
    pub of_others: Vec<GitChange>,
    pub notes: Vec<Note>,
    pub between: Between,
}

/// Where the starts of a session and what its agent did are looked up.
#[derive(Clone)]
pub struct History {
    pub pane: HerdrPane,
    pub starts: Arc<Starts>,
    pub transcripts: Arc<TranscriptStore>,
}

#[derive(Debug, Clone, Default)]
pub struct InspectorSnapshot {
    /// The session is on another machine, whose files can't be looked at from here.
    pub elsewhere: bool,
    /// None of the session's folders is in a git repository.
    pub no_git: bool,
    pub scope: Scope,
    /// Where the scopes begin of which that is known, in milliseconds. Empty without a session.
    pub when: HashMap<Scope, i64>,
    /// How many files changed in the other scopes, if none did in this one.
    pub nearby: Vec<(Scope, usize)>,
    pub repos: Vec<RepoChanges>,
    pub files: Vec<FileEntry>,
    pub diffs: HashMap<PathBuf, Arc<Vec<CodeRow>>>,
    /// Of files with comments: what the comments were written on, and all lines there are.
    pub beyond: HashMap<PathBuf, Vec<Arc<Vec<CodeRow>>>>,
    pub file: Option<OpenFile>,
    /// The [`file_print`] of the files that were looked at.
    pub prints: HashMap<PathBuf, u64>,
}

impl InspectorSnapshot {
    /// Without those that only other sessions tell of.
    pub fn change_count(&self) -> usize {
        self.repos.iter().map(|r| r.changes.len() + r.more).sum()
    }

    pub fn changes(&self) -> impl Iterator<Item = &GitChange> {
        self.repos.iter().flat_map(|repo| repo.changes.iter().chain(&repo.of_others))
    }

    /// What the change of this file is between.
    pub fn between(&self, path: &Path) -> Between {
        let has = |repo: &&RepoChanges| repo.changes.iter().chain(&repo.of_others).any(|c| c.path == path);
        match self.repos.iter().find(has) {
            Some(repo) => repo.between.clone(),
            None => Between { root: worktree_of(path).unwrap_or_default(), ..Between::default() },
        }
    }
}

/// What to load, gathered on the main thread.
#[derive(Default)]
pub struct InspectorRequest {
    pub elsewhere: bool,
    pub cwd: PathBuf,
    pub history: Option<History>,
    pub open_diffs: Vec<PathBuf>,
    pub open_file: Option<PathBuf>,
    pub viewed: Vec<PathBuf>,
    /// Files with comments, and what these were written on.
    pub commented: Vec<(PathBuf, Option<Compared>)>,
    pub expanded_dirs: HashSet<PathBuf>,
    pub dark: bool,
}

/// That a file was looked at: what it was and became.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// As [`GitChange::from`]. Empty if it was noted before there were scopes, which was against
    /// the last commit.
    pub from: String,
    pub to: u64,
}

/// How a file was looked at, from different starts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Noted")]
pub struct AllSeen(pub Vec<Seen>);

#[derive(Deserialize)]
#[serde(untagged)]
enum Noted {
    Before(u64),
    Now(Vec<Seen>),
}

impl From<Noted> for AllSeen {
    fn from(noted: Noted) -> Self {
        match noted {
            Noted::Before(to) => Self(vec![Seen { from: String::new(), to }]),
            Noted::Now(all) => Self(all),
        }
    }
}

pub type Viewed = HashMap<PathBuf, AllSeen>;

const MAX_CHANGES: usize = 120;
/// Repositories and other sessions that are looked at.
const MAX_ROOTS: usize = 8;
const MAX_OTHERS: usize = 6;
/// A message is written a little before its agent is at work.
const SLACK_MS: i64 = 2000;

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = command("git").arg("-C").arg(root).args(args).output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn repo(root: &Path) -> RepoChanges {
    RepoChanges {
        name: root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        branch: git_branch_of(root),
        between: Between { root: root.to_path_buf(), ..Between::default() },
        ..RepoChanges::default()
    }
}

/// What isn't committed.
fn load_changes(root: &Path) -> RepoChanges {
    let mut repo = repo(root);
    if let Some(head) = git(root, &["rev-parse", "--verify", "-q", "HEAD"]) {
        repo.between.from = Compared::Commit(String::from_utf8_lossy(&head).trim().to_string());
    }
    let Some(status) = git(root, &["status", "--porcelain=v1", "-z", "-uall", "--no-renames"]) else {
        return repo;
    };
    let diff = ["diff", "HEAD", "--raw", "--numstat", "--no-abbrev", "-z", "--no-renames"];
    let known: HashMap<String, Changed> = git(root, &diff)
        .map(|out| read_changed(&out).into_iter().map(|c| (c.rel.clone(), c)).collect())
        .unwrap_or_default();
    let status = String::from_utf8_lossy(&status);
    let entries: Vec<&str> = status.split('\0').filter(|e| e.len() > 3).collect();
    repo.more = entries.len().saturating_sub(MAX_CHANGES);
    for entry in entries.into_iter().take(MAX_CHANGES) {
        let (code, rel) = (&entry[..2], &entry[3..]);
        let path = root.join(rel);
        let untracked = code == "??";
        let known = known.get(rel);
        let (added, removed) = if untracked {
            (read_text(&path).map_or(0, |t| t.lines().count()), 0)
        } else {
            known.map_or((0, 0), |known| (known.added, known.removed))
        };
        repo.changes.push(GitChange {
            status: if untracked { 'A' } else { code.trim().chars().next().unwrap_or('M') },
            rel: rel.to_string(),
            path,
            added,
            removed,
            from: known.map_or_else(|| NOTHING.to_string(), |known| known.from.clone()),
            by: By::Own,
        });
    }
    repo
}

/// How git names what isn't there.
const NOTHING: &str = "0000000000000000000000000000000000000000";

/// What changed since `scope` began, which was `at`. `None` if it isn't known how that was.
fn load_since(root: &Path, scope: Scope, at: i64, history: &History, mine: &[Edited]) -> Option<RepoChanges> {
    let (starts, snapshots) = (&history.starts, history.starts.snapshots());
    let mut repo = repo(root);
    let now = match snapshots.take(root) {
        Ok(now) => now,
        Err(why) => {
            repo.notes.push(Note::Unread(why));
            return Some(repo);
        }
    };
    let compare = |is_lost: bool| {
        let base = starts.base(&history.pane, root, scope, at, is_lost)?;
        let changed = snapshots.changed(root, &base.tree, &now.tree).ok()?;
        Some((base, changed))
    };
    // What was written down may have been cleaned away.
    let (base, mut changed) = compare(false).or_else(|| compare(true))?;
    // One that is ignored by now isn't gone.
    changed.retain(|change| change.status != 'D' || !root.join(&change.rel).is_file());
    let Base { tree, why, taken, .. } = base;
    if let Some(why) = why {
        let is_commit = git(root, &["cat-file", "-e", &format!("{tree}^{{commit}}")]).is_some();
        repo.notes.push(match is_commit {
            true => Note::Since { why, commit: tree.chars().take(7).collect() },
            false => Note::SinceNothing(why),
        });
    }
    repo.between.from = Compared::Tree(tree);
    repo.between.now = Some(now.tree);

    let places = Places::of(root);
    let of = |edits: &[Edited]| -> HashSet<String> {
        edits.iter().filter(|edit| edit.at >= at - SLACK_MS).filter_map(|edit| places.rel(&edit.path)).collect()
    };
    let is_early = |edit: &Edited| edit.at >= at - SLACK_MS && edit.at < taken && places.rel(&edit.path).is_some();
    if why.is_none() && mine.iter().any(is_early) {
        repo.notes.push(Note::Early);
    }
    let others = starts.others(&history.pane, root, at);
    let mut theirs = HashSet::new();
    for other in others.iter().take(MAX_OTHERS) {
        theirs.extend(of(&history.transcripts.edits(&other.pane(), at - SLACK_MS)));
    }
    let mine = of(mine);
    let total = changed.len();
    for change in changed.into_iter().take(MAX_CHANGES) {
        let Changed { rel, status, added, removed, from } = change;
        let (is_mine, is_theirs) = (mine.contains(&rel), theirs.contains(&rel));
        let by = match (is_mine, is_theirs) {
            _ if others.is_empty() => By::Own,
            (true, true) => By::Both,
            (false, false) => By::Unsure,
            _ => By::Own,
        };
        let to = if is_theirs && !is_mine { &mut repo.of_others } else { &mut repo.changes };
        to.push(GitChange { status, path: root.join(&rel), rel, added, removed, from, by });
    }
    repo.more = total.saturating_sub(MAX_CHANGES);
    if !others.is_empty() && total > 0 {
        repo.notes.push(Note::Others(others.into_iter().map(|other| other.title).collect()));
    }
    if now.leaves_out {
        repo.notes.push(Note::LeavesOut);
    }
    Some(repo)
}

/// Tells where in a worktree a file is that an agent names its own way.
struct Places {
    root: PathBuf,
    /// Without links.
    real: Option<PathBuf>,
}

impl Places {
    fn of(root: &Path) -> Self {
        Self { root: root.to_path_buf(), real: root.canonicalize().ok() }
    }

    fn rel(&self, path: &Path) -> Option<String> {
        let mut plain = PathBuf::new();
        for part in path.components() {
            match part {
                Component::ParentDir => drop(plain.pop()),
                Component::CurDir => {}
                part => plain.push(part),
            }
        }
        let real = self.real.as_deref().unwrap_or(&self.root);
        let rel = plain.strip_prefix(&self.root).or_else(|_| plain.strip_prefix(real));
        let rel = rel.map(Path::to_path_buf).ok().or_else(|| {
            // The file itself may be gone.
            let folder = plain.parent()?.canonicalize().ok()?;
            Some(folder.join(plain.file_name()?).strip_prefix(real).ok()?.to_path_buf())
        })?;
        Some(rel.to_string_lossy().into_owned())
    }
}

/// What was changed in this file. Empty for what isn't text.
pub fn load_diff(between: &Between, snapshots: &Snapshots, path: &Path, dark: bool) -> Vec<CodeRow> {
    let Between { root, from, now } = between;
    let Ok(rel) = path.strip_prefix(root) else { return Vec::new() };
    let (Compared::Commit(from) | Compared::Tree(from)) = from;
    let mut rows = match now {
        Some(now) => {
            let diff = snapshots.diff(root, from, now, rel);
            parse_diff(&diff.inspect_err(|err| log::warn!("{}: {err:#}", path.display())).unwrap_or_default())
        }
        None => {
            let rel = rel.to_string_lossy();
            let args = ["diff", from, "--no-color", "--no-ext-diff", "--no-renames", "--", &rel];
            match git(root, &args).filter(|d| !d.is_empty()) {
                Some(diff) => parse_diff(&String::from_utf8_lossy(&diff)),
                // It is as it was.
                None if git(root, &["cat-file", "-e", &format!("{from}:{rel}")]).is_some() => Vec::new(),
                None => read_text(path)
                    .map(|text| code_rows(&text, RowKind::Added, MAX_DIFF_ROWS + 1))
                    .unwrap_or_default(),
            }
        }
    };
    rows.truncate(MAX_DIFF_ROWS + 1);
    highlight_rows(&mut rows, path, dark);
    rows
}

/// The same with the files as they are by now.
pub fn load_diff_again(between: &Between, snapshots: &Snapshots, path: &Path, dark: bool) -> Vec<CodeRow> {
    let mut between = between.clone();
    if between.now.is_some() {
        let Ok(now) = snapshots.take(&between.root) else { return Vec::new() };
        between.now = Some(now.tree);
    }
    load_diff(&between, snapshots, path, dark)
}

/// Where the code of comments may be, by file: in what they were written on, as that is now, and
/// last among all lines of the file. `now` has the trees of worktrees that were just read.
pub fn rows_beyond(
    commented: &[(PathBuf, Option<Compared>)],
    mut now: HashMap<PathBuf, Option<String>>,
    snapshots: &Snapshots,
    dark: bool,
) -> HashMap<PathBuf, Vec<Arc<Vec<CodeRow>>>> {
    let mut all: HashMap<PathBuf, Vec<Arc<Vec<CodeRow>>>> = HashMap::new();
    let mut done = HashSet::new();
    for (path, from) in commented.iter().filter(|one| done.insert(*one)) {
        let rows = all.entry(path.clone()).or_default();
        let Some(root) = worktree_of(path) else { continue };
        let now = match from {
            Some(Compared::Tree(_)) => {
                let read = || snapshots.take(&root).ok().map(|now| now.tree);
                match now.entry(root.clone()).or_insert_with(read) {
                    Some(now) => Some(now.clone()),
                    None => continue,
                }
            }
            _ => None,
        };
        let from = from.clone().unwrap_or_else(|| Between::default().from);
        rows.push(Arc::new(load_diff(&Between { root, from, now }, snapshots, path, dark)));
    }
    for (path, rows) in &mut all {
        let text = read_text(path);
        rows.extend(text.map(|text| Arc::new(code_rows(&text, RowKind::Context, MAX_FILE_ROWS))));
    }
    all
}

pub fn load_inspector_snapshot(req: &InspectorRequest, snapshots: &Snapshots) -> InspectorSnapshot {
    if req.elsewhere {
        return InspectorSnapshot { elsewhere: true, ..Default::default() };
    }
    let edits = req.history.as_ref().map(|h| h.transcripts.edits(&h.pane, 0)).unwrap_or_default();
    read_snapshot(req, &edits, snapshots)
}

fn read_snapshot(req: &InspectorRequest, edits: &[Edited], snapshots: &Snapshots) -> InspectorSnapshot {
    let own = worktree_of(&req.cwd);
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut folders = HashSet::new();
    for edit in edits.iter().rev() {
        if let Some(folder) = edit.path.parent()
            && folders.insert(folder)
            && let Some(root) = worktree_of(folder)
            && !roots.contains(&root)
        {
            roots.push(root);
        }
    }
    roots.truncate(MAX_ROOTS);
    if let Some(history) = &req.history {
        let others: Vec<PathBuf> = roots.iter().filter(|root| Some(*root) != own.as_ref()).cloned().collect();
        history.starts.note_roots(&history.pane, &others);
    }
    roots.extend(own.filter(|own| !roots.contains(own)));

    let when = req.history.as_ref().filter(|_| !roots.is_empty()).map(|history| {
        history.starts.when(&history.pane, history.transcripts.last_message(&history.pane))
    });
    let when = when.unwrap_or_default();
    let read = |scope: Scope| -> Option<Vec<RepoChanges>> {
        let (Some(history), Some(at)) = (&req.history, when.get(&scope)) else {
            return (scope == Scope::Uncommitted).then(|| roots.iter().map(|root| load_changes(root)).collect());
        };
        let since: Vec<_> = roots.iter().map(|root| load_since(root, scope, *at, history, edits)).collect();
        let is_known = since.iter().any(Option::is_some);
        let or_uncommitted = |(root, since): (&PathBuf, Option<RepoChanges>)| {
            since.unwrap_or_else(|| {
                let mut repo = load_changes(root);
                repo.notes.push(Note::NoStart(scope));
                repo
            })
        };
        is_known.then(|| roots.iter().zip(since).map(or_uncommitted).collect())
    };
    let wanted = req.history.as_ref().map_or(Scope::Uncommitted, |h| h.starts.scope(&h.pane));
    let (scope, mut repos) = match read(wanted) {
        Some(repos) => (wanted, repos),
        None => {
            let mut repos = read(Scope::Uncommitted).unwrap_or_default();
            if when.contains_key(&wanted) {
                repos.iter_mut().for_each(|repo| repo.notes.push(Note::NoStart(wanted)));
            }
            (Scope::Uncommitted, repos)
        }
    };
    repos.retain(|repo| {
        let is_unread = repo.notes.iter().any(|note| matches!(note, Note::Unread(_)));
        !repo.changes.is_empty() || !repo.of_others.is_empty() || is_unread
    });
    let mut nearby = Vec::new();
    if repos.is_empty() && !when.is_empty() {
        for other in Scope::ALL.into_iter().filter(|other| *other != scope) {
            let count = read(other).map_or(0, |repos| repos.iter().map(|r| r.changes.len() + r.more).sum());
            if count > 0 {
                nearby.push((other, count));
            }
        }
    }

    let mut files = Vec::new();
    if req.cwd.is_dir() {
        collect_tree(&req.cwd, 0, &req.expanded_dirs, &mut files);
    }
    let mut snap = InspectorSnapshot {
        no_git: roots.is_empty(),
        scope,
        when,
        nearby,
        repos,
        files,
        file: req.open_file.as_deref().map(|path| load_file(path, req.dark)),
        prints: req.viewed.iter().map(|path| (path.clone(), file_print(path))).collect(),
        ..InspectorSnapshot::default()
    };
    for path in &req.open_diffs {
        let rows = load_diff(&snap.between(path), snapshots, path, req.dark);
        snap.diffs.insert(path.clone(), Arc::new(rows));
    }
    let now = snap.repos.iter().filter(|repo| repo.between.now.is_some());
    let now = now.map(|repo| (repo.between.root.clone(), repo.between.now.clone())).collect();
    snap.beyond = rows_beyond(&req.commented, now, snapshots, req.dark);
    snap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_come_from_repositories_the_session_edited_outside_its_folder() {
        let root = std::env::temp_dir().join(format!("karas_changes_{}", uuid::Uuid::new_v4()));
        let repo = root.join("worktrees/app");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        let write = |file: &str, text: &str| std::fs::write(repo.join(file), text).unwrap();
        write("src/中文 name.rs", "one\n");
        let run = |args: &[&str]| assert!(git(&repo, args).is_some(), "git {args:?}");
        run(&["init", "-q"]);
        run(&["add", "."]);
        run(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x"]);
        write("src/中文 name.rs", "one\ntwo\n");
        write("new.rs", "a\nb\n");

        let snapshots = Snapshots::new(root.join("starts"));
        let edits = [Edited { path: repo.join("new.rs"), at: 0 }];
        let request = InspectorRequest { cwd: root.clone(), ..Default::default() };
        let snap = read_snapshot(&request, &edits, &snapshots);
        let got: Vec<_> =
            snap.changes().map(|c| (c.status, c.rel.as_str(), c.added, c.removed)).collect();
        assert_eq!(got, [('M', "src/中文 name.rs", 1, 0), ('A', "new.rs", 2, 0)]);
        let diff = |file: &str| {
            let path = repo.join(file);
            load_diff(&snap.between(&path), &snapshots, &path, true).len()
        };
        assert_eq!((diff("new.rs"), diff("src/中文 name.rs")), (2, 2));
        // What is committed is no change, and not a new file either.
        run(&["add", "."]);
        run(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "y"]);
        let between = Between { root: repo.clone(), ..Between::default() };
        assert!(load_diff(&between, &snapshots, &repo.join("new.rs"), true).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_is_found_however_an_agent_names_it() {
        let root = std::env::temp_dir().join(format!("karas_places_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("real/src")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        let places = Places::of(&root.join("link"));
        for name in ["link/src/a", "link/src/../src/./a", "real/src/a"] {
            assert_eq!(places.rel(&root.join(name)).as_deref(), Some("src/a"), "{name}");
        }
        assert_eq!(places.rel(&root.canonicalize().unwrap().join("real/src/gone")).as_deref(), Some("src/gone"));
        assert_eq!(places.rel(&root.join("elsewhere/a")), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
