//! Messages that wait for their turn, and taking them back to write on.

use karas_core::sessions::outbox::{Attachment, Editor, Queued};
use serde_json::json;

use super::*;

fn two_sessions(core: &FakeCore) {
    for text in ["The first.", "The second."] {
        let address = core.add_session("omp", "work");
        core.reply(&address, text);
    }
}

fn sent(t: &E2e) -> Vec<String> {
    let calls = t.core.calls("terminal.send");
    calls.iter().map(|c| c["text"].as_str().unwrap().to_string()).collect()
}

fn written(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

/// The texts that wait for the open session, in order.
fn queue(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| app.queue_view().waiting.into_iter().map(|q| q.text).collect())
}

/// The names of the files of each message that waits for the open session.
fn files(t: &mut E2e) -> Vec<Vec<String>> {
    let names = |q: Queued| q.attachments.into_iter().map(|a| a.name).collect();
    t.app(|app, _| app.queue_view().waiting.into_iter().map(names).collect())
}

/// Opens the first session, which works, and lets these wait for it.
fn queue_up(t: &mut E2e, texts: &[&str]) {
    t.open_session("t1");
    t.core.set("t1", "status", json!({ "state": "working" }));
    t.bounds("cmp-stop-btn");
    for text in texts {
        t.send(text);
    }
    assert_eq!(queue(t), texts);
}

fn attach(t: &mut E2e, name: &str) {
    let file = t.home.join(name);
    std::fs::write(&file, "text").unwrap();
    t.app(|app, cx| app.attach_files(vec![file], cx));
    t.until("the file", |t| t.app(|app, _| app.attachments.iter().any(|a| a.name == name)));
}

/// Replaces what the composer says by typing.
fn rewrite(t: &mut E2e, text: &str) {
    t.keys("cmd-a backspace");
    t.type_text(text);
}

/// What the files say that a restart would begin with: the draft of the first session, and the queue.
fn on_disk(t: &E2e) -> (String, String) {
    let read = |name: &str| std::fs::read_to_string(t.home.join("config").join(name)).unwrap_or_default();
    let drafts: serde_json::Value = serde_json::from_str(&read("drafts.json")).unwrap_or_default();
    (drafts["hc:t1"]["text"].as_str().unwrap_or_default().to_string(), read("queue.json"))
}

fn attached(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| app.attachments.iter().map(|a| a.name.clone()).collect())
}

#[test]
fn a_queued_message_becomes_what_is_being_written() {
    let sessions = |core: &FakeCore| {
        two_sessions(core);
        core.keep_files();
    };
    e2e(sessions, |t| {
        queue_up(t, &["one", "two"]);
        attach(t, "plan.txt");
        t.send("three");
        attach(t, "draft.txt");
        t.click("composer-input");
        t.type_text("a draft");
        t.shot("waits");

        t.click("queued-edit-2");
        assert_eq!(queue(t), ["one", "two"]);
        assert_eq!((written(t).as_str(), attached(t)), ("three\n\na draft", vec!["plan.txt".into(), "draft.txt".into()]));
        assert!(!t.sees("queued-edit-2") && !t.text().contains("Editing"));
        // The caret is at the end, and escape has nothing to cancel.
        t.type_text("!");
        t.shot("taken");
        t.keys("escape");
        assert_eq!((written(t).as_str(), queue(t).len()), ("three\n\na draft!", 2));
        // It waits behind the others now, as anything that is sent.
        t.click("composer-input");
        t.keys("enter");
        assert_eq!(queue(t), ["one", "two", "three\n\na draft!"]);
        assert_eq!(files(t)[2], ["plan.txt", "draft.txt"]);
        assert_eq!((written(t).as_str(), attached(t).len()), ("", 0));

        // Those behind one that was taken go, and it stays.
        t.click("queued-edit-0");
        t.core.reply("t1", "Free.");
        t.until("the second", |t| sent(t) == ["two"]);
        t.core.reply("t1", "Did two.");
        t.until("the third", |t| sent(t).len() == 2);
        assert!(sent(t)[1].ends_with("three\n\na draft!"), "{:?}", sent(t));
        t.core.reply("t1", "Did three.");
        t.until("it to be free", |t| !t.sees("cmp-stop-btn"));
        t.run(1500);
        assert_eq!((sent(t).len(), written(t).as_str()), (2, "one"));
        t.keys("enter");
        t.until("it to go", |t| sent(t).len() == 3);
        assert_eq!((sent(t)[2].as_str(), written(t).as_str()), ("one", ""));
    });
}

