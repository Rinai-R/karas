//! What is written about changes: reviews that weren't sent yet, and those that were. Karas keeps
//! them in files of their own beside `drafts.json`.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::review::page::OnPage;
use crate::review::passage::Passage;
use crate::review::{Anchor, Change, Comment, Hole, Line, Picture, Review, Verdict};
use crate::sessions::outbox::{Attachment, Extra, Queued};
use crate::system::config::{karas_config_dir, write_file_atomic};
use crate::system::i18n::{Lang, tr};

/// By session, like `drafts.json`.
pub const REVIEW_DRAFTS_FILE: &str = "review-drafts.json";
/// A list of [`SentReview`], the latest last.
pub const REVIEW_HISTORY_FILE: &str = "review-history.json";
/// By session, the files that were looked at, with what they were then.
pub const VIEWED_FILE: &str = "review-viewed.json";

/// Of all sessions together. The oldest go first.
const MAX_HISTORY: usize = 200;

/// What a change starts from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compared {
    Commit(String),
    /// As [`super::snapshot`] has it, with files that git doesn't know.
    Tree(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftComment {
    pub id: String,
    pub path: PathBuf,
    /// How the file is called in the message.
    pub file: String,
    pub anchor: Anchor,
    /// What its file was compared with. `None` is the last commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Compared>,
    pub text: String,
    /// When it was begun, in milliseconds.
    #[serde(default)]
    pub at: i64,
    /// The review it was sent with when that seemed to fail. If it arrived all the same, the
    /// transcript tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went_with: Option<String>,
}

/// A comment that is being written or changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenComment {
    /// As it was before, or without text if it is new.
    pub comment: DraftComment,
    pub is_new: bool,
    pub written: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReviewDraft {
    pub verdict: Verdict,
    pub opinion: String,
    pub comments: Vec<DraftComment>,
    pub open: Option<OpenComment>,
    /// As [`DraftComment::went_with`], for the opinion and the verdict.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub went_with: Option<String>,
}

impl ReviewDraft {
    pub fn is_empty(&self) -> bool {
        self.verdict == Verdict::default()
            && self.opinion.trim().is_empty()
            && self.comments.is_empty()
            && self.open.is_none()
    }

    /// It would make a review that isn't empty.
    pub fn can_go(&self) -> bool {
        self.verdict == Verdict::Approve
            || !self.opinion.trim().is_empty()
            || !self.comments.is_empty()
    }

    /// The review it makes. `now` gives the lines of a comment as they are, if they are there, and
    /// where they were if all of them were removed.
    pub fn review(&self, id: &str, now: impl Fn(&DraftComment) -> Option<(Vec<Line>, Option<Hole>)>) -> Review {
        let comment = |draft: &DraftComment| {
            let now = now(draft);
            let is_outdated = now.is_none();
            let (lines, hole) = now.unwrap_or_else(|| (draft.anchor.lines.clone(), None));
            Comment {
                file: draft.file.clone(),
                is_outdated,
                lines,
                hole,
                text: draft.text.trim().to_string(),
            }
        };
        Review {
            id: id.to_string(),
            verdict: self.verdict,
            opinion: self.opinion.trim().to_string(),
            comments: self.comments.iter().map(comment).collect(),
            pictures: Vec::new(),
            passages: Vec::new(),
            follows: None,
        }
    }

    /// Adds what is being written to the comments, if it says something.
    pub fn settle(&mut self) -> Option<String> {
        let open = self.open.take().filter(|open| !open.written.trim().is_empty())?;
        let text = open.written.trim().to_string();
        let comment = DraftComment { text, went_with: None, ..open.comment };
        let id = comment.id.clone();
        match self.comments.iter_mut().find(|c| c.id == id) {
            Some(was) => *was = comment,
            None => self.comments.push(comment),
        }
        Some(id)
    }

    /// Puts what was written earlier before this.
    pub fn put_before(&mut self, mut earlier: Self) {
        if self.open.is_some() {
            earlier.settle();
        }
        self.open = self.open.take().or(earlier.open);
        self.went_with = self.went_with.take().or(earlier.went_with);
        if self.verdict == Verdict::default() {
            self.verdict = earlier.verdict;
        }
        earlier.comments.append(&mut self.comments);
        self.comments = earlier.comments;
        let opinions = [earlier.opinion.trim(), self.opinion.trim()];
        self.opinion = opinions.into_iter().filter(|o| !o.is_empty()).collect::<Vec<_>>().join("\n\n");
    }

    /// Takes back what was sent as the review `id` and didn't arrive, before what was written since.
    pub fn take_back(&mut self, mut earlier: Self, id: &str) {
        for comment in &mut earlier.comments {
            comment.went_with = Some(id.to_string());
        }
        earlier.went_with = Some(id.to_string());
        self.put_before(earlier);
    }

    /// The session has `review`: takes out what of it came back. Whether there was any.
    pub fn arrived(&mut self, review: &Review) -> bool {
        let was = self.comments.len();
        self.comments.retain(|c| c.went_with.as_deref() != Some(&review.id));
        let whole = self.went_with.take_if(|id| *id == review.id).is_some();
        if whole && self.verdict == review.verdict {
            self.verdict = Verdict::default();
        }
        let any = whole || self.comments.len() != was;
        if any && !review.opinion.is_empty() {
            let rest = self.opinion.trim().strip_prefix(&review.opinion).map(|o| o.trim().to_string());
            self.opinion = rest.unwrap_or_else(|| std::mem::take(&mut self.opinion));
        }
        any
    }
}

/// A note on a part of an answer, that is being written or was sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassageNote {
    pub id: String,
    /// The message it is on, as the conversation knows it.
    pub message: String,
    pub passage: Passage,
    pub text: String,
}

