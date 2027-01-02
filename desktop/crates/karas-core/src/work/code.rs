//! The code of a job. What is committed here goes along to the other computer, and what becomes of it
//! comes back, each as a git bundle that has only what the other end lacks.
//!
//! A job has a branch and a folder of its own there, called alike, so nothing has to be kept of it here.
//! Nobody's checked out files are touched, on neither end, and no hooks are run.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail, ensure};

use super::{Computer, LARGEST};

const PREFIX: &str = "karas/";
/// What `git` is called with on either end.
macro_rules! git {
    () => {
        "git -c core.hooksPath=/dev/null -c gc.auto=0 -c maintenance.auto=false"
    };
}

/// Tells of the repository around the folder: how it began, where it comes from, and what it has.
const LOOK: &str = r"git rev-parse --show-toplevel >/dev/null 2>&1 || exit 0
git rev-list --max-parents=0 HEAD 2>/dev/null | sed 's/^/root /'
git config --get-regexp '^remote\..*\.url$' | sed 's/^[^ ]* /url /'
git for-each-ref --sort=-creatordate --count=500 --format='has %(objectname)'
git rev-parse -q --verify HEAD | sed 's/^/has /'";

/// Takes a bundle, and checks out the commit `$2` as the branch `$1` in a folder of its own.
const PUT: &str = concat!(
    "set -e
folder=${XDG_DATA_HOME:-$HOME/.local/share}/$1
file=$(mktemp)
trap 'rm -f \"$file\"' EXIT
cat >\"$file\"
mkdir -p \"$(dirname \"$folder\")\"
if [ -s \"$file\" ]; then ",
    git!(),
    " fetch -q --no-tags --no-write-fetch-head --no-recurse-submodules \"$file\" HEAD; fi
GIT_LFS_SKIP_SMUDGE=1 ",
    git!(),
    " worktree add -q -b \"$1\" \"$folder\" \"$2\" >&2
cd \"$folder\" && pwd -P"
);

/// How many files aren't committed in the folder of the branch `$1`, and then what it has beyond the
/// commits that are told, as a bundle.
const GET: &str = concat!(
    "set -e
folder=${XDG_DATA_HOME:-$HOME/.local/share}/$1
[ -d \"$folder\" ] || { echo \"there is no $1\" >&2; exit 1; }
cd \"$folder\"
known=$(git cat-file --batch-check='%(objectname) %(objecttype)' | sed -n 's/^\\([0-9a-f]*\\) commit$/^\\1/p')
git status --porcelain | wc -l
[ \"$(git rev-list --count \"refs/heads/$1\" $known)\" = 0 ] || ",
    git!(),
    " bundle create -q - \"refs/heads/$1\" $known"
);

const CLEAR: &str = concat!(
    "set -e
folder=${XDG_DATA_HOME:-$HOME/.local/share}/$1
cd \"$folder\"
cd \"$(git rev-parse --path-format=absolute --git-common-dir)\"
",
    git!(),
    " worktree remove \"$folder\"
",
    git!(),
    " branch -q -D \"$1\""
);

/// Where a job works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    /// There.
    pub folder: String,
    pub branch: String,
    pub commit: String,
    /// How many files here aren't committed, and so aren't there.
    pub left: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Got {
    /// The commits that are on the branch and not on the one that is checked out here, newest first.
    pub commits: Vec<String>,
    /// How many files aren't committed there, and so aren't here.
    pub left: usize,
}

/// Brings what is committed in the repository around `from` to the one around `folder` on another
/// computer, as a branch for the job `id`. `None` if these aren't the same project, or not both in one.
pub fn send(from: &Path, on: &dyn Computer, folder: &str, id: &str) -> Result<Option<Sent>> {
    let Some(here) = Repository::around(from)? else { return Ok(None) };
    let there = look(on, folder)?;
    if !here.is(&there) {
        return Ok(None);
    }
    let commit = here.git(&["rev-parse", "HEAD"])?;
    let known = here.known(&there.has)?;
    let bundle = match here.git(&with(&["rev-list", "--count", "HEAD"], &known))?.as_str() {
        "0" => Vec::new(),
        _ => here.run(&with(&["bundle", "create", "-q", "-", "HEAD"], &known), &[])?,
    };
    ensure!(
        bundle.len() <= LARGEST,
        "{} lacks {} MB of this repository, more than can be sent. Have it pushed here and pulled there first",
        on.name(),
        bundle.len() / (1024 * 1024)
    );
    let branch = format!("{PREFIX}{id}");
    let folder = script(on, folder, PUT, &[&branch, &commit], &bundle)?;
    let folder = String::from_utf8(folder)?.trim().to_string();
    // It was asked for in a folder of the repository.
    let inside = here.git(&["rev-parse", "--show-prefix"])?;
    let folder = if inside.is_empty() { folder } else { format!("{folder}/{}", inside.trim_end_matches('/')) };
    Ok(Some(Sent { folder, branch, commit, left: here.left()? }))
}

/// Brings the branch of a job back to the repository around `to`, as a branch of the same name. Nothing
/// is checked out or merged.
pub fn fetch(to: &Path, on: &dyn Computer, branch: &str) -> Result<Got> {
    let id = id_of(branch)?;
    let here = Repository::around(to)?.with_context(|| format!("{} is in no repository", to.display()))?;
    let told: String = here.about.has.iter().map(|commit| format!("{commit}\n")).collect();
    let got = script(on, "~", GET, &[&format!("{PREFIX}{id}")], told.as_bytes())?;
    let end = got.iter().position(|byte| *byte == b'\n').context("it didn't say what there is")?;
    let left = std::str::from_utf8(&got[..end])?.trim().parse()?;
    let bundle = &got[end + 1..];
    if !bundle.is_empty() {
        let file = Bundle::new(bundle)?;
        let path = file.0.to_string_lossy();
        let only = format!("refs/heads/{PREFIX}{id}:refs/heads/{PREFIX}{id}");
        let fetch = ["fetch", "-q", "--no-tags", "--no-write-fetch-head", "--no-recurse-submodules", &path, &only];
        here.git(&fetch).with_context(|| format!("{PREFIX}{id} can't be taken over here"))?;
    }
    let new = format!("HEAD..refs/heads/{PREFIX}{id}");
    let commits = here.git(&["log", "--format=%h %s", "-n", "50", &new, "--"]).unwrap_or_default();
    Ok(Got { commits: commits.lines().map(str::to_string).collect(), left })
}

/// Removes the branch of a job and its folder there. Fails if something in it isn't committed.
pub fn clear(on: &dyn Computer, branch: &str) -> Result<()> {
    script(on, "~", CLEAR, &[&format!("{PREFIX}{}", id_of(branch)?)], &[])?;
    Ok(())
}

/// Only such a branch is ever written to here.
fn id_of(branch: &str) -> Result<&str> {
    let id = branch.strip_prefix(PREFIX).filter(|id| !id.is_empty());
    let id = id.filter(|id| id.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    id.with_context(|| format!("{branch:?} isn't the branch of a job, such as {PREFIX}1a2b3c"))
}

fn script(on: &dyn Computer, folder: &str, script: &str, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    let argv: Vec<&str> = ["sh", "-c", script, "sh"].into_iter().chain(args.iter().copied()).collect();
    let ran = on.run(folder, &argv, input).map_err(super::Failure::into_inner)?;
    ensure!(!ran.late, "git took too long on {}", on.name());
    ensure!(
        !ran.cut,
        "that is more than {} MB, more than can be brought here. Have it pushed there and pulled here",
        LARGEST / (1024 * 1024)
    );
    if ran.code != Some(0) {
        bail!("git failed on {}: {}", on.name(), String::from_utf8_lossy(&ran.err).trim());
    }
    Ok(ran.out)
}

/// What tells one repository from another, and the commits at the ends of its branches.
#[derive(Default)]
struct About {
    roots: BTreeSet<String>,
    urls: BTreeSet<String>,
    has: BTreeSet<String>,
}

impl About {
    fn read(told: &[u8]) -> Self {
        let mut about = Self::default();
        for line in String::from_utf8_lossy(told).lines() {
            match line.split_once(' ') {
                Some(("root", root)) => drop(about.roots.insert(root.to_string())),
                Some(("url", url)) => drop(about.urls.insert(plain(url))),
                Some(("has", commit)) => drop(about.has.insert(commit.to_string())),
                _ => {}
            }
        }
        about
    }
}

/// An address of a repository without how it is reached.
fn plain(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.rsplit_once('@').map_or(rest, |(_, rest)| rest);
    rest.trim_end_matches('/').trim_end_matches(".git").replacen(':', "/", 1).to_lowercase()
}

fn look(on: &dyn Computer, folder: &str) -> Result<About> {
    Ok(About::read(&script(on, folder, LOOK, &[], &[])?))
}

fn with<'a>(args: &[&'a str], more: &'a [String]) -> Vec<&'a str> {
    args.iter().copied().chain(more.iter().map(String::as_str)).collect()
}

struct Repository {
    folder: PathBuf,
    about: About,
}

impl Repository {
    /// `None` if there is none, or nothing was ever committed in it.
    fn around(folder: &Path) -> Result<Option<Self>> {
        let mut here = Self { folder: folder.to_path_buf(), about: About::default() };
        if !folder.is_dir() {
            return Ok(None);
        }
        let told = Command::new("sh").args(["-c", LOOK]).current_dir(folder).output()?;
        here.about = About::read(&told.stdout);
        Ok((!here.about.roots.is_empty()).then_some(here))
    }

    /// A clone that isn't whole begins elsewhere, but comes from the same place.
    fn is(&self, other: &About) -> bool {
        let of = &self.about;
        !of.roots.is_disjoint(&other.roots) || !other.roots.is_empty() && !of.urls.is_disjoint(&other.urls)
    }

    /// Those of `commits` that are here, too, as what a bundle needn't have.
    fn known(&self, commits: &BTreeSet<String>) -> Result<Vec<String>> {
        let asked: String = commits.iter().map(|commit| format!("{commit}\n")).collect();
        let told = self.run(&["cat-file", "--batch-check=%(objectname) %(objecttype)"], asked.as_bytes())?;
        let told = String::from_utf8_lossy(&told).into_owned();
        Ok(told.lines().filter_map(|line| Some(format!("^{}", line.strip_suffix(" commit")?))).collect())
    }

    fn left(&self) -> Result<usize> {
        Ok(self.git(&["status", "--porcelain"])?.lines().count())
    }

    fn git(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.run(args, &[])?).trim().to_string())
    }

    fn run(&self, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
        let mut git = git!().split(' ');
        let mut command = Command::new(git.next().unwrap_or_default());
        command.args(git).args(args).current_dir(&self.folder);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().context("git can't be started")?;
        let mut stdin = child.stdin.take().context("git hears nothing")?;
        // It tells while it is told, so neither may wait for the other.
        let done = std::thread::scope(|scope| {
            scope.spawn(move || stdin.write_all(input));
            child.wait_with_output()
        })?;
        ensure!(done.status.success(), anyhow!(String::from_utf8_lossy(&done.stderr).trim().to_string()));
        Ok(done.stdout)
    }
}

/// A file that is gone once this is dropped.
struct Bundle(PathBuf);

impl Bundle {
    fn new(bytes: &[u8]) -> Result<Self> {
        let file = Self(std::env::temp_dir().join(format!("karas-{}.bundle", uuid::Uuid::new_v4().simple())));
        std::fs::write(&file.0, bytes)?;
        Ok(file)
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::Fake;
    use super::*;
    use crate::testing::Folder;

    fn sh(folder: &Path, script: &str) -> String {
        let who = "export GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@a GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@a";
        let set = format!("set -e; {who}; {script}");
        // What the test does itself runs no hooks.
        let hooks = [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "core.hooksPath"), ("GIT_CONFIG_VALUE_0", "/dev/null")];
        let done = Command::new("sh").args(["-c", &set]).envs(hooks).current_dir(folder).output().unwrap();
        assert!(done.status.success(), "{script}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8(done.stdout).unwrap().trim().to_string()
    }

    /// A project that both computers have, with a commit that is only here, and things that aren't
    /// committed on either.
    fn two() -> (Folder, PathBuf, Fake) {
        let folder = Folder::new();
        sh(&folder, "mkdir here there; cd here; git init -q -b main shop; cd shop; echo 1 > price; git add .; git commit -qm one");
        sh(&folder, "git clone -q here/shop there/shop; cd there/shop; echo mine > price; echo x > own");
        sh(&folder, "cd here/shop; mkdir in; echo 2 > in/price; git add .; git commit -qm two; echo 3 > price; echo n > new");
        // It would show that it was run.
        for end in ["here", "there"] {
            let hook = "printf '#!/bin/sh\\ntouch ran' | tee .git/hooks/post-checkout > .git/hooks/reference-transaction";
            sh(&folder.join(end).join("shop"), &format!("{hook}; chmod +x .git/hooks/*"));
        }
        let (here, there) = (folder.join("here/shop"), Fake::at("mini", &folder.join("there")));
        (folder, here, there)
    }

    #[test]
    fn code_goes_there_and_comes_back_without_touching_what_is_checked_out() {
        let (folder, here, there) = two();
        let state = |end: &str| sh(&folder.join(end).join("shop"), "git status --porcelain; git branch --show-current; cat price");
        let before = (state("here"), state("there"));
        let sent = send(&here, &there, "~/shop", "1a2b").unwrap().unwrap();
        assert_eq!((sent.branch.as_str(), sent.left), ("karas/1a2b", 2));
        let work = PathBuf::from(&sent.folder);
        assert_eq!(sh(&work, "cat price in/price; git branch --show-current; git status --porcelain"), "1\n2\nkaras/1a2b");

        // Nothing was done yet.
        assert_eq!(fetch(&here, &there, &sent.branch).unwrap(), Got { commits: vec![], left: 0 });
        sh(&work, "echo 5 > in/price; git commit -qam 'Dearer'; echo draft > note");
        let got = fetch(&here, &there, &sent.branch).unwrap();
        assert!(got.left == 1 && got.commits.len() == 1 && got.commits[0].ends_with(" Dearer"), "{got:?}");
        assert_eq!(sh(&here, "git show karas/1a2b:in/price"), "5");
        // It is told to go on, and that comes, too.
        assert!(clear(&there, &sent.branch).is_err(), "something isn't committed");
        sh(&work, "git add .; git commit -qm 'A note'");
        assert_eq!(fetch(&here, &there, &sent.branch).unwrap().commits.len(), 2);
        assert_eq!((state("here"), state("there")), before);
        assert!(!here.join("ran").exists() && !folder.join("there/shop/ran").exists() && !work.join("ran").exists());

        clear(&there, &sent.branch).unwrap();
        assert!(!work.exists() && sh(&folder.join("there/shop"), "git branch --list 'karas/*'").is_empty());
        assert!(fetch(&here, &there, &sent.branch).is_err());
    }

    #[test]
    fn what_was_changed_here_on_the_branch_is_not_lost() {
        let (_folder, here, there) = two();
        let sent = send(&here.join("in"), &there, "~/shop", "3c").unwrap().unwrap();
        assert!(sent.folder.ends_with("/karas/3c/in"));
        let work = PathBuf::from(&sent.folder);
        sh(&work, "echo 5 > price; git commit -qam there");
        fetch(&here, &there, &sent.branch).unwrap();
        let own = sh(&here, "git stash -q; git checkout -q karas/3c; echo 6 > in/price; git commit -qam here; git rev-parse HEAD; git checkout -q main");
        sh(&work, "echo 7 > price; git commit -qam there");
        assert!(fetch(&here, &there, &sent.branch).is_err());
        assert_eq!(sh(&here, "git rev-parse karas/3c"), own);
    }

    #[test]
    fn only_the_same_project_gets_code_and_only_a_job_gives_some() {
        let (folder, here, there) = two();
        sh(&folder, "mkdir there/plain; git init -q there/other; cd there/other; echo 1 > a; git add .; git commit -qm other");
        for other in ["~/plain", "~/other"] {
            assert_eq!(send(&here, &there, other, "1a").unwrap(), None, "{other}");
        }
        assert_eq!(send(&folder, &there, "~/shop", "1a").unwrap(), None);
        for branch in ["main", "karas/", "karas/../main", "karas/a b", "karas/-f"] {
            assert!(fetch(&here, &there, branch).is_err() && clear(&there, branch).is_err(), "{branch}");
        }
        assert_eq!(plain("git@github.com:A/b.git"), plain("https://github.com/a/b"));
        assert_eq!(plain("ssh://git@github.com/A/b.git/"), "github.com/a/b");
    }

    #[test]
    fn too_much_isn_t_sent() {
        let (_folder, here, there) = two();
        sh(&here, "head -c 9000000 /dev/urandom > big; git add big; git commit -qm big");
        let err = send(&here, &there, "~/shop", "1a").unwrap_err().to_string();
        assert!(err.contains("8 MB"), "{err}");
    }
}
