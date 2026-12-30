//! Changing messages that wait for their turn.

use karas_core::outbox::{Attachment, Editor, Queued};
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

#[test]
fn a_changed_message_keeps_its_place_and_the_draft_comes_back() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one", "two"]);
        attach(t, "plan.txt");
        t.send("three");
        attach(t, "draft.txt");
        t.click("composer-input");
        t.type_text("a draft");

        t.click("queued-edit-2");
        assert_eq!((written(t).as_str(), t.sees("queued-cancel-2")), ("three", true));
        assert_eq!(t.app(|app, _| app.attachments[0].name.clone()), "plan.txt");
        t.click("att-rm-0");
        attach(t, "map.txt");
        // The composer has the focus already.
        t.type_text(" more");
        t.shot("editing");
        // Up doesn't put an earlier message in place of this one.
        t.keys("up");
        assert_eq!(written(t), "three more");
        t.keys("enter");
        assert_eq!(queue(t), ["one", "two", "three more"]);
        assert_eq!(files(t)[2], ["map.txt"]);
        assert_eq!(written(t), "a draft");
        assert_eq!(t.app(|app, _| app.attachments[0].name.clone()), "draft.txt");

        // One in the middle, saved with the button.
        t.click("queued-edit-1");
        rewrite(t, "second");
        t.click("cmp-send-btn");
        assert_eq!(queue(t), ["one", "second", "three more"]);

        // Cancelled, with escape and with the button.
        for cancel in ["escape", "button"] {
            t.click("queued-edit-2");
            t.click("att-rm-0");
            rewrite(t, "nonsense");
            if cancel == "escape" {
                t.keys("escape");
            } else {
                t.click("queued-cancel-2");
            }
            assert_eq!(queue(t), ["one", "second", "three more"], "{cancel}");
            assert_eq!(files(t)[2], ["map.txt"], "{cancel}");
            assert_eq!(written(t), "a draft", "{cancel}");
            assert_eq!(t.all("att-chip-").len(), 1, "{cancel}");
            assert!(!t.sees("queued-editing"), "{cancel}");
        }
        assert!(sent(t).is_empty());
    });
}

#[test]
fn a_message_being_changed_is_not_sent_nor_passed_when_the_session_is_free() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one", "two", "three"]);
        t.click("queued-edit-1");
        rewrite(t, "second");
        // What is before it goes, and it doesn't.
        t.core.reply("t1", "Free.");
        t.until("the first", |t| sent(t) == ["one"]);
        t.core.reply("t1", "Did one.");
        t.until("it to be free", |t| !t.sees("cmp-stop-btn"));
        t.run(1500);
        assert_eq!(sent(t), ["one"]);
        assert_eq!(queue(t), ["two", "three"]);
        assert_eq!(written(t), "second");
        t.shot("free");

        // Saved, it goes at once and only once, as it is now.
        t.keys("enter");
        t.until("it to go", |t| sent(t) == ["one", "second"]);
        t.run(500);
        t.core.reply("t1", "Did two.");
        t.until("the last", |t| sent(t) == ["one", "second", "three"]);
        t.core.reply("t1", "Did three.");
        t.run(1500);
        assert_eq!(sent(t).len(), 3);

        // Cancelled, it goes as it was.
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        t.send("four");
        t.click("queued-edit-0");
        rewrite(t, "nonsense");
        t.core.reply("t1", "Free again.");
        t.until("it to be free", |t| !t.sees("cmp-stop-btn"));
        t.run(1200);
        assert_eq!(sent(t).len(), 3);
        t.keys("escape");
        t.until("it to go", |t| sent(t).len() == 4);
        assert_eq!(sent(t)[3], "four");
    });
}

#[test]
fn a_change_goes_on_after_another_session_was_open() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one", "two"]);
        t.click("composer-input");
        t.type_text("a draft");
        t.click("queued-edit-0");
        rewrite(t, "first");

        t.open_session("t2");
        assert_eq!(written(t), "");
        t.type_text("elsewhere");
        // There escape is for nothing that can't be seen.
        t.keys("escape");
        t.core.reply("t1", "Free.");
        t.run(1500);
        assert!(sent(t).is_empty(), "it went while it was being changed");

        t.open_session("t1");
        assert_eq!((written(t).as_str(), t.sees("queued-editing")), ("first", true));
        t.click("composer-input");
        t.keys("enter");
        t.until("it to go", |t| sent(t) == ["first"]);
        assert_eq!((queue(t), written(t)), (vec!["two".to_string()], "a draft".to_string()));
        t.open_session("t2");
        assert_eq!(written(t), "elsewhere");
    });
}