/// A review that was sent, with the code as it was then.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentReview {
    pub review: Review,
    /// In milliseconds.
    pub at: i64,
    pub pane: String,
    /// What its agent calls the session, which stays when that goes on in another terminal.
    #[serde(default)]
    pub session: String,
    /// Where the code of each comment was.
    #[serde(default)]
    pub places: Vec<(PathBuf, Anchor)>,
    /// Its pictures as they were, if it is notes on pictures. With `follows` these are all, also
    /// those that weren't changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<NotedPicture>,
    /// The notes on what the agent said.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passages: Vec<PassageNote>,
    /// The notes that it changes, as they were before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows: Option<Base>,
}

impl SentReview {
    /// It is a review of code, and no notes.
    pub fn is_on_code(&self) -> bool {
        self.pictures.is_empty() && self.passages.is_empty()
    }

    /// The pictures that its review tells of, in that order.
    pub fn shown(&self) -> Vec<NotedPicture> {
        match &self.follows {
            Some(base) => base.changed(&self.pictures).into_iter().map(|(picture, _)| picture).collect(),
            None => self.pictures.clone(),
        }
    }

    pub fn is_of(&self, pane: &str, session: &str) -> bool {
        self.pane == pane || (!session.is_empty() && self.session == session)
    }
}

/// A review that is submitted, with what it takes to change it again and to keep it once it is sent.
/// If it has to wait it is in the queue, and nowhere else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outgoing {
    pub draft: ReviewDraft,
    pub sent: SentReview,
}

impl Outgoing {
    /// As it waits.
    pub fn queued(&self, lang: Lang) -> Result<Queued> {
        let review = &self.sent.review;
        let new = Queued::new(review.message(), Vec::new());
        let extra = Extra { title: review.title(lang), data: serde_json::to_value(self)? };
        Ok(Queued { extra: Some(extra), ..new })
    }

    /// Notes on `pictures`, or changes of those in `follows`. `drawn` are the files of [`to_draw`],
    /// for the session `pane`.
    pub fn of_notes(
        id: &str,
        text: &str,
        pictures: Vec<NotedPicture>,
        follows: Option<Base>,
        drawn: &[Attachment],
        pane: &str,
        session: &str,
    ) -> Self {
        let mut drawn = drawn.iter().map(|file| file.path.clone());
        let mut as_sent = |(picture, changes): (NotedPicture, Vec<Change>)| {
            let sent = if picture.marks.is_empty() { None } else { drawn.next() };
            picture.as_sent(sent.unwrap_or_default(), changes)
        };
        let told = match &follows {
            Some(base) => base.changed(&pictures).into_iter().map(&mut as_sent).collect(),
            None => pictures.iter().map(|picture| as_sent((picture.clone(), Vec::new()))).collect(),
        };
        let review = Review {
            id: id.to_string(),
            opinion: text.trim().to_string(),
            pictures: told,
            follows: follows.as_ref().map(|base| base.id.clone()),
            ..Review::default()
        };
        let (pane, session) = (pane.to_string(), session.to_string());
        let sent = SentReview { review, at: 0, pane, session, places: Vec::new(), pictures, passages: Vec::new(), follows };
        Self { draft: ReviewDraft::default(), sent }
    }

