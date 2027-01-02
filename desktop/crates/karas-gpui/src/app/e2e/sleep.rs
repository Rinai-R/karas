//! Sessions whose agent is quit in their place, and that go on with the next message.

use karas_core::herdr::HerdrPane;
use karas_core::sessions::outbox::Queued;
use serde_json::{Value, json};

use super::archive::{AT_REST, is_archived, look, menu, told_to_leave, was_quiet, worker};
use super::sessions::{two_sessions, working_bot};
use super::*;
use crate::chat::composer_extras::ComposerDraft;

/// A chat that could sleep and did something `hours` ago.
fn chat(t: &mut E2e, title: &str, hours: i64) -> String {
    let address = t.core.add_session("omp", "gamma");
    t.until("its row", |t| t.row(&address).is_some());
    can_sleep(t, &address, title, hours);
    address
}

fn can_sleep(t: &mut E2e, address: &str, title: &str, hours: i64) {
    t.core.put_below_keeper(address);
    t.core.reply(address, &format!("{title}: done."));
    t.core.set(address, "foreground", json!({ "name": "omp", "pid": AT_REST.id() }));
    t.core.set(address, "title", json!(title));
    was_quiet(t, address, hours);
}

fn pane(t: &mut E2e, address: &str) -> HerdrPane {
    t.app(|app, _| app.sessions.snapshot().panes.iter().find(|p| p.address == address).cloned().unwrap())
}

fn sleeps(t: &mut E2e, address: &str) -> bool {
    pane(t, address).asleep
}

/// How often the session was told this, however that went.
fn sent(t: &E2e, address: &str, text: &str) -> usize {
    let sent = t.core.calls("terminal.send");
    sent.iter().filter(|c| c["terminal"] == address && c["text"] == text).count()
}

/// How often this is in the conversation as something the user said.
fn said(t: &E2e, address: &str, text: &str) -> usize {
    let file = std::fs::read_to_string(t.core.transcript(address)).unwrap();
    file.lines().filter(|line| line.contains("\"user\"") && line.contains(text)).count()
}

