//! Selecting in the diff of a change, and writing about what was selected.

use karas_core::outbox::Editor;
use karas_core::review::{Comment, Line, LineKind, Review, Verdict};
use karas_core::transcript::ChatItemKind;
use serde_json::json;

use super::*;
use crate::chat_selection::selected_text;

const OLD: &str = r#"import { readFile } from "node:fs/promises";

export type Stop = {
  name: string;
  day: number;
  minutes: number;
};

export async function loadTrip(path: string): Promise<Stop[]> {
  const text = await readFile(path, "utf8");
  return JSON.parse(text);
}

export function stopsOn(stops: Stop[], day: number): Stop[] {
  const found = stops.filter((s) => s.day === day);
  return found;
}

export function total(stops: Stop[]): number {
  let sum = 0;
  for (const stop of stops) {
    sum += stop.minutes;
  }
  return sum;
}

export function label(stop: Stop): string {
  return stop.name + " (" + stop.minutes + ")";
}
"#;

const FOUND: &str = "  return found;\n";
const SORTED: &str = "\n  // 最早的排在最前面\n  return found.sort((a, b) => a.start - b.start);\n";
const LABEL: &str = r#"stop.name + " (" + stop.minutes + ")""#;

fn write(home: &std::path::Path, file: &str, text: &str) {
    let file = home.join("work").join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn git(cwd: &std::path::Path, args: &[&str]) {
    let mut git = std::process::Command::new("git");
    git.args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).current_dir(cwd);
    assert!(git.status().unwrap().success(), "git {args:?}");
}

/// A session whose folder has two changed files.
pub(super) fn a_change(core: &FakeCore, agent: &str) {
    let address = core.add_session(agent, "work");
    let cwd = PathBuf::from(core.terminal(&address)["cwd"].as_str().unwrap());
    let home = cwd.parent().unwrap();
    let git = |args: &[&str]| git(&cwd, args);
    write(home, "src/trip.ts", OLD);
    write(home, "README.md", "# 旅行网站\n\n一周的行程。\n");
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    write(home, "src/trip.ts", &changed());
    write(home, "README.md", "# 旅行网站\n\n一周的行程，按天排好。\n");
    if agent == "omp" {
        core.record(&address, json!({ "role": "user", "content": [{ "type": "text", "text": "把每天的行程按时间排好。" }] }));
        core.reply(&address, "排好了，最早的在最上面。改动在右侧面板里。");
    }
}

fn changed() -> String {
    let start = "  day: number;\n  start: number;\n";
    let text = OLD.replace("  day: number;\n", start).replace(FOUND, SORTED);
    text.replace(LABEL, "`${stop.name}（${stop.minutes} 分钟）`")
}

pub(super) fn open_panel(t: &mut E2e) {
    t.click("hdr-insp-toggle");
    t.until("the changes", |t| t.all("chg-").len() >= 2);
    t.run(700);
}

/// Folds or unfolds the change of this file.
pub(super) fn turn(t: &mut E2e, file: &str) {
    let ids = t.all("chg-/").into_iter();
    let row = ids.filter(|id| id.ends_with(file)).next().expect("its row");
    // With a long path the middle is the button that copies it.
    let row = t.bounds(&row);
    t.click_at(point(row.left() + px(14.0), row.center().y));
    t.run(800);
}

/// Scrolls the panel until all of a row or a comment shows, unless it does already.
fn bring(t: &mut E2e, id: &str) -> Bounds<Pixels> {
    let shows = |t: &E2e| t.find(id).filter(|at| at.size.height >= px(17.0));
    if shows(t).is_none() {
        let panel = t.app(|app, _| app.reviews.scroll.bounds());
        t.move_to(panel.center(), None);
        t.wheel(4000.0);
        for _ in 0..20 {
            if shows(t).is_some() {
                break;
            }
            t.wheel(-120.0);
        }
        // Past the edge, where it may be cut off.
        t.wheel(-60.0);
    }
    t.bounds(id)
}

/// The number beside the first row of `file` that has `code`.
pub(super) fn number(t: &mut E2e, file: &str, code: &str) -> Bounds<Pixels> {
    let (path, i) = t.app(|app, _| {
        let mut diffs = app.inspector_snap.diffs.iter();
        let (path, rows) = diffs.find(|(path, _)| path.ends_with(file)).expect("its diff");
        let row = |r: &crate::files_panel::CodeRow| r.number.is_some() && r.text.contains(code);
        (path.clone(), rows.iter().position(row).unwrap_or_else(|| panic!("no {code}")))
    });
    bring(t, &format!("chg-line-{}-{i}", path.display()))
}

/// Where the character `column` of that row is.
pub(super) fn code(t: &mut E2e, file: &str, code: &str, column: f32) -> Point<Pixels> {
    let number = number(t, file, code);
    point(number.right() + px(2.0 + 6.6 * column), number.top() + px(9.0))
}

/// Writes about lines of a change by dragging over their numbers.
pub(super) fn comment(t: &mut E2e, file: &str, from: &str, to: &str, words: &str) {
    number(t, file, to);
    let (from, to) = (number(t, file, from).center(), number(t, file, to).center());
    t.drag(from, to);
    t.bounds("review-comment-input");
    t.type_text(words);
    t.keys("cmd-enter");
    t.run(700);
}

/// Opens the form that sends what was written.
pub(super) fn finish(t: &mut E2e) {
    t.click("review-finish");
    t.bounds("review-opinion-input");
    t.run(300);
}

pub(super) fn submit(t: &mut E2e) {
    finish(t);
    t.click("review-submit");
}

fn start(t: &mut E2e) {
    t.until_text("排好了");
    open_panel(t);
    turn(t, "README.md");
    turn(t, "trip.ts");
}

fn sent(t: &E2e) -> Vec<String> {
    let calls = t.core.calls("terminal.send");
    calls.iter().map(|c| c["text"].as_str().unwrap().to_string()).collect()
}