    /// Adds notes on what the agent said, which come after those on pictures.
    pub fn with_passages(mut self, passages: Vec<PassageNote>) -> Self {
        self.sent.review.passages = passages.iter().map(|note| note.passage.quoted(&note.text)).collect();
        self.sent.passages = passages;
        self
    }

    /// The review that waits as this message.
    pub fn of(message: &Queued) -> Result<Self> {
        let extra = message.extra.as_ref().context("it is only text")?;
        Ok(Self::deserialize(&extra.data)?)
    }
}

/// A picture that notes are being written on, or were.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotedPicture {
    /// Tells it from others, and names the copy of it that [`keep_picture`] made.
    pub id: String,
    /// How it is called in the message.
    pub name: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    pub size: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn_from: Option<DrawnFrom>,
    /// The address, if it is of a page in the browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    pub marks: Vec<NoteMark>,
}

/// What a diagram is drawn from, which stays sharp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DrawnFrom {
    Mermaid(String),
    Svg(String),
}

impl DrawnFrom {
    /// More than that would drown what is said about it, and only an SVG that a program wrote has it.
    const MOST: usize = 32_000;

    /// As it goes with the notes, if it isn't too long for that.
    pub fn to_send(&self) -> Option<Self> {
        let tidy = |source: &str| {
            let lines = source.trim_end().trim_start_matches(['\r', '\n']).lines();
            lines.collect::<Vec<_>>().join("\n")
        };
        let tidy = match self {
            Self::Mermaid(source) => Self::Mermaid(tidy(source)),
            Self::Svg(source) => Self::Svg(tidy(source)),
        };
        Some(tidy).filter(|from| !from.source().is_empty() && from.source().len() <= Self::MOST)
    }

    pub fn source(&self) -> &str {
        let (Self::Mermaid(source) | Self::Svg(source)) = self;
        source
    }

    /// What an agent is asked to do with it.
    pub(super) fn ask(&self, lang: Lang) -> &'static str {
        match self {
            Self::Mermaid(_) => tr(
                lang,
                "It is drawn from the Mermaid source below. Make the changes in that source and not in the image: edit it in its file, or reply with the whole diagram in a ```mermaid block.",
                "这张图由下面的 Mermaid 源码画成。请改源码，不要改图片：源码在文件里就改那个文件，否则把整张图放在 ```mermaid 代码块里回复。",
            ),
            Self::Svg(_) => tr(
                lang,
                "It is drawn from the SVG source below. Make the changes in that source and not in the image: edit it in its file, or reply with the whole drawing in an ```svg block.",
                "这张图由下面的 SVG 源码画成。请改源码，不要改图片：源码在文件里就改那个文件，否则把整张图放在 ```svg 代码块里回复。",
            ),
        }
    }

    /// The lines around it, which are longer than any like them within.
    pub(super) fn fences(&self) -> [String; 2] {
        let longest = self.source().split(|c| c != '`').map(str::len).max().unwrap_or_default();
        let fence = "`".repeat((longest + 1).max(3));
        let kind = if matches!(self, Self::Mermaid(_)) { "mermaid" } else { "svg" };
        [format!("{fence}{kind}"), fence]
    }

    /// The source with what to do with it, for whoever reads it as text.
    pub fn quoted(&self, lang: Lang) -> String {
        let [open, close] = self.fences();
        format!("{}\n{open}\n{}\n{close}", self.ask(lang), self.source())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteMark {
    /// What was drawn, or the only point that was clicked, as parts of the width and the height.
    pub line: Vec<[f32; 2]>,
    pub text: String,
    /// The number that the agent knows it by, once it was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<usize>,
    /// What of the page it is on, as long as it wasn't moved in the picture, where nobody knows that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<OnPage>,
    /// `line` are two corners of a box around what was clicked on a page, and nothing was drawn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_box: bool,
}

/// Stands for the place of a note that is only in the picture.
const ONLY_SEEN: &str = "see the picture";

impl NotedPicture {
    /// The copy of it as it was, whatever became of the file.
    pub fn copy(&self) -> PathBuf {
        pictures_dir().join(format!("{}.png", self.id))
    }

    fn as_sent(&self, sent: String, changes: Vec<Change>) -> Picture {
        let notes = match changes.is_empty() {
            true => self.marks.iter().map(|mark| mark.text.trim().to_string()).collect(),
            false => Vec::new(),
        };
        let name = self.name.split_whitespace().collect::<Vec<_>>().join(" ");
        // Without a picture all notes on it are taken back.
        let drawn_from = self.drawn_from.as_ref().filter(|_| !sent.is_empty()).and_then(DrawnFrom::to_send);
        let mut told = Picture { name, sent, notes, places: Vec::new(), changes, drawn_from };
        let marks: Vec<_> = match told.changes.is_empty() {
            true => self.marks.iter().collect(),
            false => {
                let of = |number| self.marks.iter().find(|mark| mark.number == Some(number));
                told.numbers_now().into_iter().filter_map(of).collect()
            }
        };
        if marks.iter().any(|mark| mark.on.is_some()) {
            let place = |on: &OnPage| on.thing.place();
            told.places = marks.iter().map(|mark| mark.on.as_ref().map_or(ONLY_SEEN.into(), place)).collect();
        }
        told
    }
}

/// Notes that were sent, while they are being changed. A number keeps its note, and that of one
/// that was taken back isn't used again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Base {
    /// That of the review they were first sent with.
    pub id: String,
    /// The highest number there ever was.
    pub used: usize,
    pub pictures: Vec<NotedPicture>,
}

