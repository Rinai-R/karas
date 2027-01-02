//! Notes on pictures as a part of the message that is being written, and once it was sent.

use karas_core::review::Review;
use karas_core::sessions::outbox::Queued;
use karas_core::system::i18n::Lang;
use karas_core::transcript::ChatItemKind;
use serde_json::json;

use super::diff::{a_change, comment, open_panel, submit, turn};
use super::viewer::scroll;
use super::*;
use crate::chat::composer_extras::ComposerDraft;

/// Two pictures: one that has its notes beside it, and one that has them below.
pub(super) fn two_pictures(core: &FakeCore) {
    core.keep_files();
    let address = core.add_session("omp", "work");
    let cwd = core.terminal(&address)["cwd"].as_str().unwrap().to_string();
    for (name, wide, high) in [("home.png", 900, 600), ("flow.png", 1500, 500)] {
        let picture = image::RgbImage::from_fn(wide, high, |x, y| image::Rgb([(x / 6) as u8, (y / 3) as u8, 90]));
        picture.save(format!("{cwd}/{name}")).unwrap();
    }
    core.reply(&address, "![home](home.png)\n\n![flow](flow.png)");
}

pub(super) fn say(t: &mut E2e, at: (f32, f32), words: &str) {
    let place = t.bounds("viewer-picture");
    t.click_at(place.origin + point(place.size.width * at.0, place.size.height * at.1));
    t.bounds("viewer-note");
    t.type_text(words);
    t.keys("enter");
    t.until("the field to go", |t| !t.sees("viewer-note"));
}

/// Writes notes on a picture of the conversation.
pub(super) fn note(t: &mut E2e, picture: usize, notes: &[(f32, f32, &str)]) {
    let feed = t.bounds("chat-feed-scroll").center();
    t.move_to(feed, None);
    scroll(t, ScrollDelta::Pixels(point(px(0.0), px(9000.0))), Modifiers::default());
    let seen = |t: &E2e| -> Vec<_> {
        t.all("md-img-").into_iter().filter_map(|id| Some((t.find(&id)?.top(), id))).collect()
    };
    t.until("the pictures", |t| seen(t).len() >= 2);
    t.run(300);
    let mut all = seen(t);
    all.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    t.click(&all[picture].1);
    t.bounds("viewer-picture");
    t.run(500);
    t.click("viewer-notes");
    notes.iter().for_each(|(x, y, words)| say(t, (*x, *y), words));
    done(t);
}

pub(super) fn done(t: &mut E2e) {
    t.click("viewer-put-notes");
    t.until("the viewer to go", |t| !t.sees("viewer"));
}

/// Three notes on two pictures.
fn three(t: &mut E2e) {
    note(t, 0, &[(0.3, 0.4, "Too pale"), (0.7, 0.6, "Why here?")]);
    note(t, 1, &[(0.5, 0.5, "Another arrow")]);
}

/// The words of the notes in the composer, by picture.
fn noted(t: &mut E2e) -> Vec<Vec<String>> {
    let words = |p: &karas_core::review::review_drafts::NotedPicture| p.marks.iter().map(|m| m.text.clone()).collect();
    t.app(|app, _| app.notes.here.iter().map(words).collect())
}