/// What the comments that are shown say, without the one being written.
fn said(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| {
        let draft = app.reviews.drafts.get("hc:t1");
        draft.into_iter().flat_map(|d| &d.comments).map(|c| c.text.clone()).collect()
    })
}

fn history(t: &mut E2e) -> Vec<Review> {
    t.app(|app, _| app.reviews.history.iter().map(|sent| sent.review.clone()).collect())
}

/// The reviews in the conversation, as they were read from its transcript.
fn cards(t: &mut E2e) -> Vec<Review> {
    t.app(|app, _| {
        let items = app.feed.snapshot.items.iter();
        let review = |kind: &ChatItemKind| match kind {
            ChatItemKind::User { review, .. } => review.as_deref().cloned(),
            _ => None,
        };
        items.filter_map(|item| review(&item.kind)).collect()
    })
}

fn written(t: &mut E2e) -> (String, usize) {
    t.app(|app, cx| (app.composer_input.read(cx).text().to_string(), app.attachments.len()))
}

fn is(t: &E2e, state: &str) {
    t.core.set("t1", "status", json!({ "state": state }));
}

fn a_change_by_omp(core: &FakeCore) {
    a_change(core, "omp");
}

/// Where the only comment that is shown and says this is.
fn said_at(t: &mut E2e, text: &str) -> (String, Bounds<Pixels>) {
    let id = t.app(|app, _| {
        let draft = &app.reviews.drafts["hc:t1"];
        draft.comments.iter().find(|c| c.text == text).expect("the comment").id.clone()
    });
    let at = bring(t, &format!("review-said-{id}"));
    (id, at)
}

const TRICKY: &str = "```</karas-review>``` first, `then` <!-- sort -->";

#[test]
fn comments_on_several_files_go_as_one_message_past_the_composer() {
    e2e(a_change_by_omp, |t| {
        start(t);
        let file = t.home.join("notes.txt");
        std::fs::write(&file, "text").unwrap();
        t.app(|app, cx| app.attach_files(vec![file], cx));
        t.until("the file", |t| t.all("att-chip-").len() == 1);
        t.click("composer-input");
        t.type_text("half a thought");
        let draft = written(t);

        // A selection stays in its file, and is copied without numbers and signs.
        let (from, to) = (code(t, "README.md", "旅行网站", 0.0), code(t, "trip.ts", "found.sort", 19.0));
        t.drag(from, to);
        assert_eq!(selected_text().unwrap(), "# 旅行网站\n\n一周的行程。\n一周的行程，按天排好。");
        let from = code(t, "trip.ts", "return found;", 2.0);
        t.drag(from, to);
        t.keys("cmd-c");
        assert_eq!(t.clipboard(), "return found;\n\n  // 最早的排在最前面\n  return found.sort");

        t.click("diff-sel-comment");
        t.bounds("review-comment-input");
        t.type_text(TRICKY);
        t.keys("enter enter");
        t.type_text("> really");
        t.click("review-add");
        t.run(700);
        // By its number, in the file above.
        comment(t, "README.md", "按天排好", "按天排好", "写上时间。");
        finish(t);
        t.type_text("Nearly there.");
        assert!(sent(t).is_empty());
        t.click("review-submit");
        t.until("the review", |t| !cards(t).is_empty());

        let sent = sent(t);
        assert_eq!(sent.len(), 1);
        let review = Review::read(&sent[0]).expect("a review");
        assert_eq!(
            review.plain(),
            format!(
                "Review of your changes: 2 comments in 2 files. Verdict: comments only. This is \
                 feedback, I haven't decided on the changes. Lines after \">\" are the code, below \
                 them is what I say about it.\n\nNearly there.\n\nREADME.md:3\n\
                 > +一周的行程，按天排好。\n\n写上时间。\n\nsrc/trip.ts:17-19\n> -  return found;\n\
                 > +\n> +  // 最早的排在最前面\n\
                 > +  return found.sort((a, b) => a.start - b.start);\n\n{TRICKY}\n\n> really"
            )
        );
        assert_eq!(sent[0], review.message());
        // The conversation and the history have the same, with all numbers.
        assert_eq!(cards(t), [review.clone()]);
        assert_eq!(history(t), [review.clone()]);
        let numbers: Vec<_> = review.comments[1].lines.iter().map(|l| l.number.unwrap()).collect();
        assert_eq!(numbers, [16, 17, 18, 19]);

        assert_eq!(written(t), draft);
        assert!(said(t).is_empty());
        t.run(900);
        assert!(!t.sees("review-submit") && !t.text().contains("<karas-review "));
    });
}

#[test]
fn the_verdict_goes_along_and_an_approval_needs_no_comment() {
    e2e(a_change_by_omp, |t| {
        start(t);
        // There is nothing to say yet.
        submit(t);
        t.bounds("review-trouble");
        assert!(sent(t).is_empty());
        // The same goes for changes that are requested without saying which.
        t.click("review-verdict-changes");
        t.click("review-submit");
        t.bounds("review-trouble");
        t.click("review-verdict-approve");
        t.click("review-submit");
        t.until("the approval", |t| cards(t).len() == 1);
        assert_eq!(
            Review::read(&sent(t)[0]).unwrap().plain(),
            "Review of your changes. Verdict: approved. The changes are fine, go on."
        );
        // It arrives although it seems not to: nothing is left of it either.
        is(t, "idle");
        t.until("it to be free", |t| !t.sees("cmp-stop-btn"));
        t.core.fail_next("terminal.send", "timed out");
        finish(t);
        t.click("review-verdict-approve");
        t.click("review-submit");
        t.bounds("review-trouble");
        let verdict = |t: &mut E2e| t.app(|app, _| app.reviews.drafts["hc:t1"].verdict);
        assert_eq!(verdict(t), Verdict::Approve);
        let message = sent(t).pop().unwrap();
        t.core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": message }] }));
        t.until("the draft to go", |t| verdict(t) == Verdict::Comment);
        assert_eq!((history(t), cards(t).len()), (cards(t), 2));

        finish(t);
        t.click("review-verdict-changes");
        t.type_text("**Sort** it.");
        t.click("review-opinion-preview");
        t.run(300);
        assert!(t.sees("review-opinion-previewed") && !t.sees("review-opinion-input"));
        // What is typed now isn't written anywhere.
        t.type_text("lost");
        t.shot("preview");
        t.click("review-opinion-write");
        t.keys("cmd-enter");
        t.until("the third", |t| cards(t).len() == 3);
        let last = cards(t).pop().unwrap();
        assert_eq!((last.verdict, last.opinion.as_str()), (Verdict::Changes, "**Sort** it."));
        assert_eq!(written(t), (String::new(), 0));
    });
}