impl Base {
    /// What was `sent` last, to be changed from there.
    pub fn of(sent: &SentReview) -> Self {
        let mut pictures = sent.pictures.clone();
        let used = sent.follows.as_ref().map_or(0, |base| base.used);
        let used = give_numbers(&mut pictures, used);
        pictures.retain(|picture| !picture.marks.is_empty());
        let id = sent.follows.as_ref().map_or(&sent.review.id, |base| &base.id).clone();
        Self { id, used, pictures }
    }

    /// The pictures on which `now` has other notes, and what is changed about these.
    pub fn changed(&self, now: &[NotedPicture]) -> Vec<(NotedPicture, Vec<Change>)> {
        let mut now = now.to_vec();
        let gone = self.pictures.iter().filter(|was| !now.iter().any(|picture| picture.id == was.id));
        let gone: Vec<_> = gone.map(|was| NotedPicture { marks: Vec::new(), ..was.clone() }).collect();
        now.extend(gone);
        give_numbers(&mut now, self.used);
        let all = now.into_iter().map(|picture| {
            let was = self.pictures.iter().find(|was| was.id == picture.id).map_or(&[][..], |was| &was.marks);
            let changes = changes(was, &picture.marks);
            (picture, changes)
        });
        all.filter(|(_, changes)| !changes.is_empty()).collect()
    }
}

impl NoteMark {
    /// It marks the same, but for the rounding each time it is opened.
    fn is_where(&self, other: &Self) -> bool {
        let near = |(a, b): (&[f32; 2], &[f32; 2])| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5;
        self.line.len() == other.line.len() && self.line.iter().zip(&other.line).all(near)
    }
}

fn changes(was: &[NoteMark], now: &[NoteMark]) -> Vec<Change> {
    let words = |mark: Option<&NoteMark>| mark.map(|mark| mark.text.trim().to_string());
    let mut numbers: Vec<usize> = was.iter().chain(now).filter_map(|mark| mark.number).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let changes = numbers.into_iter().map(|number| {
        let of = |marks: &'_ [NoteMark]| marks.iter().position(|mark| mark.number == Some(number));
        let (was, now) = (of(was).map(|at| &was[at]), of(now).map(|at| &now[at]));
        let moved = was.zip(now).is_some_and(|(was, now)| !was.is_where(now));
        Change { number, was: words(was), now: words(now), moved }
    });
    changes.filter(|change| change.moved || change.was != change.now).collect()
}