#[test]
fn a_message_being_changed_can_be_removed_or_sent_at_once() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one", "two", "three", "four"]);
        t.click("composer-input");
        t.type_text("a draft");
        t.click("queued-edit-0");
        rewrite(t, "nonsense");
        t.click("queued-rm-0");
        assert_eq!((queue(t).len(), written(t).as_str()), (3, "a draft"));

        // As it reads in the composer. If that fails it waits first in line, changed.
        t.click("queued-edit-1");
        rewrite(t, "third");
        t.core.fail_next("terminal.send", "no room");
        t.click("queued-send-1");
        t.until("it to come back", |t| t.sees("queue-resume"));
        assert_eq!(sent(t), ["third"]);
        assert_eq!((queue(t).join(" "), written(t)), ("third two four".into(), "a draft".into()));

        // Another one leaves the change alone.
        t.click("queued-edit-0");
        t.type_text("!");
        t.click("queued-send-1");
        t.until("it to go", |t| sent(t) == ["third", "two"]);
        t.click("queued-rm-1");
        assert_eq!((queue(t), written(t)), (vec!["third".to_string()], "third!".to_string()));

        // While they are paused a changed one goes no sooner than the others.
        t.keys("enter");
        t.core.reply("t1", "Free.");
        t.run(1500);
        assert_eq!((queue(t), sent(t).len()), (vec!["third!".to_string()], 2));
        t.click("queued-edit-0");
        t.click("queue-resume");
        t.run(1200);
        assert_eq!(sent(t).len(), 2);
        t.keys("escape");
        t.until("it to go", |t| sent(t).last().unwrap() == "third!");
    });
}

#[test]
fn a_message_can_not_be_saved_empty() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one"]);
        attach(t, "plan.txt");
        t.send("two");
        t.click("composer-input");
        t.type_text("a draft");
        t.click("queued-edit-0");
        t.keys("cmd-a backspace enter");
        let said = t.app(|app, _| app.status_banner.clone()).unwrap_or_default();
        assert!(said.contains("can't be saved"), "{said:?}");
        t.click("queued-send-0");
        // Nor by going on to another.
        t.click("queued-edit-1");
        assert_eq!((queue(t).join(" "), t.sees("queued-cancel-0")), ("one two".into(), true));
        assert!(sent(t).is_empty());
        t.keys("escape");
        assert_eq!((queue(t).join(" "), written(t)), ("one two".into(), "a draft".into()));

        // A file is enough.
        t.click("queued-edit-1");
        t.keys("cmd-a backspace enter");
        assert_eq!((queue(t), files(t)[1].len()), (vec!["one".to_string(), String::new()], 1));
        assert_eq!(written(t), "a draft");
    });
}

#[test]
fn an_earlier_message_does_not_take_the_place_of_the_one_being_changed() {
    let talked = |core: &FakeCore| {
        core.add_session("omp", "work");
        let said = json!([{ "type": "text", "text": "Paint the fence." }]);
        core.record("t1", json!({ "role": "user", "content": said }));
        core.reply("t1", "Painted.");
    };
    e2e(talked, |t| {
        queue_up(t, &["one"]);
        attach(t, "plan.txt");
        t.send("two");
        t.click("composer-input");
        t.type_text("a draft");
        t.click("queued-edit-1");
        t.type_text(" more");
        let resend = t.all("msg-resend-").pop().expect("the earlier message can be sent again");
        t.click(&resend);
        assert_eq!((written(t).as_str(), t.all("att-chip-").len()), ("two more", 1));
        let said = t.app(|app, _| app.status_banner.clone()).unwrap_or_default();
        assert!(said.contains("Save or cancel"), "{said:?}");
        t.keys("enter");
        assert_eq!((queue(t).join(", "), written(t)), ("one, two more".into(), "a draft".into()));
        assert_eq!(files(t)[1], ["plan.txt"]);

        // With nothing being changed it is there to be sent again.
        t.click(&resend);
        assert_eq!(written(t), "Paint the fence.");
        assert!(sent(t).is_empty());
    });
}

#[test]
fn messages_are_changed_one_after_another_with_the_keyboard() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("composer-input");
        t.type_text("a draft");
        t.keys("cmd-shift-e");
        assert_eq!(written(t), "a draft");
        t.keys("cmd-a backspace");

        queue_up(t, &["one", "two", "three"]);
        t.type_text("a draft");
        t.keys("cmd-shift-e");
        t.type_text(" c");
        t.keys("cmd-shift-e");
        assert_eq!(written(t), "two");
        t.type_text(" b");
        t.keys("cmd-shift-e");
        t.type_text(" a");
        t.keys("enter");
        assert_eq!(queue(t), ["one a", "two b", "three c"]);
        assert_eq!(written(t), "a draft");

        // Enter saves whatever it says, also where it would pick something in a new message.
        std::fs::write(t.home.join("work/notes.md"), "text").unwrap();
        for text in ["/compact", "see @notes.md"] {
            t.keys("cmd-shift-e");
            t.app(|app, cx| app.composer_input.update(cx, |input, cx| input.set_text(format!("{text} "), cx)));
            t.keys("enter");
            assert_eq!(queue(t)[2], text);
            t.keys("cmd-shift-e");
            t.keys("enter");
            assert_eq!((queue(t)[2].as_str(), written(t).as_str()), (text, "a draft"));
        }
        assert!(sent(t).is_empty());
    });
}