#[test]
fn a_file_that_was_viewed_is_folded_until_it_changes_again() {
    let first = |t: &mut E2e| {
        start(t);
        let marked = |t: &E2e, file: &str| {
            let ids = t.all("chg-view-").into_iter();
            ids.filter(|id| id.ends_with(file)).next().expect("its mark")
        };
        let code_shows = |t: &E2e| t.all("chg-line-").iter().any(|id| id.contains("trip.ts") && t.sees(id));
        // How many pixels of the ring are green, left and right of its middle.
        let green = |t: &mut E2e| {
            let at = t.bounds("review-ring");
            let ring = t.picture_of(at);
            let is_green = |p: &image::Rgba<u8>| p[1] > 120 && p[1] > p[0].saturating_add(50);
            let found = ring.enumerate_pixels().filter(|(.., p)| is_green(p));
            let (left, right): (Vec<_>, Vec<_>) = found.partition(|(x, ..)| *x < ring.width() / 2);
            (left.len(), right.len())
        };
        assert_eq!(green(t), (0, 0));
        let trip = marked(t, "trip.ts");
        t.click(&trip);
        t.until("it to fold", |t| !code_shows(t));
        let (left, right) = green(t);
        assert!(right > 20 && left < right / 5, "half of the ring: {left}, {right}");
        let away = t.bounds("chat-feed-scroll").center();
        t.move_to(away, None);
        t.run(500);
        t.shot("half");
        let readme = marked(t, "README.md");
        t.click(&readme);
        t.until("both", |t| viewed(t).len() == 2);
        t.shot("viewed");
        t.app(|app, cx| app.refresh_inspector(cx));
        t.run(900);
        assert_eq!(viewed(t), ["README.md", "trip.ts"]);

        let home = t.home.clone();
        write(&home, "src/trip.ts", &changed().replace("最早", "最晚"));
        t.app(|app, cx| app.refresh_inspector(cx));
        t.until("it to be news", |t| viewed(t).len() == 1);
    };
    e2e_and_again(a_change_by_omp, first, |t| {
        t.until_text("排好了");
        open_panel(t);
        assert_eq!(viewed(t), ["README.md"]);
    });
}

fn viewed(t: &mut E2e) -> Vec<String> {
    let name = |path: &PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    let mut names: Vec<_> = t.app(|app, _| app.reviews.viewed("hc:t1").map(name).collect());
    names.sort();
    names
}