/// The numbers of marks, of which some have theirs already. `first` is the highest one before.
pub fn numbers(given: impl IntoIterator<Item = Option<usize>>, first: usize) -> Vec<usize> {
    let mut last = first;
    let next = |given: Option<usize>| given.unwrap_or_else(|| { last += 1; last });
    given.into_iter().map(next).collect()
}

/// Gives a number to those that have none, and returns the highest.
pub fn give_numbers(pictures: &mut [NotedPicture], used: usize) -> usize {
    let given = pictures.iter().flat_map(|picture| &picture.marks).map(|mark| mark.number);
    let numbers = numbers(given.collect::<Vec<_>>(), used);
    let marks = pictures.iter_mut().flat_map(|picture| &mut picture.marks);
    marks.zip(&numbers).for_each(|(mark, number)| mark.number = Some(*number));
    numbers.into_iter().max().unwrap_or_default().max(used)
}

/// The pictures that go with a message, in this order.
pub fn to_draw(pictures: &[NotedPicture], follows: Option<&Base>) -> Vec<NotedPicture> {
    let mut pictures = match follows {
        Some(base) => base.changed(pictures).into_iter().map(|(picture, _)| picture).collect(),
        None => pictures.to_vec(),
    };
    pictures.retain(|picture| !picture.marks.is_empty());
    pictures
}

pub fn count_marks(pictures: &[NotedPicture]) -> usize {
    pictures.iter().map(|picture| picture.marks.len()).sum()
}

fn pictures_dir() -> PathBuf {
    karas_config_dir().join("note-pictures")
}

/// Keeps a PNG of a picture that notes are written on.
pub fn keep_picture(id: &str, png: &[u8]) -> Result<()> {
    write_file_atomic(&pictures_dir(), &format!("{id}.png"), png).map(|_| ())
}

/// Deletes the copies that no draft and no message needs any more. Recent ones stay: a file that
/// can't be read just now may still name them.
pub fn drop_pictures(needed: &HashSet<String>) {
    const RECENT: Duration = Duration::from_secs(7 * 24 * 3600);
    drop_pictures_in(&pictures_dir(), needed, SystemTime::now() - RECENT);
}