fn text(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn sent(t: &E2e) -> Vec<String> {
    let calls = t.core.calls("terminal.send");
    calls.iter().map(|c| c["text"].as_str().unwrap().to_string()).collect()
}

/// The reviews of the conversation, with how many images came with each.
pub(super) fn cards(t: &mut E2e) -> Vec<(Review, usize)> {
    t.app(|app, _| {
        let items = app.feed.snapshot.items.iter();
        let review = |kind: &ChatItemKind| match kind {
            ChatItemKind::User { review: Some(review), images, .. } => Some(((**review).clone(), images.len())),
            _ => None,
        };
        items.filter_map(|item| review(&item.kind)).collect()
    })
}

fn is(t: &E2e, state: &str) {
    t.core.set("t1", "status", json!({ "state": state }));
}

#[test]
fn notes_on_several_pictures_go_as_one_message_and_show_as_a_card() {
    e2e(two_pictures, |t| {
        three(t);
        t.shot("composer");
        assert!(t.sees("composer-notes-0") && t.sees("composer-notes-1") && text(t).is_empty());
        t.click("composer-input");
        t.type_text("Before Friday.");
        t.keys("enter");
        t.until("the message", |t| cards(t).len() == 1);
        let (review, images) = cards(t).remove(0);
        assert_eq!((review.opinion.as_str(), images), ("Before Friday.", 2));
        let notes: Vec<_> = review.pictures.iter().map(|p| p.notes.clone()).collect();
        assert_eq!(notes, [vec!["Too pale", "Why here?"], vec!["Another arrow"]]);
        assert!(review.pictures[0].name.ends_with("/work/home.png"), "{}", review.pictures[0].name);
        // The numbers go on from one picture to the next, and are drawn on what was sent.
        assert!(sent(t)[0].contains("\n3. Another arrow"), "{}", sent(t)[0]);
        let drawn = image::open(&review.pictures[1].sent).unwrap().to_rgb8();
        assert_eq!(drawn.dimensions(), (1500, 500));
        assert!(drawn.pixels().filter(|p| p.0 == [0x3e, 0x7b, 0xfa]).count() > 200);

        assert!(noted(t).is_empty() && text(t).is_empty() && !t.sees("composer-notes"));
        t.until("one card", |t| t.all("notes-card-").len() == 1);
        t.until("its history", |t| t.app(|app, _| app.reviews.history.len()) == 1);
        t.run(600);
        t.shot("card");
        assert!(!t.text().contains("<karas-review"));
        t.click(&format!("notes-picture-{}-0", review.id));
        t.bounds("viewer-picture");
        t.keys("escape");
        t.until("the viewer to go", |t| !t.sees("viewer"));

        // Neither in the panel nor a second time.
        is(t, "idle");
        t.run(900);
        assert_eq!((sent(t).len(), t.all("notes-card-").len()), (1, 1));
        // A picture that was in the message before is free for new notes.
        note(t, 0, &[(0.5, 0.2, "And this")]);
        assert_eq!(noted(t), [["And this"]]);
    });
}

#[test]
fn an_agent_that_takes_files_gets_the_notes_with_their_paths() {
    e2e(two_pictures, |t| {
        note(t, 1, &[(0.5, 0.5, "")]);
        let file = t.home.join("plan.txt");
        std::fs::write(&file, "text").unwrap();
        t.app(|app, cx| app.attach_files(vec![file], cx));
        t.until("the file", |t| t.all("att-chip-").len() == 1);
        // Only the transcripts of omp are known here, so it is another agent just for the message.
        let becomes = |t: &mut E2e, agent: &'static str| {
            t.core.set("t1", "agent", json!(agent));
            t.until("the agent", |t| t.app(|app, _| app.active_pane().is_some_and(|p| p.display_agent() == agent)));
        };
        becomes(t, "claude");
        t.click("composer-input");
        t.keys("enter");
        t.until("the message", |t| sent(t).len() == 1);
        becomes(t, "omp");
        let text = sent(t).remove(0);
        let (files, review) = text.split_once("\n<karas-review ").unwrap();
        let review = Review::read(&format!("<karas-review {review}")).unwrap();
        assert_eq!(review.pictures[0].notes, [""]);
        let files: Vec<_> = files.lines().collect();
        assert!(files.len() == 2 && files[0].ends_with("plan.txt"), "{files:?}");
        assert_eq!(files[1], format!("@{}", review.pictures[0].sent));
        t.until("a card", |t| cards(t).len() == 1 && t.all("notes-card-").len() == 1);
        t.run(300);
        assert!(t.sees("msg-file-plan.txt") && !t.text().contains("<karas-review"));
    });
}