#[test]
fn a_message_that_was_taken_out_is_still_a_draft_after_a_restart() {
    let first = |t: &mut E2e| {
        queue_up(t, &["one", "two"]);
        t.click("composer-input");
        t.type_text("a draft");
        t.click("queued-edit-0");
        // At once, and not only when drafts are written down now and then.
        let (draft, queue) = on_disk(t);
        assert_eq!(draft, "one\n\na draft");
        assert!(queue.contains("two") && !queue.contains("\"one\""), "{queue}");
        t.open_session("t2");
        assert_eq!(written(t), "");
        t.run(700);
        assert_eq!(on_disk(t).0, "one\n\na draft");
    };
    e2e_and_again(two_sessions, first, |t| {
        t.open_session("t1");
        assert_eq!((written(t).as_str(), queue(t)), ("one\n\na draft", vec!["two".to_string()]));
        assert!(sent(t).is_empty());
    });
}

#[test]
fn one_that_just_went_is_neither_lost_nor_sent_twice() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one"]);
        t.click("composer-input");
        t.type_text("a draft");
        let id = t.app(|app, _| app.queue_view().waiting[0].id.clone());
        t.core.reply("t1", "Free.");
        t.until("it to go", |t| sent(t) == ["one"]);
        // The click was on a row that the last frame still had.
        t.window.update(&mut t.cx, |app, window, cx| app.edit_queued(&id, window, cx)).unwrap();
        let said = t.app(|app, _| app.said()).unwrap_or_default();
        assert!(said.contains("It can't be edited now"), "{said:?}");
        t.core.reply("t1", "Did one.");
        t.run(1500);
        assert_eq!((written(t).as_str(), sent(t).len()), ("a draft", 1));
        t.run(700);
        assert_eq!(on_disk(t).0, "a draft");

        // Where the draft can't be kept it stays in the queue.
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        t.keys("cmd-a backspace");
        t.send("two");
        let drafts = t.home.join("config/drafts.json");
        let _ = std::fs::remove_file(&drafts);
        std::fs::create_dir(&drafts).unwrap();
        t.click("queued-edit-0");
        assert_eq!((queue(t), written(t).as_str()), (vec!["two".to_string()], ""));
        std::fs::remove_dir(&drafts).unwrap();
        t.click("queued-edit-0");
        assert_eq!((queue(t).len(), written(t).as_str()), (0, "two"));
    });
}

#[test]
fn what_waits_can_be_removed_or_sent_at_once() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one", "two", "three", "four"]);
        t.click("composer-input");
        t.type_text("a draft");
        t.click("queued-rm-0");
        // If it fails it waits first in line.
        t.core.fail_next("terminal.send", "no room");
        t.click("queued-send-1");
        t.until("it to come back", |t| t.sees("queue-resume"));
        assert_eq!((sent(t), queue(t).join(" ")), (vec!["three".to_string()], "three two four".into()));
        // That one can be taken out as any other, and the rest stay paused.
        t.click("queued-edit-0");
        assert_eq!((queue(t).join(" ").as_str(), written(t).as_str()), ("two four", "three\n\na draft"));
        t.core.reply("t1", "Free.");
        t.run(1500);
        assert_eq!(sent(t).len(), 1);
        t.click("queue-resume");
        t.until("the next", |t| sent(t).last().unwrap() == "two");
        assert_eq!(written(t), "three\n\na draft");
    });
}