fn drop_pictures_in(dir: &Path, needed: &HashSet<String>, before: SystemTime) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let id = path.file_stem().unwrap_or_default().to_string_lossy();
        let is_old = entry.metadata().and_then(|about| about.modified()).is_ok_and(|at| at < before);
        if is_old && !needed.contains(&*id) {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Reads one of these files. What can't be read is put aside, as saving would write over it.
pub fn load_reviews<T: DeserializeOwned + Default>(file_name: &str) -> T {
    load_from(&karas_config_dir(), file_name)
}

pub(super) fn load_from<T: DeserializeOwned + Default>(dir: &Path, file_name: &str) -> T {
    let file = dir.join(file_name);
    let read = match fs::read(&file) {
        Err(err) if err.kind() == ErrorKind::NotFound => return T::default(),
        Err(err) => Err(err.to_string()),
        Ok(raw) => serde_json::from_slice(&raw).map_err(|err| err.to_string()),
    };
    read.unwrap_or_else(|err| {
        log::warn!("{file_name} can't be read: {err}");
        let _ = fs::rename(&file, dir.join(format!("{file_name}.broken")));
        T::default()
    })
}

/// Adds a review to those sent before, once.
pub fn keep_sent(history: &mut Vec<SentReview>, sent: SentReview) {
    if history.iter().any(|h| h.review.id == sent.review.id) {
        return;
    }
    history.push(sent);
    let more = history.len().saturating_sub(MAX_HISTORY);
    history.drain(..more);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::LineKind;
    use crate::review::page::Thing;

    fn comment(id: &str) -> DraftComment {
        let line = Line { kind: LineKind::Added, number: Some(1), text: "code".into() };
        DraftComment {
            id: id.into(),
            path: "/work/f".into(),
            file: "f".into(),
            anchor: Anchor::alone(vec![line]),
            from: None,
            text: id.into(),
            at: 0,
            went_with: None,
        }
    }

    fn draft(opinion: &str, ids: &[&str]) -> ReviewDraft {
        let comments = ids.iter().map(|id| comment(id)).collect();
        ReviewDraft { opinion: opinion.into(), comments, ..ReviewDraft::default() }
    }

    #[test]
    fn an_approval_without_a_word_comes_back_and_goes_like_any_other() {
        let sent = ReviewDraft { verdict: Verdict::Approve, ..ReviewDraft::default() };
        assert!(sent.can_go() && !sent.is_empty());
        let review = sent.review("r1", |_| None);
        let mut now = ReviewDraft::default();
        now.take_back(sent, "r1");
        assert_eq!(now.verdict, Verdict::Approve);
        assert!(now.arrived(&review) && now.is_empty() && !now.can_go());
        assert!(!now.arrived(&review));
    }

    #[test]
    fn what_came_back_goes_once_it_turns_out_to_have_arrived() {
        let sent = draft("Fine.", &["a", "b"]);
        let review = sent.review("r1", |_| None);
        let mut now = draft("Later.", &["c"]);
        now.take_back(sent, "r1");
        assert_eq!(now.opinion, "Fine.\n\nLater.");
        assert_eq!(now.comments.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        // One of them was changed since, so it isn't what the session has.
        now.comments[1].went_with = None;
        assert!(!now.arrived(&Review { id: "r2".into(), ..review.clone() }));
        assert!(now.arrived(&review));
        assert_eq!(now.opinion, "Later.");
        assert_eq!(now.comments.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["b", "c"]);
    }

    #[test]
    fn what_is_being_written_is_never_lost_when_two_drafts_become_one() {
        let open = |id: &str| {
            let comment = DraftComment { text: String::new(), ..comment(id) };
            Some(OpenComment { comment, is_new: true, written: format!(" {id} ") })
        };
        let mut later = ReviewDraft { open: open("d"), ..draft("", &["c"]) };
        later.put_before(ReviewDraft { open: open("b"), ..draft("First.", &["a"]) });
        assert_eq!(later.comments.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!((later.open.unwrap().comment.id.as_str(), later.opinion.as_str()), ("d", "First."));
        let mut alone = draft("", &[]);
        alone.put_before(ReviewDraft { open: open("b"), ..draft("", &[]) });
        assert!(alone.comments.is_empty() && alone.open.is_some());
    }

    #[test]
    fn a_file_that_is_broken_is_put_aside() {
        let dir = std::env::temp_dir().join(format!("karas-reviews-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let read = || load_from::<Vec<SentReview>>(&dir, "h.json");
        assert!(read().is_empty() && !dir.join("h.json.broken").exists());
        fs::write(dir.join("h.json"), "[{\"review\":").unwrap();
        assert!(read().is_empty() && !dir.join("h.json").exists());
        assert_eq!(fs::read_to_string(dir.join("h.json.broken")).unwrap(), "[{\"review\":");
        fs::write(dir.join("h.json"), "[]").unwrap();
        assert!(read().is_empty() && dir.join("h.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_review_is_kept_once_and_the_oldest_go() {
        let sent = |n: usize| SentReview {
            review: draft("", &["a"]).review(&n.to_string(), |_| None),
            at: n as i64,
            pane: "hc:t1".into(),
            session: String::new(),
            places: Vec::new(),
            pictures: Vec::new(),
            passages: Vec::new(),
            follows: None,
        };
        let mut history = Vec::new();
        for n in (0..MAX_HISTORY + 2).chain([MAX_HISTORY]) {
            keep_sent(&mut history, sent(n));
        }
        assert_eq!((history.len(), history[0].at), (MAX_HISTORY, 2));
    }

    /// As Karas 0.3.2 wrote them.
    #[test]
    fn what_was_written_before_there_were_notes_on_pictures_is_still_read() {
        let anchor = r#"{"lines":[{"kind":"added","number":3,"text":"code"}],"before":[],"after":[],"at":2,"of":7}"#;
        let comment = r#"{"file":"f","lines":[{"kind":"added","number":3,"text":"code"}],"is_outdated":false,"text":"Why?"}"#;
        let draft = format!(
            r#"{{"verdict":"changes","opinion":"Two things.","comments":[{{"id":"c1","path":"/work/f","file":"f","anchor":{anchor},"text":"Why?","at":5}}],"open":null}}"#
        );
        let sent = format!(
            r#"{{"review":{{"id":"r1","verdict":"changes","opinion":"Two things.","comments":[{comment}]}},"at":9,"pane":"hc:t1","session":"s","places":[["/work/f",{anchor}]]}}"#
        );
        let dir = std::env::temp_dir().join(format!("karas-reviews-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(REVIEW_DRAFTS_FILE), format!(r#"{{"hc:t1":{draft}}}"#)).unwrap();
        fs::write(dir.join(REVIEW_HISTORY_FILE), format!("[{sent}]")).unwrap();
        let drafts: std::collections::HashMap<String, ReviewDraft> = load_from(&dir, REVIEW_DRAFTS_FILE);
        assert_eq!(drafts["hc:t1"].comments[0].text, "Why?");
        let history: Vec<SentReview> = load_from(&dir, REVIEW_HISTORY_FILE);
        assert_eq!((history[0].review.comments.len(), history[0].places.len()), (1, 1));
        assert_eq!(serde_json::to_string(&history).unwrap(), format!("[{sent}]"), "0.3.2 can't read it");
        let data = format!(r#"{{"draft":{draft},"sent":{sent}}}"#);
        let queued = format!(r#"{{"id":"q","text":"t","attachments":[],"extra":{{"title":"Review","data":{data}}}}}"#);
        let out = Outgoing::of(&serde_json::from_str(&queued).unwrap()).unwrap();
        assert_eq!((out.sent, out.draft), (history[0].clone(), drafts["hc:t1"].clone()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_marks_on_a_page_are_on_goes_with_new_notes_and_with_changes() {
        let on = |tag: &str| {
            let [text, selector, source, html] = [String::new(), format!("main > {tag}"), String::new(), String::new()];
            let thing = Thing { tag: tag.into(), text, selector, source, html, drawn: false };
            Some(OnPage { thing, signs: serde_json::json!({ "own": tag }), at: [1.0, 2.0, 30.0, 40.0] })
        };
        let mark = |x: f32, text: &str, on| NoteMark { line: vec![[x, 0.5]], text: text.into(), number: None, on, is_box: false };
        let page = |marks: Vec<NoteMark>| NotedPicture {
            id: "p".into(),
            name: "localhost:5173 · 400 px".into(),
            title: "Shop".into(),
            source_path: None,
            size: [400, 600],
            drawn_from: None,
            page: Some("http://localhost:5173/".into()),
            marks,
        };
        let file = Attachment { name: "p.png".into(), path: "/files/t1/p.png".into() };
        let send = |marks, follows| Outgoing::of_notes("aa", "", vec![page(marks)], follows, std::slice::from_ref(&file), "t1", "");
        let first = send(vec![mark(0.1, "Larger", on("h1")), mark(0.2, "Here", None), mark(0.3, "Go", on("a"))], None).sent;
        assert_eq!(first.review.pictures[0].places, ["h1 · main > h1", "see the picture", "a · main > a"]);
        assert_eq!(Review::read(&first.review.message()), Some(first.review.clone()));
        // Notes on what the agent said come after where those on the page are.
        let mut both = first.review.clone();
        let said = crate::review::Quoted { place: "In your message".into(), lines: vec!["Done.".into()], text: "Is it?".into() };
        both.passages.push(said);
        assert!(both.message().contains("\n4. In your message:\n> Done.\n\nIs it?"), "{}", both.message());
        assert_eq!(Review::read(&both.message()), Some(both));
        // What is kept of it can be read again, with what the page knows it by.
        let kept = serde_json::to_string(&first).unwrap();
        assert_eq!(serde_json::from_str::<SentReview>(&kept).unwrap(), first);

        let base = Base::of(&first);
        let mut now = base.pictures[0].marks.clone();
        now.remove(2);
        now[0].text = "Smaller".into();
        now.push(mark(0.4, "New", on("nav")));
        let second = send(now, Some(base)).sent.review;
        let changed: Vec<_> = second.changes().map(|change| (change.number, change.now.is_some())).collect();
        assert_eq!(changed, [(1, true), (3, false), (4, true)]);
        assert_eq!(second.pictures[0].places, ["h1 · main > h1", "nav · main > nav"]);
        let message = second.message();
        assert!(message.contains("\n1. h1 · main > h1\n4. nav · main > nav\n</karas-review>"), "{message}");
        assert_eq!(Review::read(&message), Some(second));
        // Pictures that are of no page have none.
        let plain = send(vec![mark(0.1, "Larger", None)], None).sent.review;
        assert!(plain.pictures[0].places.is_empty());
    }

    #[test]
    fn a_number_keeps_its_note_through_all_changes() {
        let mark = |text: &str| NoteMark { line: vec![[0.5, 0.5]], text: text.into(), number: None, on: None, is_box: false };
        let picture = |id: &str, marks: &[&str]| NotedPicture {
            id: id.into(),
            name: id.into(),
            title: id.into(),
            source_path: None,
            size: [10, 10],
            drawn_from: None,
            page: None,
            marks: marks.iter().map(|text| mark(text)).collect(),
        };
        let file = |path: &str| Attachment { name: path.into(), path: path.into() };
        let first = vec![picture("a", &["one", "two"]), picture("b", &["three"])];
        let sent = Outgoing::of_notes("r1", "", first, None, &[file("/1"), file("/2")], "p", "s").sent;
        let base = Base::of(&sent);
        assert_eq!((base.id.as_str(), base.used), ("r1", 3));
        assert!(base.changed(&base.pictures).is_empty());

        // The second is changed, the last taken back, and there is a new one before both.
        let mut now = base.pictures.clone();
        now[0].marks.insert(0, mark("new"));
        now[0].marks[2].text = "zwei".into();
        now[1].marks.clear();
        assert_eq!(to_draw(&now, Some(&base)).iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["a"]);
        let sent = Outgoing::of_notes("r2", "", now, Some(base), &[file("/3")], "p", "s").sent;
        let changes: Vec<_> = sent.review.changes().map(|c| (c.number, c.was.as_deref(), c.now.as_deref())).collect();
        let two = (2, Some("two"), Some("zwei"));
        assert_eq!(changes, [two, (4, None, Some("new")), (3, Some("three"), None)]);
        assert_eq!((sent.review.pictures[0].sent.as_str(), sent.review.pictures[1].sent.as_str()), ("/3", ""));
        assert_eq!(sent.shown().len(), 2);
        assert_eq!(Review::read(&sent.review.message()), Some(sent.review.clone()));

        // The one that was taken back and the new one leave their numbers to nobody.
        let base = Base::of(&sent);
        assert_eq!((base.id.as_str(), base.used, base.pictures.len()), ("r1", 4, 1));
        let mut now = base.pictures.clone();
        now[0].marks.remove(0);
        let sent = Outgoing::of_notes("r3", "", now, Some(base), &[file("/4")], "p", "s").sent;
        let mut now = Base::of(&sent).pictures;
        now[0].marks.push(mark("last"));
        assert_eq!(Base::of(&sent).changed(&now)[0].1[0].number, 5);
    }

    #[test]
    fn a_mark_that_was_moved_is_a_change_and_rounding_is_none() {
        let mark = |x: f32| NoteMark { line: vec![[x, 0.5], [x + 0.1, 0.7]], text: "Here".into(), number: Some(1), on: None, is_box: false };
        // As the viewer has it in between.
        let rounded = [1799.0_f32, 1213.0, 7.0].map(|wide| (0.123_456_7 * wide) / wide);
        for x in rounded {
            assert!(changes(&[mark(0.123_456_7)], &[mark(x)]).is_empty(), "{x}");
        }
        let moved = changes(&[mark(0.2)], &[mark(0.201)]);
        assert!(moved.len() == 1 && moved[0].is_only_moved(), "{moved:?}");
        let cut = NoteMark { line: vec![[0.2, 0.5]], ..mark(0.2) };
        assert!(changes(&[mark(0.2)], &[cut])[0].moved);
    }

    #[test]
    fn only_old_pictures_that_nobody_needs_are_deleted() {
        let dir = std::env::temp_dir().join(format!("karas-pictures-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for name in ["needed.png", "not.png"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        let needed = HashSet::from(["needed".to_string()]);
        let names = || fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
        drop_pictures_in(&dir, &needed, SystemTime::now() - Duration::from_secs(60));
        assert_eq!(names().len(), 2);
        drop_pictures_in(&dir, &needed, SystemTime::now() + Duration::from_secs(60));
        assert_eq!(names(), ["needed.png"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