fn composer(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

#[test]
fn a_quiet_session_sleeps_in_its_place_and_a_message_wakes_it() {
    e2e(two_sessions, |t| {
        let old = chat(t, "Fix the roof", 3);
        let recent = chat(t, "Paint the door", 1);
        t.app(|app, _| app.activity.toggle_pin(&format!("hc:{old}")));
        t.open_session("t1");
        let before = pane(t, &old);
        look(t);
        t.until("it to sleep", |t| sleeps(t, &old));
        t.run(800);
        assert_eq!(told_to_leave(t), [json!(old)]);
        assert!(!sleeps(t, &recent));
        // All else is as it was: its place, its time, what it is called, and no news of it.
        let now = pane(t, &old);
        assert_eq!(
            (now.status.as_str(), now.last_active_ms, now.turns, &now.session_id, now.conversation_title()),
            ("done", before.last_active_ms, before.turns, &before.session_id, before.conversation_title()),
        );
        assert!(t.app(|app, _| app.activity.is_pinned(&now.id) && !app.activity.is_unread(&now.id)));
        assert!(t.app(|app, _| app.said()).is_none());
        // The core has nothing it could put a shell in.
        assert_eq!(t.core.terminal(&old)["keep"], json!(false));
        assert!(t.sees(&format!("sb-at-{}-Asleep", now.id)));
        t.shot("row");

        t.open_session(&old);
        t.until_text("Fix the roof: done.");
        assert!(t.sees("chat-live-Asleep"));
        t.shot("open");
        assert!(sleeps(t, &old), "reading it wakes nothing");

        t.send("And the chimney?");
        t.until("it to be told", |t| said(t, &old, "And the chimney?") == 1);
        t.until("it to work", |t| pane(t, &old).is_working());
        t.core.reply(&old, "It stands.");
        t.until_text("It stands.");
        t.run(1500);
        assert!(!t.sees("chat-live-Asleep") && !t.sees(&format!("sb-at-{}-Asleep", now.id)));
        assert_eq!((sent(t, &old, "And the chimney?"), said(t, &old, "And the chimney?")), (1, 1));
        assert_eq!(t.core.terminal(&old)["keep"], json!(true));
        assert!(t.core.calls("terminal.run").is_empty());

        // And again.
        t.open_session("t1");
        was_quiet(t, &old, 3);
        t.app(|app, _| app.sleep = Default::default());
        look(t);
        t.until("it to sleep", |t| sleeps(t, &old));
    });
}

#[test]
fn a_session_that_is_in_use_stays_awake() {
    e2e(two_sessions, |t| {
        working_bot(t);
        can_sleep(t, "t3", "Lead", 90);
        // One that was started before there was this.
        was_quiet(t, "t2", 90);
        let quiet = chat(t, "Quiet", 30);
        let worked_for = chat(t, "Waits for its helper", 30);
        let helper = t.core.add_child(&worked_for, "omp", "gamma");
        t.until("its row", |t| t.row(&helper).is_some());
        t.core.set(&helper, "status", json!({ "state": "working" }));
        let asks = chat(t, "Asks", 30);
        t.core.set(&asks, "status", json!({ "state": "blocked", "kind": "question" }));
        was_quiet(t, &asks, 30);
        let queued = chat(t, "Queued", 30);
        t.app(|app, _| {
            app.outbox.hold(&queued);
            let message = Queued { id: "q".into(), text: "Later".into(), ..Default::default() };
            app.outbox.post(&queued, message).unwrap();
        });
        let drafted = chat(t, "Drafted", 30);
        let open = chat(t, "Open", 30);
        t.open_session(&drafted);
        t.click("composer-input");
        t.type_text("Not yet");
        t.open_session(&open);
        look(t);
        t.until("the quiet one to sleep", |t| sleeps(t, &quiet));
        t.run(1500);
        assert_eq!(told_to_leave(t), [json!(quiet)]);

        t.app(|app, _| app.cfg.sleep.enabled = false);
        t.open_session("t1");
        look(t);
        t.run(1000);
        assert!(!sleeps(t, &open));
    });
}

#[test]
fn a_session_stays_awake_if_something_comes_at_the_last_moment() {
    e2e(two_sessions, |t| {
        let (drafted, other) = (chat(t, "Drafted", 4), chat(t, "Other", 3));
        look(t);
        // That one is on its way already.
        t.app(|app, _| app.composer_mem.save_draft(&format!("hc:{drafted}"), ComposerDraft::new("Wait".into(), vec![])));
        t.until("the other to sleep", |t| sleeps(t, &other));
        t.run(500);
        assert_eq!(told_to_leave(t), [json!(other)]);
        assert_eq!(t.core.terminal(&drafted)["keep"], json!(true));

        // Another session writes to one that is ready to sleep.
        let told = chat(t, "Told", 3);
        t.core.work_at_next("terminal.keep");
        look(t);
        t.until("it to be told", |t| said(t, &told, "Meanwhile") == 1);
        t.until("it to be kept again", |t| t.core.terminal(&told)["keep"] == json!(true));
        t.run(800);
        assert_eq!(told_to_leave(t), [json!(other)]);
        assert!(!sleeps(t, &told) && pane(t, &told).is_working());
    });
}

#[test]
fn a_session_that_does_not_wake_says_why_and_keeps_the_message() {
    e2e(two_sessions, |t| {
        let old = chat(t, "Fix the roof", 3);
        t.open_session("t1");
        look(t);
        t.until("it to sleep", |t| sleeps(t, &old));
        t.open_session(&old);
        t.core.fail_next("the agent", "omp: command not found");
        t.send("And the chimney?");
        // Where it was: nothing else waited.
        t.until("why not", |t| t.app(|app, _| app.said()).is_some());
        let told = t.app(|app, _| app.said()).unwrap();
        assert!(told.contains("omp: command not found"), "{told}");
        t.run(500);
        t.shot("not-woken");
        assert!(sleeps(t, &old) && said(t, &old, "And the chimney?") == 0);
        assert_eq!((sent(t, &old, "And the chimney?"), composer(t).as_str()), (0, "And the chimney?"));
        t.click("composer-input");
        t.keys("enter");
        t.until("it to be told", |t| said(t, &old, "And the chimney?") == 1);
        t.core.reply(&old, "It stands.");
        t.until_text("It stands.");
        t.run(800);
        assert_eq!(sent(t, &old, "And the chimney?"), 1);

        // One that waits in the queue, as from a phone.
        t.open_session("t1");
        was_quiet(t, &old, 3);
        t.app(|app, _| app.sleep = Default::default());
        look(t);
        t.until("it to sleep", |t| sleeps(t, &old));
        t.core.fail_next("the agent", "omp: command not found");
        let message = Queued { id: "q".into(), text: "And the door?".into(), ..Default::default() };
        t.app(|app, _| app.outbox.post(&old, message).unwrap());
        t.until("why not", |t| {
            let waits = t.app(|app, _| app.outbox.view(&old).waiting);
            waits.first().and_then(|q| q.why.clone()).is_some_and(|why| {
                why.zh.contains("智能体没有重新启动") && why.zh.contains("omp: command not found")
            })
        });
        t.app(|app, _| app.outbox.resume(&old));
        t.until("it to be told", |t| said(t, &old, "And the door?") == 1);
        t.run(800);
        assert_eq!(sent(t, &old, "And the door?"), 1);
    });
}

#[test]
fn a_sleeping_session_whose_terminal_was_lost_goes_on_in_another() {
    e2e(two_sessions, |t| {
        let old = chat(t, "Fix the roof", 3);
        let id = format!("hc:{old}");
        t.app(|app, _| app.activity.toggle_pin(&id));
        t.open_session("t1");
        look(t);
        t.until("it to sleep", |t| sleeps(t, &old));
        t.open_session(&old);
        t.click("composer-input");
        t.type_text("Half a sentence");
        t.app(|app, _| {
            app.outbox.hold(&old);
            let message = Queued { id: "q".into(), text: "The chimney first".into(), ..Default::default() };
            app.outbox.post(&old, message).unwrap();
        });
        t.core.lose(&old);
        t.run(600);
        assert!(sleeps(t, &old), "its row stays");
        look(t);
        t.until("another in its place", |t| t.core.terminal(&old).is_null() && t.row(&old).is_none());
        t.run(500);
        let new = t.app(|app, _| app.active_pane().unwrap().address.clone());
        assert_ne!(new, old);
        assert!(sleeps(t, &new) && t.app(|app, _| app.activity.is_pinned(&format!("hc:{new}"))));
        t.until_text("Fix the roof: done.");
        assert_eq!(composer(t), "Half a sentence");
        assert_eq!(t.core.calls("terminal.run").len(), 1);
        assert_eq!(t.core.terminal(&new)["keep"], json!(false));
        t.app(|app, cx| app.resume_queue(cx));
        t.until("it to be told", |t| said(t, &new, "The chimney first") == 1);
        t.run(1000);
        assert_eq!(sent(t, &new, "The chimney first"), 1);
        // Nobody looks after it twice.
        look(t);
        t.run(600);
        assert_eq!(t.core.calls("terminal.run").len(), 1);
    });
}

#[test]
fn a_sleeping_worker_can_be_archived() {
    e2e(two_sessions, |t| {
        working_bot(t);
        let old = worker(t, "Fix the roof", 3);
        t.core.put_below_keeper(&old);
        t.open_session("t1");
        look(t);
        t.until("it to sleep", |t| sleeps(t, &old));
        let files = t.home.join("config/asleep");
        assert!(files.join(&old).exists());
        menu(t, &old, "sb-ctx-archive");
        t.until("it in the archive", |t| t.row(&old).is_none() && is_archived(&old));
        t.until("its terminal to end", |t| t.core.terminal(&old)["state"] == "finished");
        t.until("its files to go", |_| !files.join(&old).exists());
        assert!(!files.join(format!("{old}.json")).exists());
        assert_eq!(t.core.terminal(&old)["reason"], Value::from("killed"));
    });
}

#[test]
fn each_time_of_idle_sessions_is_next_to_what_it_is_for() {
    e2e(two_sessions, |t| {
        t.keys("cmd-,");
        t.until("the settings", |t| t.sees("settings-modal-card"));
        t.click("set-nav-chat");
        t.until("the group", |t| t.sees("set-sleep"));
        t.run(400);
        for id in ["set-sleep", "set-archive"] {
            let (switch, more) = (t.bounds(id), t.bounds(&format!("{id}-inc")));
            assert!((switch.center().y - more.center().y).abs() < px(1.0), "{id}");
        }
        t.click("set-sleep-inc");
        t.click("set-archive-dec");
        t.until("both", |t| t.app(|app, _| (app.cfg.sleep.after_hours, app.cfg.archive.after_hours) == (4, 12)));
        t.click("set-sleep");
        t.until("it off", |t| t.app(|app, _| !app.cfg.sleep.enabled && app.cfg.archive.enabled));
        t.run(300);
        assert!(!t.sees("set-sleep-inc") && t.sees("set-archive-inc"));
        let saved = std::fs::read_to_string(t.home.join("config/settings.jsonc")).unwrap();
        assert!(saved.contains("\"sleep\""), "{saved}");
    });
}
