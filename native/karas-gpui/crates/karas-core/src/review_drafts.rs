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

use crate::config::{karas_config_dir, write_file_atomic};
use crate::i18n::Lang;
use crate::outbox::{Attachment, Extra, Queued};
use crate::review::{Anchor, Comment, Line, Picture, Review, Verdict};

/// By session, like `drafts.json`.
pub const REVIEW_DRAFTS_FILE: &str = "review-drafts.json";
/// A list of [`SentReview`], the latest last.
pub const REVIEW_HISTORY_FILE: &str = "review-history.json";
/// By session, the files that were looked at, with what they were then.
pub const VIEWED_FILE: &str = "review-viewed.json";

/// Of all sessions together. The oldest go first.
const MAX_HISTORY: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftComment {
    pub id: String,
    pub path: PathBuf,
    /// How the file is called in the message.
    pub file: String,
    pub anchor: Anchor,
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

    /// The review it makes. `now` gives the lines of a comment as they are, if they are there.
    pub fn review(&self, id: &str, now: impl Fn(&DraftComment) -> Option<Vec<Line>>) -> Review {
        let comment = |draft: &DraftComment| {
            let lines = now(draft);
            Comment {
                file: draft.file.clone(),
                is_outdated: lines.is_none(),
                lines: lines.unwrap_or_else(|| draft.anchor.lines.clone()),
                text: draft.text.trim().to_string(),
            }
        };
        Review {
            id: id.to_string(),
            verdict: self.verdict,
            opinion: self.opinion.trim().to_string(),
            comments: self.comments.iter().map(comment).collect(),
            pictures: Vec::new(),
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

    /// What this has that `was`, from which it was made, doesn't. Comments that were changed get
    /// ids of their own, as the others are still there.
    pub fn beyond(&self, was: &Self) -> Self {
        let old = |comment: &DraftComment| was.comments.iter().find(|c| c.id == comment.id);
        let own = |comment: &DraftComment| {
            let id = if old(comment).is_some() { format!("{}-new", comment.id) } else { comment.id.clone() };
            DraftComment { id, went_with: None, ..comment.clone() }
        };
        let is_new = |c: &&DraftComment| old(c).is_none_or(|old| old.text != c.text);
        let open = self.open.as_ref().filter(|open| open.is_new || open.written.trim() != open.comment.text);
        let mut beyond = Self {
            comments: self.comments.iter().filter(is_new).map(own).collect(),
            open: open.map(|open| OpenComment { comment: own(&open.comment), is_new: true, ..open.clone() }),
            ..Self::default()
        };
        if self.opinion.trim() != was.opinion.trim() {
            beyond.opinion = self.opinion.clone();
        }
        // By itself it says nothing about what.
        if !beyond.is_empty() {
            beyond.verdict = self.verdict;
        }
        beyond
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
    /// Its pictures as they were, if it is notes on pictures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<NotedPicture>,
}

impl SentReview {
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
    /// As it waits. `id` is that of the message it takes the place of.
    pub fn queued(&self, id: Option<String>, lang: Lang) -> Result<Queued> {
        let review = &self.sent.review;
        let new = Queued::new(review.message(), Vec::new());
        let extra = Extra { title: review.title(lang), data: serde_json::to_value(self)? };
        Ok(Queued { id: id.unwrap_or(new.id), text: new.text, extra: Some(extra), ..Queued::default() })
    }

    /// Notes on `pictures`, which were drawn as `drawn` for the session `pane`.
    pub fn of_notes(
        id: &str,
        text: &str,
        pictures: Vec<NotedPicture>,
        drawn: &[Attachment],
        pane: &str,
        session: &str,
    ) -> Self {
        let sent = |at: usize| drawn.get(at).map(|file| file.path.clone()).unwrap_or_default();
        let review = Review {
            id: id.to_string(),
            opinion: text.trim().to_string(),
            pictures: (0..).zip(&pictures).map(|(at, picture)| picture.as_sent(sent(at))).collect(),
            ..Review::default()
        };
        let (pane, session) = (pane.to_string(), session.to_string());
        let sent = SentReview { review, at: 0, pane, session, places: Vec::new(), pictures };
        Self { draft: ReviewDraft::default(), sent }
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
    pub marks: Vec<NoteMark>,
}

/// What a diagram is drawn from, which stays sharp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DrawnFrom {
    Mermaid(String),
    Svg(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteMark {
    /// What was drawn, or the only point that was clicked, as parts of the width and the height.
    pub line: Vec<[f32; 2]>,
    pub text: String,
}

impl NotedPicture {
    /// The copy of it as it was, whatever became of the file.
    pub fn copy(&self) -> PathBuf {
        pictures_dir().join(format!("{}.png", self.id))
    }

    fn as_sent(&self, sent: String) -> Picture {
        let notes = self.marks.iter().map(|mark| mark.text.trim().to_string()).collect();
        Picture { name: self.name.split_whitespace().collect::<Vec<_>>().join(" "), sent, notes }
    }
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

fn load_from<T: DeserializeOwned + Default>(dir: &Path, file_name: &str) -> T {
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

    fn comment(id: &str) -> DraftComment {
        let line = Line { kind: LineKind::Added, number: Some(1), text: "code".into() };
        DraftComment {
            id: id.into(),
            path: "/work/f".into(),
            file: "f".into(),
            anchor: Anchor::alone(vec![line]),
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