#[test]
fn up_takes_what_waits_one_after_another_and_then_what_was_sent() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("composer-input");
        t.type_text("a draft");
        t.keys("cmd-shift-e");
        assert_eq!(written(t), "a draft");
        t.keys("cmd-a backspace");

        queue_up(t, &["one", "two", "three"]);
        t.keys("up");
        assert_eq!((written(t).as_str(), queue(t).len()), ("three", 2));
        t.type_text(" c");
        t.keys("up");
        assert_eq!((written(t).as_str(), queue(t).len()), ("two\n\nthree c", 1));
        // Through the lines of what is there first.
        t.keys("up");
        assert_eq!(queue(t).len(), 1);
        for _ in 0..4 {
            if !queue(t).is_empty() {
                t.keys("up");
            }
        }
        assert_eq!((written(t).as_str(), queue(t).len()), ("one\n\ntwo\n\nthree c", 0));

        // With nothing left that waits it is for what was sent, as ever.
        t.keys("cmd-a backspace up");
        assert_eq!(written(t), "three");
        // What is taken meanwhile isn't replaced by what was sent before that.
        t.keys("down");
        queue_up(t, &["four", "five"]);
        t.keys("cmd-shift-e");
        t.keys("cmd-a backspace");
        t.keys("cmd-shift-e");
        assert_eq!((written(t).as_str(), queue(t).len()), ("four", 0));

        // Enter sends one that ends with a file, and doesn't pick the file again.
        std::fs::write(t.home.join("work/notes.md"), "text").unwrap();
        t.keys("cmd-a backspace");
        t.app(|app, cx| app.composer_input.update(cx, |input, cx| input.set_text("see @notes.md ", cx)));
        t.keys("enter");
        assert_eq!(queue(t), ["see @notes.md"]);
        t.keys("up enter");
        assert_eq!((queue(t), written(t).as_str()), (vec!["see @notes.md".to_string()], ""));
        assert!(sent(t).is_empty());
    });
}

#[test]
fn what_comes_back_late_joins_a_message_that_was_taken_out() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one"]);
        let file = t.home.join("late.txt");
        std::fs::write(&file, "text").unwrap();
        t.core.fail_next("terminal.send", "no room");
        let id = t.app(|app, _| app.queue_view().waiting[0].id.clone());
        let window = t.window;
        window
            .update(&mut t.cx, |app, window, cx| {
                app.attach_files(vec![file], cx);
                app.send_message("t1", "earlier".into(), Vec::new(), crate::app::Origin::Composer, cx);
                app.edit_queued(&id, window, cx);
            })
            .unwrap();
        t.until("the message to come back", |t| t.app(|app, _| app.said().is_some()));
        t.until("the file", |t| t.all("att-chip-").len() == 1);
        assert_eq!((written(t).as_str(), queue(t).len()), ("earlier\n\none", 0));
    });
}

#[test]
fn what_was_not_sent_can_be_taken_along_when_the_session_ends() {
    let after = |home: &std::path::Path| {
        let drafts = std::fs::read_to_string(home.join("config/drafts.json")).unwrap();
        let drafts: serde_json::Value = serde_json::from_str(&drafts).unwrap();
        assert_eq!(drafts["hc:t1"]["text"], "one\n\nsecond");
    };
    e2e_and_after(two_sessions, |t| {
        queue_up(t, &["one", "two"]);
        t.click("composer-input");
        t.type_text("a draft");
        t.click("queued-edit-1");
        rewrite(t, "second");
        t.core.exit("t1", 7);
        t.click("ended-copy-unsent");
        t.shot("ended");
        assert_eq!(t.clipboard(), "one\n\nsecond");
        t.click("ended-close");
        t.until("it to go", |t| t.row("t1").is_none());
        assert_eq!((t.is_open("t2"), written(t).as_str()), (true, ""));
        t.run(700);
    }, after);
}

#[test]
fn what_waits_goes_with_a_session_that_is_closed() {
    let after = |home: &std::path::Path| {
        for file in ["queue.json", "drafts.json"] {
            let kept = std::fs::read_to_string(home.join("config").join(file)).unwrap_or_default();
            assert!(!kept.contains("secret"), "{file}: {kept}");
        }
        // As the next start finds it. This process still has the lock.
        std::fs::remove_file(home.join("config/queue.lock")).unwrap();
        let (outbox, _events) = karas_core::sessions::outbox::Outbox::open();
        assert_eq!((outbox.trouble(), outbox.waiting()), (None, Vec::new()));
    };
    e2e_and_after(two_sessions, |t| {
        queue_up(t, &["secret one", "secret two"]);
        // Where the core puts files for the session.
        let folder = t.home.join("files/t1");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("plan.txt");
        std::fs::write(&file, "text").unwrap();
        let path = file.to_string_lossy().into_owned();
        let message = Queued::new("secret three".into(), vec![Attachment { name: "plan.txt".into(), path }]);
        t.app(|app, _| app.outbox.post("t1", message)).unwrap();
        t.until("all three", |t| t.sees("queued-send-2"));
        t.click("composer-input");
        t.type_text("a draft");
        let close = |t: &mut E2e| {
            let row = t.row("t1").unwrap();
            t.hover(&row);
            t.click("sb-pane-x-hc:t1");
            t.click("close-session-confirm");
        };

        // It couldn't be ended, so everything is as it was.
        t.core.fail_next("terminal.kill", "no");
        close(t);
        t.until("the reason", |t| t.app(|app, _| app.said().is_some()));
        assert_eq!(queue(t), ["secret one", "secret two", "secret three"]);
        assert_eq!((written(t).as_str(), file.exists()), ("a draft", true));

        close(t);
        t.until("it to go", |t| t.row("t1").is_none() && t.is_open("t2"));
        t.until("the queue to go", |t| t.app(|app, _| app.outbox.waiting().is_empty()));
        t.until("the file to go", |_| !file.exists());
        t.run(1200);
        assert_eq!(written(t), "");
        assert_eq!(t.app(|app, _| app.saved_drafts["hc:t1"].text.clone()), "a draft");
        assert!(sent(t).is_empty());
    }, after);
}

