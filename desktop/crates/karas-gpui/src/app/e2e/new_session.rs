//! The new session dialog: what it offers, what it remembers, and what it says when nothing starts.

use serde_json::json;

use super::sessions::two_sessions;
use super::*;

fn with_box(core: &FakeCore) {
    two_sessions(core);
    core.add_far_session("omp", "gamma");
}

fn open(t: &mut E2e) {
    t.keys("cmd-n");
    t.bounds("new-chat-card");
    t.run(400);
}

fn starts(t: &E2e) -> usize {
    t.core.calls("terminal.run").len()
}

/// The computer, the folder and the agent that Enter would start.
fn chosen(t: &mut E2e) -> (String, String, String) {
    t.app(|app, _| {
        let state = &app.new_session;
        (state.place.id().to_string(), state.folder.clone(), app.new_session_agent())
    })
}

#[test]
fn what_was_started_last_is_what_enter_starts_again() {
    e2e(with_box, |t| {
        let before = starts(t);
        open(t);
        t.click("new-on-box");
        let gamma = t.home.join("box/gamma").to_string_lossy().into_owned();
        t.until("its folder", |t| chosen(t).1 == gamma);
        t.click("new-ag-claude");
        t.until("the session", |t| t.is_open("box/t4"));
        t.until("the dialog to go", |t| !t.sees("new-chat-card"));
        let run = t.core.calls("terminal.run").pop().unwrap();
        assert_eq!((&run["on"], &run["cwd"], &run["argv"][0]), (&json!("box"), &json!(gamma), &json!("claude")));

        t.open_session("t1");
        open(t);
        assert_eq!(chosen(t), ("box".into(), gamma.clone(), "claude".into()));
        t.keys("enter");
        t.until("another like it", |t| starts(t) == before + 2 && t.is_open("box/t5"));
        // One that can't be used now gives way to this computer, and is still there to choose.
        t.until("the dialog to go", |t| !t.sees("new-chat-card"));
        t.core.cut_box(3, "unreachable");
        t.app(|app, cx| app.watch_machines(cx));
        t.until("it to be cut off", |t| t.app(|app, _| app.remote.machines.iter().any(|m| m.off().is_some())));
        open(t);
        assert_eq!(chosen(t).0, "here");
        t.bounds("new-on-box");
    });
}

#[test]
fn a_folder_in_the_home_is_found_even_if_enter_comes_at_once() {
    e2e(two_sessions, |t| {
        let before = starts(t);
        open(t);
        let home = karas_core::herdr::computer::folder_here("~").unwrap();
        // Nothing has looked for it by the time it is started.
        t.window.update(&mut t.cx, |app, window, cx| {
            app.new_session.folder = "~".into();
            app.act_on_new_session(crate::app::launch::NewAct::Start("omp".into()), window, cx);
        }).unwrap();
        t.until("the session", |t| starts(t) == before + 1);
        assert_eq!(t.core.calls("terminal.run").pop().unwrap()["cwd"], json!(home));
    });
}

#[test]
fn an_agent_that_isnt_installed_there_is_shown_and_never_started() {
    e2e(with_box, |t| {
        let before = starts(t);
        open(t);
        t.click("new-on-box");
        let codex = |t: &mut E2e| t.app(|app, _| {
            app.new_session_agents().into_iter().enumerate().find(|(_, row)| row.agent == "codex").unwrap()
        });
        t.until("what is installed there", |t| !codex(t).1.installed);
        t.run(300);
        t.shot("missing");
        let number = ["1", "2", "3", "4", "5"][codex(t).0];
        t.keys(number);
        t.click("new-ag-codex");
        t.run(600);
        assert!(starts(t) == before && t.sees("new-chat-card"));
        // The keys pass over it.
        t.keys("down down down");
        assert_ne!(chosen(t).2, "codex");
        // What can't be found out is no reason to keep anything from being started.
        t.core.fail_next("machine.exec", "no answer");
        t.click("new-on-here");
        t.click("new-on-box");
        t.run(600);
        assert!(codex(t).1.installed);
    });
}

#[test]
fn a_session_that_didnt_start_says_why_in_the_dialog_and_can_be_tried_again() {
    e2e(two_sessions, |t| {
        let before = starts(t);
        open(t);
        t.core.fail_next("terminal.run", "no room left on the disk");
        t.keys("enter");
        t.until("why", |t| t.sees("new-failed"));
        let why = t.app(|app, _| app.new_session.failed.clone().unwrap().text);
        assert!(why.contains("o room left on the disk"), "{why}");
        t.run(300);
        t.shot("failed");
        assert!(t.sees("new-chat-card") && !t.sees("notice-over"));
        t.click("new-retry");
        t.until("the session", |t| t.is_open("t3"));
        t.until("the dialog to go", |t| !t.sees("new-chat-card"));
        assert_eq!(starts(t), before + 2);
    });
}

#[test]
fn a_computer_that_cant_be_used_says_what_it_needs() {
    e2e(two_sessions, |t| {
        t.core.set_machine("win", &json!({ "state": "needs_login", "since_ms": 1 }));
        t.app(|app, cx| app.watch_machines(cx));
        t.until("it", |t| t.app(|app, _| app.remote.machines.iter().any(|m| m.off().is_some())));
        open(t);
        t.keys("tab");
        t.until("what it needs", |t| t.sees("new-fix"));
        t.run(500);
        assert!(!t.sees("new-ag-omp"), "nothing could be started there");
        t.shot("login");
        t.keys("1");
        assert_eq!(starts(t), 0);
        // Without herdr-core's own program nothing could ask, and that is said.
        t.keys("enter");
        t.until("what is missing", |t| t.sees("notice-over"));
        let program = t.home.join("bin/herdr-core");
        std::fs::write(&program, "#!/bin/sh\necho hc 1.0\n").unwrap();
        std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        t.keys("enter");
        t.until("where it asks for the password", |t| starts(t) == 1);
        let asked = t.core.calls("terminal.run").pop().unwrap()["argv"].clone();
        assert!(asked.as_array().unwrap().ends_with(&[json!("machine"), json!("login"), json!("win")]), "{asked}");
    });
}

#[test]
fn a_folder_that_isnt_there_is_said_and_another_one_offered() {
    e2e(with_box, |t| {
        let before = starts(t);
        open(t);
        t.click("new-on-box");
        t.run(400);
        t.click("new-ws");
        t.run(300);
        t.shot("folders");
        t.click("new-other");
        t.run(200);
        t.keys("cmd-a");
        t.type_text("~/nowhere");
        t.keys("enter");
        t.until("that it isn't there", |t| t.sees("new-missing"));
        t.run(300);
        t.shot("nowhere");
        t.keys("1");
        assert_eq!(starts(t), before);
        t.keys("enter");
        t.until("one that is", |t| !t.sees("new-missing"));
        assert!(chosen(t).1.ends_with("/box/gamma"));
        // Typed with the home's sign, it is the folder there.
        t.keys("space");
        t.click("new-other");
        t.keys("cmd-a");
        t.type_text("~/gamma");
        t.keys("enter");
        t.until("its whole path", |t| chosen(t).1.ends_with("/box/gamma"));
        t.keys("escape");
        t.until("the dialog to go", |t| !t.sees("new-chat-card"));
    });
}