#[test]
fn notes_are_kept_with_the_draft_and_can_be_removed_and_had_back() {
    let write = |t: &mut E2e| {
        three(t);
        t.click("composer-input");
        t.type_text("Half a thought");
        // The agent changes the file, and the notes are on what it was.
        std::fs::remove_file(t.home.join("work/home.png")).unwrap();
        t.run(1500);
    };
    e2e_and_again(two_pictures, write, |t| {
        t.until("the notes", |t| t.sees("composer-notes-1"));
        assert_eq!(noted(t), [vec!["Too pale", "Why here?"], vec!["Another arrow"]]);
        assert_eq!(text(t), "Half a thought");
        t.click("composer-notes-0");
        t.bounds("viewer-picture");
        t.run(500);
        t.shot("again");
        say(t, (0.5, 0.8), "One more");
        done(t);
        assert_eq!(noted(t)[0], ["Too pale", "Why here?", "One more"]);

        t.click("composer-notes-remove");
        assert!(noted(t).is_empty() && !t.sees("composer-notes"));
        t.shot("removed");
        t.click("composer-notes-undo");
        assert_eq!(noted(t).iter().map(Vec::len).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(text(t), "Half a thought");
    });
}

#[test]
fn what_was_removed_can_be_had_back_for_a_moment_or_be_done_with() {
    e2e(two_pictures, |t| {
        three(t);
        t.run(600);
        let elsewhere = point(px(900.0), px(300.0));
        let line = "composer-notes-removed";
        let wait = |t: &mut E2e, seconds: u64| (0..seconds * 10).for_each(|_| super::exits::step(t, 100));
        let all = [vec!["Too pale", "Why here?"], vec!["Another arrow"]];

        // While the mouse is on the button it stays, and for five seconds after.
        t.click("composer-notes-remove");
        wait(t, 3);
        t.hover("composer-notes-undo");
        wait(t, 12);
        assert!(t.sees(line), "it went while the mouse was on the button");
        t.move_to(elsewhere, None);
        wait(t, 3);
        t.hover("composer-notes-undo");
        wait(t, 4);
        t.move_to(elsewhere, None);
        wait(t, 4);
        assert!(t.sees(line), "the time didn't begin anew");
        t.shot("removed");
        // Or anywhere on the line, once the mouse was away from it.
        let on_line = t.bounds(line).origin + point(px(60.0), px(12.0));
        t.move_to(on_line, None);
        wait(t, 12);
        assert!(t.sees(line), "it went while the mouse was back on it");
        t.click("composer-notes-undo");
        assert_eq!(noted(t), all);
        assert!(!t.sees(line));

        // Where it was clicked the mouse only happens to be, also if it isn't quite still.
        for nudge in [false, true] {
            t.click("composer-notes-remove");
            wait(t, 2);
            if nudge {
                let at = t.mouse;
                t.move_to(at + point(px(2.0), px(1.0)), None);
                t.move_to(at - point(px(1.0), px(0.0)), None);
            }
            wait(t, 2);
            assert!(t.sees(line) && t.bounds(line).contains(&t.mouse), "{:?}", t.mouse);
            let with_line = t.bounds("composer-card").size.height;
            wait(t, 2);
            assert!(!t.sees(line) && noted(t).is_empty(), "it stayed, nudged: {nudge}");
            let without = t.bounds("composer-card").size.height;
            assert!(with_line - without > px(30.0), "it left a gap: {with_line:?} {without:?}");
            note(t, 0, &[(0.3, 0.4, "Another")]);
        }

        t.click("composer-notes-remove");
        t.move_to(elsewhere, None);
        // It folds, and what is below it doesn't jump.
        let top = |t: &mut E2e| f64::from(f32::from(t.bounds("composer-card").top()));
        wait(t, 4);
        let mut tops = vec![top(t)];
        for _ in 0..180 {
            super::exits::step(t, 10);
            tops.push(top(t));
        }
        assert!(!t.sees(line) && noted(t).is_empty());
        super::exits::assert_glides(&tops, "the composer");
        t.app(|app, _| assert!(app.notes.removed_here().is_none()));

        // Twice in a row, each has its own time.
        note(t, 0, &[(0.3, 0.4, "First")]);
        t.click("composer-notes-remove");
        t.move_to(elsewhere, None);
        wait(t, 3);
        note(t, 0, &[(0.3, 0.4, "Second")]);
        t.click("composer-notes-remove");
        t.move_to(elsewhere, None);
        wait(t, 4);
        assert!(t.sees(line), "the time of the first took the second away");
        t.click("composer-notes-undo");
        assert_eq!(noted(t), [["Second"]]);

        // Closed at once, and they stay removed.
        t.click("composer-notes-remove");
        t.click("composer-notes-forget");
        t.run(500);
        assert!(!t.sees(line) && noted(t).is_empty());
        // A double click where they are removed isn't one on that.
        note(t, 0, &[(0.3, 0.4, "Third")]);
        t.hover("composer-notes-remove");
        for clicks in [1, 2] {
            t.press(MouseButton::Left, clicks);
            t.release(MouseButton::Left, clicks);
        }
        t.click("composer-notes-undo");
        assert_eq!(noted(t), [["Third"]]);
    });
}

#[test]
fn what_was_removed_elsewhere_has_its_own_time() {
    let sessions = |core: &FakeCore| {
        two_pictures(core);
        let other = core.add_session("omp", "other");
        core.reply(&other, "Nothing to see.");
    };
    e2e(sessions, |t| {
        t.open_session("t1");
        note(t, 0, &[(0.3, 0.4, "Here")]);
        t.click("composer-notes-remove");
        t.open_session("t2");
        assert!(!t.sees("composer-notes-removed"));
        (0..30).for_each(|_| super::exits::step(t, 100));
        t.open_session("t1");
        note(t, 0, &[(0.3, 0.4, "Again")]);
        t.click("composer-notes-remove");
        t.move_to(point(px(900.0), px(300.0)), None);
        (0..40).for_each(|_| super::exits::step(t, 100));
        t.click("composer-notes-undo");
        assert_eq!(noted(t), [["Again"]]);
    });
}

#[test]
fn a_change_that_is_given_up_can_be_closed_too() {
    e2e(two_pictures, |t| {
        note(t, 0, &[(0.3, 0.4, "Too pale")]);
        t.click("composer-input");
        t.keys("enter");
        t.until("the message", |t| cards(t).len() == 1 && t.app(|app, _| app.reviews.history.len()) == 1);
        t.core.reply("t1", "On it.");
        t.until_text("On it.");
        t.run(600);
        let give_up = |t: &mut E2e| {
            change(t, 0);
            t.bounds("viewer-picture");
            t.run(500);
            done(t);
            t.click("composer-notes-remove");
            assert!(t.sees("composer-notes-removed") && noted(t).is_empty());
        };
        give_up(t);
        // It goes on with the change, as before.
        t.click("composer-notes-undo");
        assert!(noted(t) == [["Too pale"]] && t.app(|app, _| app.notes.follows.is_some()));
        t.click("composer-notes-remove");
        t.click("composer-notes-forget");
        t.run(500);
        assert!(!t.sees("composer-notes-removed") && t.app(|app, _| app.notes.follows.is_none()));
        // The button to undo it comes up where this was clicked, and that isn't moving there either.
        change(t, 0);
        t.bounds("viewer-picture");
        t.run(500);
        done(t);
        let cancel = t.bounds("composer-notes-remove");
        t.click_at(point(cancel.left() + px(5.0), cancel.center().y));
        assert!(t.bounds("composer-notes-undo").contains(&t.mouse));
        (0..60).for_each(|_| super::exits::step(t, 100));
        assert!(!t.sees("composer-notes-removed"));
    });
}

#[test]
fn notes_that_wait_are_changed_in_the_composer() {
    e2e(two_pictures, |t| {
        t.open_session("t1");
        is(t, "working");
        t.bounds("cmp-stop-btn");
        three(t);
        t.click("composer-input");
        t.type_text("Both, please.");
        t.keys("enter");
        let waiting = |t: &mut E2e| t.app(|app, _| app.queue_view().waiting);
        t.until("it to wait", |t| waiting(t).len() == 1);
        t.shot("queued");
        assert!(sent(t).is_empty() && noted(t).is_empty());

        // With all that goes with it, and before what is written.
        t.type_text("Other");
        t.click("queued-edit-0");
        assert!(waiting(t).is_empty() && !t.sees("composer-prompt-queue-strip"));
        assert_eq!(text(t), "Both, please.\n\nOther");
        assert_eq!(noted(t), [vec!["Too pale", "Why here?"], vec!["Another arrow"]]);
        assert!(t.all("att-chip-").is_empty(), "its drawn pictures are no files of the user");
        t.until("its pictures", |t| t.sees("composer-notes-1"));
        t.run(300);
        t.shot("taken");
        t.click("composer-notes-1");
        t.bounds("viewer-picture");
        t.run(500);
        say(t, (0.2, 0.3), "Fourth");
        done(t);
        t.click("composer-input");
        t.keys("enter");
        t.until("it to wait again", |t| waiting(t).len() == 1);
        assert!(text(t).is_empty() && noted(t).is_empty());
        let review = Review::read(&waiting(t)[0].text).unwrap();
        assert_eq!(review.pictures[1].notes, ["Another arrow", "Fourth"]);
        assert_eq!(waiting(t)[0].attachments.len(), 2);

        // Without its notes it is a message like others.
        t.click("queued-edit-0");
        t.click("composer-notes-remove");
        t.click("composer-input");
        t.keys("enter");
        t.until("it to be plain", |t| waiting(t).first().is_some_and(|q| q.extra.is_none()));
        assert_eq!((waiting(t)[0].text.as_str(), waiting(t)[0].attachments.len()), ("Both, please.\n\nOther", 0));
        is(t, "idle");
        t.until("it to go", |t| sent(t) == ["Both, please.\n\nOther"]);
    });
}

#[test]
fn notes_that_could_not_be_sent_are_all_still_there() {
    e2e(two_pictures, |t| {
        three(t);
        t.click("composer-input");
        t.type_text("Before Friday.");
        t.core.fail_next("terminal.send", "timed out");
        t.keys("enter");
        // It waits in the queue then, and says why.
        t.until("it to be held", |t| t.app(|app, _| app.queue_view().waiting.first().is_some_and(|q| q.why.is_some())));
        let held = t.app(|app, _| app.queue_view().waiting.remove(0));
        assert_eq!(Review::read(&held.text).unwrap().pictures.len(), 2);
        t.click("queued-edit-0");
        assert_eq!(noted(t), [vec!["Too pale", "Why here?"], vec!["Another arrow"]]);
        assert_eq!(text(t), "Before Friday.");

        // The picture can't be put beside a session on another computer.
        t.app(|app, cx| app.fill_composer(Default::default(), cx));
        t.app(|app, _| app.herdr = None);
        note(t, 0, &[(0.5, 0.2, "Offline")]);
        t.click("composer-input");
        t.type_text("Lost?");
        t.keys("enter");
        t.run(500);
        assert_eq!((noted(t), text(t).as_str()), (vec![vec!["Offline".to_string()]], "Lost?"));
    });
}

#[test]
fn a_command_goes_without_the_notes() {
    e2e(two_pictures, |t| {
        note(t, 0, &[(0.3, 0.4, "Too pale")]);
        t.click("composer-input");
        t.type_text("/compact ");
        t.keys("enter");
        t.until("the command", |t| sent(t) == ["/compact"]);
        assert_eq!((noted(t), text(t).as_str()), (vec![vec!["Too pale".to_string()]], ""));
    });
}

#[test]
fn a_bot_is_started_with_notes() {
    e2e(two_pictures, |t| {
        t.core.keep_files();
        let bot = sessions::add_bot(t);
        t.open_session("t1");
        note(t, 0, &[(0.3, 0.4, "Too pale")]);
        // There is no picture in a conversation that hasn't begun, so they are brought along.
        let picture = t.app(|app, _| app.notes.here.clone());
        t.click(&format!("sb-bot-{bot}"));
        t.app(|app, _| app.notes.here = picture);
        t.run(300);
        t.core.fail_next("terminal.run", "no such program");
        t.click("composer-input");
        t.type_text("Look.");
        t.keys("enter");
        t.until("the try", |t| t.core.calls("terminal.run").len() == 1);
        t.until("it to come back", |t| text(t) == "Look." && noted(t).len() == 1);
        t.keys("enter");
        t.until("its session", |t| t.is_open("t2"));
        t.until("the card", |t| cards(t).len() == 1 && t.all("notes-card-").len() == 1);
        let review = cards(t).remove(0).0;
        assert_eq!((review.opinion.as_str(), review.pictures[0].notes.len()), ("Look.", 1));
        assert!(std::path::Path::new(&review.pictures[0].sent).is_file());
        assert!(noted(t).is_empty() && text(t).is_empty());
    });
}

/// A bot with a worker that showed a picture and was quiet since.
fn quiet_worker(t: &mut E2e) -> (String, String) {
    t.core.keep_files();
    let bot = sessions::working_bot(t);
    let old = archive::worker(t, "Fix the roof", 30);
    let picture = t.home.join("roof.png");
    image::RgbImage::from_pixel(600, 400, image::Rgb([40, 90, 60])).save(&picture).unwrap();
    t.core.say(&old, &format!("![roof]({})", picture.display()));
    t.core.say(&old, &format!("![again]({})", picture.display()));
    archive::was_quiet(t, &old, 30);
    (bot, old)
}

#[test]
fn an_archived_session_gets_the_notes_once_it_is_awake() {
    e2e(sessions::two_sessions, |t| {
        let (bot, old) = quiet_worker(t);
        archive::archived_and_open(t, &bot, &old);
        note(t, 0, &[(0.3, 0.4, "Too pale")]);
        t.core.fail_next("terminal.run", "no room");
        t.click("composer-input");
        t.keys("enter");
        t.until("why not", |t| t.app(|app, _| app.said().is_some_and(|b| b.contains("no room"))));
        assert_eq!(noted(t), [["Too pale"]]);
        t.click("composer-input");
        t.keys("enter");
        t.until("the message", |t| sent(t).iter().any(|text| Review::read(text).is_some()));
        t.until("one card", |t| cards(t).len() == 1 && t.all("notes-card-").len() == 1);
        assert_eq!(cards(t)[0].0.pictures[0].notes, ["Too pale"]);
        assert!(noted(t).is_empty() && text(t).is_empty());
    });
}

/// Takes the notes of a card back into the composer.
pub(super) fn change(t: &mut E2e, card: usize) {
    let id = cards(t)[card].0.id.clone();
    let there = t.bounds(&format!("notes-card-{id}")).bottom_right();
    t.move_to(there - point(px(30.0), px(8.0)), None);
    t.run(200);
    let mut pencils: Vec<_> = t.all("msg-change-").into_iter().filter_map(|id| Some((t.find(&id)?.top(), id))).collect();
    pencils.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let nearest = pencils.into_iter().min_by_key(|(top, _)| (f32::from(*top - there.y).abs() * 10.0) as i32);
    t.click(&nearest.unwrap().1);
}

#[test]
fn notes_that_were_sent_are_changed_with_another_message() {
    let first = |t: &mut E2e| {
        three(t);
        t.click("composer-input");
        t.type_text("Before Friday.");
        t.keys("enter");
        t.until("the message", |t| cards(t).len() == 1 && t.app(|app, _| app.reviews.history.len()) == 1);
        t.core.reply("t1", "On it.");
        t.until_text("On it.");
        t.run(600);
        change(t, 0);
        t.until("its notes", |t| t.sees("composer-notes-1"));
        // Without any change nothing goes.
        t.click("composer-input");
        t.keys("enter");
        assert!(!t.sees("composer-notes") && sent(t).len() == 1);

        change(t, 0);
        t.click("composer-notes-0");
        t.bounds("viewer-picture");
        t.run(500);
        t.click("viewer-number-0");
        t.keys("cmd-a backspace");
        t.type_text("Much darker");
        t.keys("enter");
        say(t, (0.5, 0.15), "New one");
        done(t);
        t.click("composer-notes-1");
        t.bounds("viewer-picture");
        t.run(500);
        t.click("viewer-number-0");
        t.click("viewer-remove-note");
        done(t);
        t.run(1200);
        t.shot("changing");
    };
    e2e_and_again(two_pictures, first, |t| {
        t.until("the changes", |t| t.sees("composer-notes-1"));
        // What waits is changed where it waits, and is still a change.
        is(t, "working");
        t.bounds("cmp-stop-btn");
        t.click("composer-input");
        t.keys("enter");
        let waiting = |t: &mut E2e| t.app(|app, _| app.queue_view().waiting);
        t.until("it to wait", |t| waiting(t).len() == 1);
        change(t, 0);
        assert!(noted(t).is_empty(), "the same notes would be changed twice");
        t.click("queued-edit-0");
        t.click("composer-input");
        t.type_text("Sorry.");
        t.keys("enter");
        // It is a change of the same notes still.
        let says_sorry = |q: &Queued| Review::read(&q.text).unwrap().opinion == "Sorry.";
        t.until("it to wait again", |t| waiting(t).first().is_some_and(says_sorry));
        is(t, "idle");
        t.until("the change", |t| cards(t).len() == 2 && t.all("notes-card-").len() == 2);
        let (review, images) = cards(t).remove(1);
        assert_eq!(review.follows, Some(cards(t)[0].0.id.clone()));
        let changes: Vec<_> = review.changes().map(|c| (c.number, c.was.as_deref(), c.now.as_deref())).collect();
        let new = (4, None, Some("New one"));
        assert_eq!(changes, [(1, Some("Too pale"), Some("Much darker")), new, (3, Some("Another arrow"), None)]);
        // The second picture has no notes left.
        assert_eq!((images, review.pictures[1].sent.as_str()), (1, ""));
        t.run(900);
        t.shot("changed");

        // From there it goes on, and no number is used again.
        t.core.reply("t1", "Done.");
        t.until_text("Done.");
        t.until("its history", |t| t.app(|app, _| app.reviews.history.len()) == 2);
        t.run(600);
        change(t, 1);
        // The only picture that is left is open at once.
        t.bounds("viewer-picture");
        t.run(500);
        t.click("viewer-number-2");
        t.click("viewer-remove-note");
        say(t, (0.2, 0.2), "Fifth");
        done(t);
        t.click("composer-input");
        t.keys("enter");
        t.until("the last change", |t| cards(t).len() == 3);
        let review = cards(t).remove(2).0;
        let changes: Vec<_> = review.changes().map(|c| (c.number, c.now.as_deref())).collect();
        assert_eq!(changes, [(4, None), (5, Some("Fifth"))]);
        assert_eq!(review.follows, Some(cards(t)[0].0.id.clone()));
    });
}

#[test]
fn a_mark_that_was_sent_is_moved_with_another_message() {
    e2e(two_pictures, |t| {
        note(t, 0, &[(0.3, 0.4, "Too pale"), (0.7, 0.6, "Why here?")]);
        t.click("composer-input");
        t.keys("enter");
        t.until("the message", |t| cards(t).len() == 1 && t.app(|app, _| app.reviews.history.len()) == 1);
        t.core.reply("t1", "On it.");
        t.until_text("On it.");
        t.run(600);
        change(t, 0);
        t.bounds("viewer-picture");
        t.run(500);
        let place = t.bounds("viewer-picture");
        let number = place.origin + point(place.size.width * 0.3, place.size.height * 0.4 - px(23.0));
        t.drag(number, number + point(place.size.width * 0.2, px(0.0)));
        done(t);
        t.click("composer-input");
        t.keys("enter");
        t.until("the change", |t| cards(t).len() == 2 && t.all("notes-card-").len() == 2);
        let said = sent(t).remove(1);
        assert!(said.contains("\n1. was moved, see the picture. It says: Too pale\n</karas-review>"), "{said}");
        // It is drawn where it is now.
        let (review, images) = cards(t).remove(1);
        assert_eq!((images, review.summary(Lang::En).as_str()), (1, "1 moved"));
        let drawn = image::open(&review.pictures[0].sent).unwrap().to_rgb8();
        let is_marked = |x: u32| drawn.enumerate_pixels().any(|(at, _, p)| at.abs_diff(x) < 8 && p.0 == [0x3e, 0x7b, 0xfa]);
        assert_eq!([270, 450, 630].map(is_marked), [false, true, true]);
        t.run(900);
        t.shot("moved");
    });
}

const TWO_FLOWS: &str = "Before:\n\n```mermaid\nflowchart LR\n  A[Cart] --> B[Checkout]\n  B --> C[Ship]\n```\n\nAfter:\n\n```mermaid\nflowchart LR\n  A[Cart] --> B[Checkout]\n  B --> D[Pay]\n  D --> C[Ship]\n```\n";

/// Both begin with the same words, by which they were told apart before.
#[test]
fn notes_on_a_diagram_take_the_source_of_that_one_along() {
    let two_flows = |core: &FakeCore| {
        core.keep_files();
        let address = core.add_session("omp", "work");
        core.reply(&address, TWO_FLOWS);
    };
    e2e(two_flows, |t| {
        t.until("the diagrams", |t| t.all("diag-body-").len() == 2);
        t.run(400);
        let mut all: Vec<_> = t.all("diag-body-").into_iter().filter_map(|id| Some((t.find(&id)?.top(), id))).collect();
        all.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        t.click(&all[1].1);
        t.bounds("viewer-picture");
        t.run(500);
        t.click("viewer-notes");
        say(t, (0.5, 0.5), "Call it payment");
        // Where only words go, they have it too, and end with the picture.
        t.click("viewer-copy-notes");
        t.until("the words", |t| t.clipboard().contains("Call it payment"));
        let source = "```mermaid\nflowchart LR\n  A[Cart] --> B[Checkout]\n  B --> D[Pay]\n  D --> C[Ship]\n```\n";
        let copied = t.clipboard();
        assert!(copied.contains(&format!("{source}The picture with the marks: /")), "{copied}");
        done(t);
        t.click("composer-input");
        t.keys("enter");
        t.until("the card", |t| cards(t).len() == 1 && t.all("notes-card-").len() == 1);
        let said = sent(t).remove(0);
        assert!(said.contains("\n1. Call it payment\nIt is drawn from the Mermaid source below. "), "{said}");
        assert!(said.ends_with(&format!("{source}</karas-review>")), "{said}");
        assert_eq!(said.matches("flowchart LR\n").count(), 1, "{said}");

        // The card has it folded.
        t.run(600);
        let shown = |t: &E2e| t.text().matches("B --> D[Pay]").count();
        let before = shown(t);
        let fold = t.all("notes-places-").remove(0);
        t.click(&fold);
        t.until("the source", |t| shown(t) == before + 1);
        t.run(300);
        t.shot("source");
    });
}

#[test]
fn notes_are_not_changed_again_while_a_change_is_on_its_way() {
    e2e(two_pictures, |t| {
        let history = |t: &mut E2e| t.app(|app, _| app.reviews.history.len());
        let write = |t: &mut E2e, words: &str| {
            t.bounds("viewer-picture");
            t.run(500);
            t.click("viewer-number-0");
            t.keys("cmd-a backspace");
            t.type_text(words);
            t.keys("enter");
            done(t);
            t.click("composer-input");
            t.keys("enter");
        };
        note(t, 0, &[(0.3, 0.4, "Too pale")]);
        t.click("composer-input");
        t.keys("enter");
        t.until("the message", |t| cards(t).len() == 1 && history(t) == 1);
        t.core.reply("t1", "On it.");
        t.until_text("On it.");
        t.run(600);

        t.core.hold(Some("terminal.send"));
        change(t, 0);
        write(t, "Darker");
        t.until("it to go", |t| t.app(|app, _| app.queue_view().sending.is_some()));
        change(t, 0);
        assert!(noted(t).is_empty() && !t.sees("viewer"), "it would start from before the change");
        assert!(t.app(|app, _| app.said()).unwrap().contains("still on their way"));

        // It arrived, and the window gets no turn to hear of that.
        t.core.hold(None);
        t.app(|app, cx| {
            let since = Instant::now();
            while app.queue_view().sending.is_some() {
                assert!(since.elapsed() < Duration::from_secs(20), "it never arrived");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(app.reviews.history.len(), 1);
            let first = app.reviews.history[0].review.id.clone();
            app.act_on_notes(crate::chat::notes_view::NotesAct::Change(first), cx);
            assert!(app.notes.here.is_empty(), "it would start from before the change");
        });

        t.until("the change", |t| history(t) == 2 && cards(t).len() == 2);
        t.core.reply("t1", "Done.");
        t.until_text("Done.");
        t.run(600);
        change(t, 0);
        write(t, "Black");
        t.until("the next change", |t| cards(t).len() == 3);
        let review = cards(t).remove(2).0;
        let change = review.changes().next().unwrap();
        assert_eq!((change.was.as_deref(), change.now.as_deref()), (Some("Darker"), Some("Black")));
    });
}

/// Has the only small picture in the composer open for notes.
fn open_noted(t: &mut E2e) {
    t.click("composer-notes-0");
    t.bounds("viewer-picture");
    t.run(500);
}

/// As a click on a notification does while a picture is open.
fn open_by_notice(t: &mut E2e, address: &str) {
    let tag = format!("session:hc:{address}");
    t.window(|window, cx| {
        let app = window.root::<KarasApp>().unwrap().unwrap();
        app.update(cx, |app, cx| app.open_notice(&tag, window, cx));
    });
    t.run(200);
    assert!(t.is_open(address) && t.sees("viewer"));
}

/// The notes that are kept for a composer that isn't open.
fn put_aside(t: &mut E2e, key: &str) -> Vec<String> {
    t.app(|app, _| {
        let draft = app.composer_mem.drafts().get(key);
        draft.into_iter().flat_map(|d| &d.notes).flat_map(|p| &p.marks).map(|m| m.text.clone()).collect()
    })
}

#[test]
fn notes_for_a_bot_never_go_to_a_session_that_a_notification_opens() {
    e2e(two_pictures, |t| {
        let bot = sessions::add_bot(t);
        t.open_session("t1");
        note(t, 0, &[(0.3, 0.4, "Too pale")]);
        let picture = t.app(|app, _| std::mem::take(&mut app.notes.here));
        t.click(&format!("sb-bot-{bot}"));
        t.app(|app, _| app.notes.here = picture);
        t.until("the row", |t| t.sees("composer-notes-0"));
        open_noted(t);
        open_by_notice(t, "t1");
        say(t, (0.7, 0.6), "Why here?");
        assert!(noted(t).is_empty(), "they went to the session that was opened");
        let key = format!("bot:{bot}");
        assert_eq!(put_aside(t, &key), ["Too pale", "Why here?"]);

        // Its session starts meanwhile, and gets what was written for the bot.
        t.app(|app, cx| {
            app.launch_bot_session(bot.clone(), true, "Morning.".into(), ComposerDraft::default(), cx);
        });
        t.until("its session", |t| t.app(|app, _| app.partition.home_pane_by_bot.contains_key(&bot)));
        t.until("it to open", |t| t.is_open("t2"));
        assert_eq!(noted(t).concat(), ["Too pale", "Why here?"]);
        assert!(put_aside(t, &key).is_empty());
    });
}

#[test]
fn notes_for_an_archived_session_never_go_to_one_that_a_notification_opens() {
    e2e(sessions::two_sessions, |t| {
        let (bot, old) = quiet_worker(t);
        let id = archive::archived_and_open(t, &bot, &old);
        note(t, 0, &[(0.3, 0.4, "Too pale")]);
        open_noted(t);
        open_by_notice(t, "t1");
        say(t, (0.7, 0.6), "Why here?");
        assert!(noted(t).is_empty(), "they went to the session that was opened");
        assert_eq!(put_aside(t, &format!("away:{id}")), ["Too pale", "Why here?"]);

        // Nor once it is gone for good.
        t.app(|app, cx| app.change_workspace(cx, |file| file.sessions.retain(|s| s.id != id)));
        say(t, (0.5, 0.8), "Third");
        assert!(noted(t).is_empty());
    });
}

#[test]
fn a_quiet_session_is_not_archived_while_notes_are_on_their_way_to_it() {
    e2e(sessions::two_sessions, |t| {
        let (_, old) = quiet_worker(t);
        t.open_session(&old);
        note(t, 0, &[(0.3, 0.4, "Too pale")]);
        t.app(|app, cx| {
            app.send_composer(cx);
            app.select_pane("hc:t1".into(), cx);
        });
        // Before anything of that gets on.
        archive::look(t);
        t.until("the message", |t| sent(t).iter().any(|text| Review::read(text).is_some()));
        t.run(1000);
        assert!(archive::told_to_leave(t).is_empty() && t.row(&old).is_some());
    });
}

fn a_review(t: &mut E2e) {
    comment(t, "trip.ts", "分钟", "分钟", "写上单位。");
    let before = sent(t).len();
    submit(t);
    t.until("the message", |t| sent(t).len() > before);
}

fn see_changes(t: &mut E2e) {
    t.until_text("排好了");
    open_panel(t);
    turn(t, "README.md");
    turn(t, "trip.ts");
}

fn a_change_by_omp(core: &FakeCore) {
    core.keep_files();
    a_change(core, "omp");
}

/// Reported: a review shows as raw text if a picture was left in the agent's input.
#[test]
fn a_review_that_takes_a_left_over_picture_along_is_still_a_card() {
    e2e(a_change_by_omp, |t| {
        see_changes(t);
        let file = t.home.join("shot.png");
        image::RgbImage::from_pixel(640, 400, image::Rgb([230, 120, 60])).save(&file).unwrap();
        t.app(|app, cx| app.attach_files(vec![file], cx));
        t.until("the picture", |t| t.all("att-chip-").len() == 1);
        t.core.fail_next("terminal.send", "timed out");
        t.send("Look.");
        t.until("the words to come back", |t| text(t) == "Look.");
        a_review(t);
        t.until("the card", |t| cards(t).len() == 1);
        assert_eq!(cards(t)[0].1, 1);
        t.run(500);
        t.shot("card");
        assert!(!t.text().contains("<karas-review") && !t.all("usr-img-").is_empty());
    });
}

/// What was typed in the terminal and not sent goes before it, and must not be hidden.
#[test]
fn words_that_were_left_in_the_agents_input_stay_visible() {
    e2e(a_change_by_omp, |t| {
        see_changes(t);
        t.core.leave_in_input("t1", "wait, ");
        a_review(t);
        t.until_text("wait, ");
        assert!(cards(t).is_empty());
    });
}