/// Has the app find this queue when it starts.
fn left(queue: serde_json::Value) {
    let dir = karas_core::system::config::karas_config_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("queue.json"), queue.to_string()).unwrap();
}

#[test]
fn what_waited_before_a_restart_is_paused_until_it_is_told_to_go_on() {
    let quit = |core: &FakeCore| {
        two_sessions(core);
        left(json!({ "version": 1, "sessions": { "t1": {
            "waiting": [{ "id": "b", "text": "two" }, { "id": "c", "text": "three" }],
            "held": false,
            "sending": { "id": "a", "text": "one" },
        } } }));
    };
    e2e(quit, |t| {
        t.open_session("t1");
        t.bounds("queue-resume");
        t.run(1500);
        assert_eq!((sent(t).len(), queue(t)), (0, vec!["one".to_string(), "two".into(), "three".into()]));
        assert_eq!(written(t), "", "it came back as a draft");
        // It isn't known whether the first arrived.
        assert!(t.sees("queued-note-0") && !t.sees("queued-note-1"));
        t.shot("paused");

        t.click("queue-resume");
        t.until("the next", |t| sent(t) == ["two"]);
        t.core.reply("t1", "Did two.");
        t.until("the last", |t| sent(t) == ["two", "three"]);
        t.core.reply("t1", "Did three.");
        t.run(1500);
        assert_eq!((sent(t).len(), queue(t)), (2, vec!["one".to_string()]));
        t.shot("uncertain");
        t.click("queued-send-0");
        t.until("it to go", |t| sent(t) == ["two", "three", "one"]);
        assert!(queue(t).is_empty());
    });
}

#[test]
fn a_queue_that_cannot_be_read_does_not_keep_the_app_from_opening() {
    let newer = |core: &FakeCore| {
        two_sessions(core);
        left(json!({ "version": 9, "sessions": ["something else"] }));
    };
    e2e(newer, |t| {
        t.open_session("t1");
        let said = t.app(|app, _| app.said()).unwrap_or_default();
        assert!(said.contains("can't be read") && said.contains("queue-"), "{said:?}");
        t.shot("said");
        t.send("hello");
        t.until("it to go", |t| sent(t) == ["hello"]);
    });
}

#[test]
fn a_phone_and_the_window_change_the_same_queue() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one"]);
        let outbox = t.app(|app, _| app.outbox.clone());
        let ours = outbox.view("t1").waiting[0].id.clone();
        let phone = Queued { id: "p".into(), text: "from the phone".into(), ..Queued::default() };
        outbox.post("t1", phone).unwrap();
        t.until("its row", |t| t.sees("queued-send-1"));

        outbox.edit("t1", "p").unwrap();
        t.until("the note", |t| t.sees("queued-note-1"));
        t.shot("on-the-phone");
        t.click("queued-edit-1");
        assert_eq!(written(t), "", "both change it");
        let changed = Queued { id: "p".into(), text: "changed there".into(), ..Queued::default() };
        outbox.save("t1", changed).unwrap();
        outbox.remove("t1", &ours, Editor::Phone).unwrap();
        t.until("one to be left", |t| !t.sees("queued-send-1"));
        assert_eq!(queue(t), ["changed there"]);

        // Nor can it be had there once it was taken here.
        t.click("queued-edit-0");
        assert_eq!(written(t), "changed there");
        assert!(outbox.edit("t1", "p").is_err());
        rewrite(t, "changed here");
        t.keys("enter");
        t.core.reply("t1", "Free.");
        t.until("it to go", |t| sent(t) == ["changed here"]);
        t.until_text("changed here");
    });
}