#[test]
fn a_review_waits_in_line_and_keeps_its_place_while_it_is_changed() {
    e2e(a_change_by_omp, |t| {
        start(t);
        is(t, "working");
        t.bounds("cmp-stop-btn");
        t.send("first");
        comment(t, "trip.ts", "分钟", "分钟", "One.");
        submit(t);
        t.bounds("queued-review-1");
        t.send("third");
        t.run(900);
        comment(t, "README.md", "按天排好", "按天排好", "Later.");
        let queue = |t: &mut E2e| -> Vec<String> {
            t.app(|app, _| app.queue_view().waiting.iter().map(|q| q.text.clone()).collect())
        };
        let before = queue(t);
        assert_eq!((before.len(), sent(t).len()), (3, 0));

        // Cancelled, it is as it was, and so is what was begun since.
        t.click("queued-edit-1");
        t.run(900);
        assert_eq!((said(t), written(t)), (vec!["One.".to_string()], (String::new(), 0)));
        let (id, _) = said_at(t, "One.");
        t.click(&format!("review-delete-{id}"));
        t.click("queued-cancel-1");
        t.run(900);
        assert_eq!((said(t), queue(t)), (vec!["Later.".to_string()], before.clone()));

        t.click("queued-edit-1");
        t.run(900);
        let (id, _) = said_at(t, "One.");
        t.click(&format!("review-edit-{id}"));
        t.run(700);
        t.keys("cmd-a backspace");
        t.type_text("Two.");
        t.keys("cmd-enter");
        // Neither it nor what is behind it goes meanwhile.
        is(t, "idle");
        t.until("the first", |t| sent(t) == ["first"]);
        is(t, "idle");
        t.run(4000);
        assert_eq!((sent(t).len(), queue(t).len()), (1, 2));
        t.shot("editing");

        submit(t);
        t.until("the review", |t| sent(t).len() == 2);
        let review = Review::read(&sent(t)[1]).expect("a review");
        assert_eq!(review.comments.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Two."]);
        assert_eq!(said(t), ["Later."]);
        t.until("it in the history", |t| history(t).len() == 1);
        is(t, "idle");
        t.until("the third", |t| sent(t).len() == 3);
        assert_eq!(sent(t)[2], "third");
        assert_eq!(history(t), [review]);
    });
}

#[test]
fn a_queued_review_being_changed_can_go_at_once_or_be_removed() {
    e2e(a_change_by_omp, |t| {
        start(t);
        is(t, "working");
        t.bounds("cmp-stop-btn");
        for text in ["One.", "Other."] {
            comment(t, "trip.ts", "分钟", "分钟", text);
            submit(t);
            t.until("the form to go", |t| said(t).is_empty() && !t.sees("review-submit"));
            t.run(700);
        }
        t.click("queued-edit-0");
        t.run(900);
        comment(t, "README.md", "按天排好", "按天排好", "And this.");
        t.click("queued-send-0");
        t.until("it to go", |t| sent(t).len() == 1);
        let review = Review::read(&sent(t)[0]).expect("a review");
        let said_there: Vec<_> = review.comments.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(said_there, ["And this.", "One."]);

        t.click("queued-edit-0");
        t.run(900);
        assert_eq!(said(t), ["Other."]);
        t.click("queued-rm-0");
        t.run(900);
        assert!(said(t).is_empty() && !t.sees("composer-prompt-queue-strip"));
        is(t, "idle");
        t.run(1500);
        assert_eq!(sent(t).len(), 1);
        t.until("nothing left to keep", |t| t.app(|app, _| app.reviews.drafts.values().all(|d| d.is_empty())));
    });
}

const QUESTION: &str = "Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel";

#[test]
fn a_review_never_answers_a_question() {
    e2e(a_change_by_omp, |t| {
        start(t);
        comment(t, "trip.ts", "分钟", "分钟", "One.");
        t.core.set("t1", "screen", json!(QUESTION));
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
        t.bounds("prompt-opt-1");
        submit(t);
        t.bounds("review-trouble");
        t.run(1200);
        assert_eq!((sent(t).len(), said(t).len()), (0, 1));
        assert!(t.core.calls("terminal.keys").is_empty() && !t.sees("composer-prompt-queue-strip"));
        t.shot("asks");
        is(t, "idle");
        t.until("the question to go", |t| !t.sees("prompt-opt-1"));
        t.click("review-submit");
        t.until("the review", |t| sent(t).len() == 1 && said(t).is_empty());
    });
}

const APPROVAL: &str = "• Running touch a\n\n\n  Would you like to run the following command?\n\n  \
    $ touch a\n\n› 1. Yes, proceed (y)\n  2. No, and tell Codex what to do differently (esc)\n\n  \
    Press enter to confirm or esc to cancel";

#[test]
fn a_review_comes_back_from_a_question_only_the_screen_shows() {
    let silent = |core: &FakeCore| {
        a_change(core, "codex");
        core.set("t1", "status", json!(null));
    };
    e2e(silent, |t| {
        t.open_session("t1");
        open_panel(t);
        turn(t, "trip.ts");
        comment(t, "trip.ts", "分钟", "分钟", "One.");
        t.core.set("t1", "screen", json!(APPROVAL));
        submit(t);
        t.bounds("review-trouble");
        assert_eq!((sent(t).len(), said(t)), (0, vec!["One.".to_string()]));
        assert!(t.core.calls("terminal.keys").is_empty());
    });
}

#[test]
fn a_review_that_fails_can_be_sent_again_and_is_never_there_twice() {
    e2e(a_change_by_omp, |t| {
        start(t);
        comment(t, "trip.ts", "分钟", "分钟", "One.");
        t.core.fail_next("terminal.send", "no room");
        submit(t);
        t.bounds("review-trouble");
        t.shot("failed");
        assert_eq!((said(t), history(t).len()), (vec!["One.".to_string()], 0));
        submit(t);
        t.until("the review", |t| cards(t).len() == 1);
        t.run(900);
        assert_eq!((said(t).len(), history(t).len(), sent(t).len()), (0, 1, 2));

        // This time the session got it although sending seems to have failed.
        is(t, "idle");
        t.until("it to be free", |t| !t.sees("cmp-stop-btn"));
        comment(t, "README.md", "按天排好", "按天排好", "Two.");
        t.core.fail_next("terminal.send", "timed out");
        submit(t);
        t.bounds("review-trouble");
        assert_eq!(said(t), ["Two."]);
        let message = sent(t).pop().unwrap();
        t.core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": message }] }));
        t.until("the comment to go", |t| said(t).is_empty());
        t.run(900);
        assert!(!t.sees("review-trouble"));
        assert_eq!((history(t), cards(t).len(), sent(t).len()), (cards(t), 2, 3));
    });
}

/// What is said in each review that waits for the open session.
fn waiting(t: &mut E2e) -> Vec<Vec<String>> {
    let queue = t.app(|app, _| app.queue_view().waiting);
    let said = |review: Review| review.comments.into_iter().map(|c| c.text).collect();
    queue.iter().map(|q| said(Review::read(&q.text).expect("a review"))).collect()
}

/// Has the session work, and a review wait for it for each of these. Then writes one more comment.
fn queue_reviews(t: &mut E2e, texts: &[&str], own: &str) {
    start(t);
    is(t, "working");
    t.bounds("cmp-stop-btn");
    for (i, text) in texts.iter().enumerate() {
        comment(t, "trip.ts", "分钟", "分钟", text);
        submit(t);
        t.bounds(&format!("queued-review-{i}"));
        t.until("the form to go", |t| said(t).is_empty() && !t.sees("review-submit"));
        t.run(700);
    }
    comment(t, "README.md", "按天排好", "按天排好", own);
}

/// What a file in Karas's folder says.
fn kept(t: &E2e, file: &str) -> String {
    std::fs::read_to_string(t.home.join("config").join(file)).unwrap_or_default()
}

fn rewrite(t: &mut E2e, was: &str, text: &str) {
    let (id, _) = said_at(t, was);
    t.click(&format!("review-edit-{id}"));
    t.run(700);
    t.keys("cmd-a backspace");
    t.type_text(text);
    t.keys("cmd-enter");
    t.run(700);
}

#[test]
fn a_review_that_waits_is_kept_once_over_a_restart() {
    let first = |t: &mut E2e| {
        queue_reviews(t, &["Waits.", "Goes.", "Unwanted."], "Own.");
        t.until("the draft", |t| kept(t, "review-drafts.json").contains("Own."));
        t.run(700);
        assert!(kept(t, "queue.json").contains("Waits."));
        assert!(!kept(t, "review-drafts.json").contains("Waits."), "it is there twice");
        // While it is being changed, only what was changed is kept besides.
        t.click("queued-edit-0");
        t.run(900);
        comment(t, "trip.ts", "start: number", "start: number", "Unsaved.");
        t.until("the change", |t| kept(t, "review-drafts.json").contains("Unsaved."));
        assert!(!kept(t, "review-drafts.json").contains("Waits."), "it is there twice");
        rewrite(t, "Waits.", "Reworded.");
        t.until("the new words", |t| kept(t, "review-drafts.json").contains("Reworded."));
    };
    e2e_and_again(a_change_by_omp, first, |t| {
        t.until("the drafts", |t| !said(t).is_empty());
        assert_eq!(said(t), ["Reworded.", "Unsaved.", "Own."]);
        assert_eq!(waiting(t), [["Waits."], ["Goes."], ["Unwanted."]]);
        is(t, "idle");
        t.run(1500);
        assert!(sent(t).is_empty(), "nothing goes unasked");
        open_panel(t);
        turn(t, "README.md");
        turn(t, "trip.ts");
        t.shot("again");
    });
}

#[test]
fn a_review_that_waited_over_a_restart_can_be_changed_sent_and_removed() {
    let first = |t: &mut E2e| {
        queue_reviews(t, &["Waits.", "Goes.", "Unwanted."], "Own.");
        t.until("the draft", |t| kept(t, "review-drafts.json").contains("Own."));
    };
    e2e_and_again(a_change_by_omp, first, |t| {
        t.bounds("queued-edit-2");
        is(t, "idle");
        open_panel(t);
        turn(t, "README.md");
        turn(t, "trip.ts");
        t.click("queued-edit-0");
        t.until("its comment", |t| said(t) == ["Waits."]);
        t.bounds("queued-editing");
        t.run(900);
        t.shot("editing");
        t.click("queued-cancel-0");
        t.run(900);
        assert_eq!(said(t), ["Own."]);
        assert_eq!(waiting(t), [["Waits."], ["Goes."], ["Unwanted."]]);

        t.click("queued-edit-0");
        t.run(900);
        rewrite(t, "Waits.", "Changed.");
        submit(t);
        t.until("the change", |t| waiting(t) == [["Changed."], ["Goes."], ["Unwanted."]]);
        t.until("the draft", |t| said(t) == ["Own."]);
        t.click("queued-rm-2");
        t.until("it to go", |t| waiting(t).len() == 2);
        assert!(!kept(t, "queue.json").contains("Unwanted.") && history(t).is_empty());

        // It goes as any other does, and with all that was known of it.
        t.click("queued-send-1");
        t.until("the review", |t| cards(t).len() == 1);
        t.until("it in the history", |t| history(t).len() == 1);
        assert_eq!((history(t), waiting(t)), (cards(t), vec![vec!["Changed.".to_string()]]));
        assert_eq!(history(t)[0].comments[0].text, "Goes.");
        let places = t.app(|app, _| app.reviews.history[0].places.clone());
        assert!(places.len() == 1 && places[0].0.ends_with("src/trip.ts"));
        is(t, "idle");
        t.click("queue-resume");
        t.until("the other", |t| history(t).len() == 2);
        assert_eq!((said(t), sent(t).len()), (vec!["Own.".to_string()], 2));
    });
}

#[test]
fn a_review_of_which_nobody_knows_whether_it_arrived_stays_in_the_queue() {
    e2e(a_change_by_omp, |t| {
        queue_reviews(t, &["Lost?", "Next."], "Own.");
        t.core.break_at_next("terminal.send");
        is(t, "idle");
        t.until("the doubt", |t| t.sees("queued-note-0"));
        t.run(1500);
        assert_eq!((waiting(t), said(t)), (vec![vec!["Lost?".to_string()], vec!["Next.".into()]], vec!["Own.".into()]));
        assert_eq!((history(t).len(), sent(t).len()), (0, 1));
        assert!(!kept(t, "review-drafts.json").contains("Lost?"));
        t.shot("unsure");
        // The conversation tells after all that it did.
        let message = sent(t).pop().unwrap();
        t.core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": message }] }));
        t.until("it to leave the queue", |t| waiting(t) == [["Next."]]);
        assert_eq!((history(t), said(t)), (cards(t), vec!["Own.".to_string()]));

        // One that did not is sent again if someone says so.
        t.core.break_at_next("terminal.send");
        t.click("queue-resume");
        t.until("the doubt", |t| t.sees("queued-note-0"));
        t.click("queued-send-0");
        t.until("it to arrive", |t| history(t).len() == 2);
        t.run(900);
        assert_eq!((waiting(t).len(), sent(t).len(), cards(t).len()), (0, 3, 2));
        assert_eq!(said(t), ["Own."]);
    });
}

#[test]
fn a_phone_sends_and_removes_reviews_that_wait() {
    e2e(a_change_by_omp, |t| {
        queue_reviews(t, &["Unwanted.", "Goes."], "Own.");
        let outbox = t.app(|app, _| app.outbox.clone());
        let ids: Vec<_> = outbox.view("t1").waiting.into_iter().map(|q| q.id).collect();
        let title = outbox.view("t1").waiting[0].extra.clone().expect("what it is made from").title;
        assert_eq!(title, "Review · Commented · 1 comment · 1 file\nUnwanted.");
        assert!(outbox.edit("t1", &ids[0], Editor::Phone).is_err(), "it would change the tag");
        // Nor does it take one that is being changed here.
        t.click("queued-edit-0");
        t.run(900);
        assert!(outbox.remove("t1", &ids[0], Editor::Phone).is_err());
        assert!(outbox.send_now("t1", &ids[0], Editor::Phone).is_err());
        t.click("queued-cancel-0");
        t.run(900);

        outbox.remove("t1", &ids[0], Editor::Phone).unwrap();
        t.until("its row to go", |t| !t.sees("queued-review-1"));
        t.run(900);
        assert_eq!((said(t), history(t).len()), (vec!["Own.".to_string()], 0));
        assert!(!kept(t, "review-drafts.json").contains("Unwanted."));

        outbox.send_now("t1", &ids[1], Editor::Phone).unwrap();
        t.until("the review", |t| cards(t).len() == 1);
        t.until("it in the history", |t| history(t).len() == 1);
        t.run(900);
        assert_eq!((history(t), said(t)), (cards(t), vec!["Own.".to_string()]));
        assert_eq!((waiting(t).len(), sent(t).len()), (0, 1));
    });
}

#[test]
fn reviews_that_wait_go_with_a_session_that_is_closed() {
    let after = |home: &std::path::Path| {
        for file in ["queue.json", "review-drafts.json", "drafts.json", "review-history.json"] {
            let kept = std::fs::read_to_string(home.join("config").join(file)).unwrap_or_default();
            assert!(!kept.contains("Secret"), "{file}: {kept}");
        }
        let drafts = std::fs::read_to_string(home.join("config/review-drafts.json")).unwrap();
        assert!(drafts.contains("Own."), "{drafts}");
    };
    e2e_and_after(a_change_by_omp, |t| {
        t.core.add_session("omp", "other");
        queue_reviews(t, &["Secret one.", "Secret two."], "Own.");
        t.click("queued-edit-0");
        t.run(900);
        let close = |t: &mut E2e| {
            let row = t.row("t1").unwrap();
            t.hover(&row);
            t.click("sb-pane-x-hc:t1");
            t.click("close-session-confirm");
        };
        // It couldn't be ended, so everything is as it was.
        t.core.fail_next("terminal.kill", "no");
        close(t);
        t.until("the reason", |t| t.app(|app, _| app.status_banner.is_some()));
        assert_eq!((waiting(t).len(), said(t)), (2, vec!["Secret one.".to_string()]));

        close(t);
        t.until("it to go", |t| t.row("t1").is_none() && t.is_open("t2"));
        t.until("the queue to go", |t| t.app(|app, _| app.outbox.waiting().is_empty()));
        t.run(1200);
        assert_eq!(said(t), ["Own."]);
        assert!(sent(t).is_empty() && history(t).is_empty());
    }, after);
}

#[test]
fn comments_and_what_was_sent_are_there_after_a_restart_until_deleted() {
    let first = |t: &mut E2e| {
        start(t);
        comment(t, "trip.ts", "分钟", "分钟", "Sent.");
        submit(t);
        t.until("the review", |t| history(t).len() == 1);
        t.run(900);
        // This one waits.
        comment(t, "trip.ts", "start: number", "start: number", "Waits.");
        submit(t);
        t.bounds("queued-review-0");
        t.run(900);
        comment(t, "README.md", "按天排好", "按天排好", "Added.");
        finish(t);
        t.type_text("On the whole.");
        t.keys("escape");
        t.until("the form to go", |t| !t.sees("review-form"));
        let line = number(t, "trip.ts", "found.sort").center();
        t.click_at(line);
        t.bounds("review-comment-input");
        t.type_text("Unfinished");
        // Never idle in between, or the one that waits would go.
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
    };
    e2e_and_again(a_change_by_omp, first, |t| {
        t.until("the draft", |t| said(t) == ["Added."]);
        assert_eq!(waiting(t), [["Waits."]]);
        is(t, "idle");
        t.run(1500);
        assert_eq!(sent(t).len(), 1, "nothing goes unasked");
        start(t);
        t.bounds("review-comment-input");
        let (written, opinion) = t.app(|app, cx| {
            let text = |input: &gpui::Entity<crate::components::KarasTextInput>| input.read(cx).text().to_string();
            (text(&app.reviews.comment_input), text(&app.reviews.opinion_input))
        });
        assert_eq!((written.as_str(), opinion.as_str()), ("Unfinished", "On the whole."));
        t.shot("again");

        let kept = history(t);
        assert_eq!((kept.len(), cards(t)), (1, kept.clone()));
        t.click("review-history");
        t.click(&format!("review-entry-{}", kept[0].id));
        t.click("review-delete-sent");
        t.run(300);
        assert_eq!(history(t).len(), 1, "it is asked for twice");
        t.click("review-delete-sent");
        t.until("the changes", |t| !t.sees("review-back") && !t.sees("review-history"));
        let file = std::fs::read_to_string(t.home.join("config/review-history.json")).unwrap();
        assert_eq!((history(t).len(), file.as_str()), (0, "[]"));
        // The conversation still has it.
        assert_eq!(cards(t), kept);
    });
}

#[test]
fn heads_and_numbers_are_clear_in_a_panel_as_wide_as_it_opens() {
    const LONG: &str = "src/pages/itinerary/timetable.ts";
    let before = |core: &FakeCore| {
        a_change(core, "omp");
        let cwd = PathBuf::from(core.terminal("t1")["cwd"].as_str().unwrap());
        let home = cwd.parent().unwrap();
        let lines = |change: &dyn Fn(usize) -> String| (1..=1200).map(change).collect::<String>();
        let line = |i: usize| format!("export const stop{i} = {i};\n");
        write(home, LONG, &lines(&line));
        write(home, "src/budget.ts", "export const budget = 3000;\nexport const spent = 0;\n");
        git(&cwd, &["add", LONG, "src/budget.ts"]);
        git(&cwd, &["commit", "-q", "-m", "second", "--", LONG, "src/budget.ts"]);
        let moved = |i: usize| if i == 1050 { "export const stop1050 = 9;\n// 新的一站\n".into() } else { line(i) };
        write(home, LONG, &lines(&moved));
        std::fs::remove_file(home.join("work/src/budget.ts")).unwrap();
        write(home, "src/weather.ts", "export const rain = \"周三\";\n");
    };
    e2e(before, |t| {
        t.until_text("排好了");
        open_panel(t);
        assert_eq!(t.app(|app, _| app.inspector_width), 400.0);
        let of = |t: &E2e, what: &str, file: &str| {
            let ids = t.all(&format!("chg-{what}/")).into_iter();
            ids.filter(|id| id.ends_with(file)).next().unwrap_or_else(|| panic!("no {what} of {file}"))
        };
        // How many pixels of it are green, red and yellow.
        let hues = |t: &mut E2e, at: Bounds<Pixels>| {
            let picture = t.picture_of(at);
            let count = |is: fn(i32, i32, i32) -> bool| {
                picture.pixels().filter(|p| is(p[0].into(), p[1].into(), p[2].into())).count()
            };
            let green = count(|r, g, b| g > 90 && g > r + 40 && g > b + 20);
            let red = count(|r, g, b| r > 110 && r > g + 50 && r > b + 50);
            let yellow = count(|r, g, b| r > 110 && g > 90 && r > b + 50 && g > b + 40 && r - g < 50);
            (green, red, yellow)
        };
        for (file, status) in [("weather.ts", 'A'), ("budget.ts", 'D'), ("trip.ts", 'M')] {
            let id = of(t, "status-", file);
            let at = t.bounds(&id);
            let (green, red, yellow) = hues(t, at);
            let (own, others) = match status {
                'A' => (green, red + yellow),
                'D' => (red, green + yellow),
                _ => (yellow, green + red),
            };
            assert!(own > 5 && others == 0, "{status} of {file}: {green}, {red}, {yellow}");
        }

        turn(t, "timetable.ts");
        t.until("its code", |t| t.app(|app, _| app.inspector_snap.diffs.keys().any(|path| path.ends_with(LONG))));
        // Numbers of up to three digits have room for both sides, longer ones share a column.
        let removed = number(t, "timetable.ts", "stop1050 = 1050");
        let added = number(t, "timetable.ts", "stop1050 = 9");
        assert!(removed.size.width < px(60.0), "{removed:?} has two columns");
        let digits = |mut at: Bounds<Pixels>| {
            at.size.width -= px(16.0);
            at
        };
        let (green, red, _) = hues(t, digits(removed));
        assert!(red > 20 && green == 0, "removed: {green}, {red}");
        let (green, red, _) = hues(t, digits(added));
        assert!(green > 20 && red == 0, "added: {green}, {red}");
        comment(t, "timetable.ts", "stop1050 = 9", "stop1050 = 9", "Nine?");
        turn(t, "timetable.ts");

        // With all a head can have, none of it is pushed out or over the rest.
        for width in [400.0, 300.0] {
            t.app(|app, cx| {
                app.inspector_width = width;
                cx.notify();
            });
            t.run(300);
            let head = of(t, "", "timetable.ts");
            let head = t.bounds(&head);
            let parts = ["copy-", "status-", "open-", "view-"];
            let parts = parts.into_iter().filter(|part| width >= 380.0 || *part != "open-");
            let mut left = head.left() + px(80.0);
            for part in parts {
                let id = of(t, part, "timetable.ts");
                let at = t.bounds(&id);
                assert!(at.left() >= left && at.right() <= head.right(), "{part} at {width}: {at:?} in {head:?}");
                assert!(at.top() >= head.top() && at.bottom() <= head.bottom(), "{part} at {width}: {at:?}");
                left = at.right();
            }
        }
        t.app(|app, cx| {
            app.inspector_width = 400.0;
            cx.notify();
        });
        turn(t, "timetable.ts");
        turn(t, "budget.ts");
        turn(t, "weather.ts");
        let away = t.bounds("chat-feed-scroll").center();
        t.move_to(away, None);
        t.run(500);
        t.shot("400");
    });
}

#[test]
fn a_comment_comes_into_view_even_if_the_window_was_stuck_as_it_opened() {
    e2e(a_change_by_omp, |t| {
        start(t);
        // The last line, so there is no room for the box below it.
        let at = number(t, "trip.ts", "分钟").center();
        t.drag(at, at);
        std::thread::sleep(Duration::from_millis(900));
        t.run(1200);
        let view = t.app(|app, _| app.reviews.scroll.bounds());
        let add = t.bounds("review-add");
        assert!(add.bottom() <= view.bottom() && add.size.height > px(20.0), "{add:?} isn't all in {view:?}");
    });
}

/// A review with one comment on this code.
fn about(id: &str, code: &str) -> Review {
    let line = Line { kind: LineKind::Added, number: Some(7), text: code.into() };
    let comment = Comment {
        file: "src/trip.ts".into(),
        lines: vec![line],
        is_outdated: false,
        text: "Why?".into(),
    };
    Review { id: id.into(), comments: vec![comment], ..Review::default() }
}

#[test]
fn a_review_never_shows_the_code_of_another() {
    e2e(sessions::two_sessions, |t| {
        // Neither line has an id, and they are at the same place of their transcripts.
        for (address, code) in [("t1", "const alpha = 1;"), ("t2", "const beta = 2;")] {
            let content = json!([{ "type": "text", "text": about(address, code).message() }]);
            let line = json!({ "type": "message", "message": { "role": "user", "content": content } });
            let file = t.core.transcript(address);
            let was = std::fs::read_to_string(&file).unwrap();
            std::fs::write(&file, format!("{was}{line}\n")).unwrap();
        }
        // What the only review that is open shows, once it is.
        let opened = |t: &mut E2e, code: &str| {
            t.until("one that is folded", |t| t.all("review-card-").len() == 1 && t.all("review-details-").is_empty());
            let card = t.all("review-card-").remove(0);
            t.click(&card);
            t.run(700);
            let shown = t.text();
            assert!(shown.contains(code), "{code} isn't in {shown}");
        };
        t.open_session("t1");
        opened(t, "const alpha = 1;");
        t.open_session("t2");
        opened(t, "const beta = 2;");
    });
}

#[test]
fn a_review_being_sent_is_not_shown_as_the_one_before() {
    e2e(sessions::two_sessions, |t| {
        t.open_session("t1");
        t.until_text("First answer.");
        for (id, code) in [("a", "const alpha = 1;"), ("b", "const beta = 2;")] {
            let message = about(id, code).message();
            t.app(|app, cx| {
                app.note_sent("t1", &message);
                cx.notify();
            });
            t.run(700);
            assert_eq!(t.all("review-details-").len(), 0, "{id} is open");
            let card = t.all("review-card-").remove(0);
            t.click(&card);
            t.run(700);
            let shown = t.text();
            assert!(shown.contains(code), "{code} isn't in {shown}");
        }
        // It stays open once the session has it.
        let message = about("b", "const beta = 2;").message();
        t.core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": message }] }));
        t.until("the review", |t| cards(t).len() == 1);
        t.run(700);
        assert_eq!((t.all("review-card-").len(), t.all("review-details-").len()), (1, 1));
    });
}

#[test]
fn comments_follow_their_code_and_say_so_when_it_is_gone() {
    e2e(a_change_by_omp, |t| {
        start(t);
        comment(t, "trip.ts", "found.sort", "found.sort", "Stays.");
        comment(t, "trip.ts", "分钟", "分钟", "Goes.");
        let from = code(t, "trip.ts", "const found", 2.0);
        t.drag(from, from + point(px(60.0), px(0.0)));
        assert!(t.sees("diff-sel-comment"));

        // The agent goes on with the file.
        let home = t.home.clone();
        let more = format!("// one\n// two\n{}", changed().replace(" 分钟", " min"));
        write(&home, "src/trip.ts", &more);
        t.app(|app, cx| app.refresh_inspector(cx));
        let gone = |t: &E2e| t.all("review-outdated-");
        t.until("the change", |t| gone(t).len() == 1);
        assert!(selected_text().is_none());
        t.until("the bar to go", |t| !t.sees("diff-sel-comment"));
        said_at(t, "Stays.");
        let row = number(t, "trip.ts", "found.sort");
        let (_, stays) = said_at(t, "Stays.");
        assert!((stays.top() - row.bottom()).abs() < px(12.0), "{stays:?} isn't below {row:?}");
        let (lost, _) = said_at(t, "Goes.");
        assert_eq!(gone(t), [format!("review-outdated-{lost}")]);
        // The head of the file stays in view above it, and still folds it.
        let head = t.all("chg-/").into_iter().find(|id| id.ends_with("trip.ts")).unwrap();
        let top = t.app(|app, _| app.reviews.scroll.bounds().top());
        t.wheel(-4000.0);
        assert!((t.bounds(&head).top() - top).abs() < px(2.0), "{:?} isn't at {top:?}", t.find(&head));
        t.shot("gone");
        let rows = |t: &E2e| t.all("chg-line-").iter().filter(|id| id.contains("trip.ts")).count();
        t.click(&head);
        t.until("it to fold", |t| rows(t) == 0);
        t.click(&head);
        t.until("it to unfold", |t| rows(t) > 0);
        t.run(700);

        submit(t);
        t.until("the review", |t| cards(t).len() == 1);
        let review = cards(t).remove(0);
        assert_eq!(review.comments[0].place(), "src/trip.ts:21");
        assert!(!review.comments[0].is_outdated);
        assert!(review.comments[1].is_outdated && review.comments[1].lines[0].text.contains("分钟"));

        // From the conversation to the code, or to how it was.
        t.core.reply("t1", "Good.");
        t.run(900);
        let card = t.all("review-card-").remove(0);
        t.click(&card);
        t.run(900);
        let places = t.all("review-place-");
        turn(t, "trip.ts");
        t.click(&places[0]);
        t.until("the code", |t| t.app(|app, _| app.inspector_snap.diffs.len() == 2));
        t.run(900);
        assert!(!t.sees("review-missing"));
        number(t, "trip.ts", "found.sort");
        t.click(&places[1]);
        t.bounds("review-missing");
        t.shot("snapshot");
    });
}

#[test]
fn what_only_looks_like_a_review_is_shown_as_it_is() {
    e2e(a_change_by_omp, |t| {
        t.until_text("排好了");
        let line = |text: &str| Line { kind: LineKind::Added, number: Some(3), text: text.into() };
        let comment = Comment {
            file: "README.md".into(),
            lines: vec![line("some code")],
            is_outdated: false,
            text: "Some words".into(),
        };
        let review = Review { id: "a1".into(), comments: vec![comment], ..Review::default() };
        let message = review.message();
        let told = |t: &E2e, text: &str| {
            t.core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": text }] }));
        };
        told(t, &message.replace("Some words", "Other words"));
        t.until_text("Other words");
        told(t, &format!("What does this mean?\n{message}"));
        t.until_text("What does this mean?");
        let text = t.text();
        assert_eq!(text.matches("<karas-review id=\"a1\"").count(), 2, "{text}");
        assert_eq!(text.matches("</karas-review>").count(), 2, "{text}");
        t.send("<karas-review id=\"a1\"> is a tag");
        t.until_text("<karas-review id=\"a1\"> is a tag");
        assert!(cards(t).is_empty() && t.all("review-card-").is_empty());
        t.shot("as-it-is");
        told(t, &message);
        t.until("the real one", |t| cards(t) == [review.clone()]);
    });
}

#[test]
fn without_an_agent_code_can_only_be_copied() {
    e2e(a_change_by_omp, |t| {
        start(t);
        comment(t, "trip.ts", "分钟", "分钟", "Not sent.");
        let from = code(t, "trip.ts", "const found", 2.0);
        t.core.exit("t1", 1);
        t.bounds("ended-close");
        t.run(700);
        // What was said isn't lost with the session.
        assert!(t.text().contains("Not sent."), "{}", t.text());
        t.drag(from, from + point(px(6.6 * 11.0), px(0.0)));
        t.run(300);
        assert!(!t.sees("selection-bar") && t.all("chg-line-").is_empty() && !t.sees("review-finish"));
        t.keys("cmd-c");
        assert_eq!(t.clipboard(), "const found");
    });
}