#[test]
fn what_comes_late_for_the_draft_does_not_end_up_in_the_message_being_changed() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one"]);
        let file = t.home.join("late.txt");
        std::fs::write(&file, "text").unwrap();
        t.core.fail_next("terminal.send", "no room");
        let id = t.app(|app, _| app.queue_view().waiting[0].id.clone());
        let window = t.window;
        // The file and the message are on their way when the change starts.
        window
            .update(&mut t.cx, |app, window, cx| {
                app.attach_files(vec![file], cx);
                app.send_message("t1", "earlier".into(), Vec::new(), crate::app::Origin::Composer, cx);
                app.edit_queued(&id, window, cx);
            })
            .unwrap();
        t.until("the message to come back", |t| t.app(|app, _| app.status_banner.is_some()));
        t.run(500);
        assert_eq!((written(t).as_str(), t.all("att-chip-").len()), ("one", 0));
        t.keys("escape");
        assert_eq!((written(t).as_str(), t.all("att-chip-").len()), ("earlier", 1));
        assert_eq!(files(t), [Vec::<String>::new()]);
    });
}

#[test]
fn what_was_not_sent_can_be_taken_along_when_the_session_ends() {
    let after = |home: &std::path::Path| {
        let drafts = std::fs::read_to_string(home.join("config/drafts.json")).unwrap();
        let drafts: serde_json::Value = serde_json::from_str(&drafts).unwrap();
        assert_eq!(drafts["hc:t1"]["text"], "one\n\nsecond\n\na draft");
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
        assert_eq!(t.clipboard(), "one\n\nsecond\n\na draft");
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
        let (outbox, _events) = karas_core::outbox::Outbox::open();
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
        t.click("queued-edit-0");
        t.type_text(" changed");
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
        assert_eq!(queue(t), ["secret one", "secret two", "secret three"]);
        assert_eq!((written(t).as_str(), file.exists()), ("secret one changed", true));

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

/// What a restart in the middle of a change leaves on disk. The queue is kept by itself.
#[test]
fn a_change_is_kept_with_the_drafts() {
    e2e(two_sessions, |t| {
        queue_up(t, &["one", "two"]);
        t.click("composer-input");
        t.type_text("a draft");
        t.click("queued-edit-0");
        let kept = |t: &mut E2e| {
            t.app(|app, _| app.saved_drafts.get("hc:t1").map(|draft| draft.text.clone()).unwrap_or_default())
        };
        t.until("the draft", |t| kept(t) == "a draft");
        rewrite(t, "first");
        t.until("the change", |t| kept(t) == "first\n\na draft");
        t.keys("cmd-a backspace");
        t.until("nothing of it", |t| kept(t) == "a draft");
        t.type_text("first");
        t.open_session("t2");
        t.run(700);
        assert_eq!(kept(t), "first\n\na draft");
    });
}

/// Has the app find this queue when it starts.
fn left(queue: serde_json::Value) {
    let dir = karas_core::config::karas_config_dir();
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
        let said = t.app(|app, _| app.status_banner.clone()).unwrap_or_default();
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

        outbox.edit("t1", "p", Editor::Phone).unwrap();
        t.until("the note", |t| t.sees("queued-note-1"));
        t.shot("on-the-phone");
        t.click("queued-edit-1");
        assert_eq!(written(t), "", "both change it");
        let changed = Queued { id: "p".into(), text: "changed there".into(), ..Queued::default() };
        outbox.save("t1", Editor::Phone, changed).unwrap();
        outbox.remove("t1", &ours, Editor::Phone).unwrap();
        t.until("one to be left", |t| !t.sees("queued-send-1"));
        assert_eq!(queue(t), ["changed there"]);

        // And the other way round.
        t.click("queued-edit-0");
        rewrite(t, "changed here");
        assert!(outbox.edit("t1", "p", Editor::Phone).is_err());
        t.keys("enter");
        assert_eq!(outbox.view("t1").waiting[0].text, "changed here");
        t.core.reply("t1", "Free.");
        t.until("it to go", |t| sent(t) == ["changed here"]);
        t.until_text("changed here");
    });
}
