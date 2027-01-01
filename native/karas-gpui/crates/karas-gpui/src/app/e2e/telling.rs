//! What the window says of what went wrong: where, for how long, and of which session.

use std::os::unix::fs::PermissionsExt;

use serde_json::json;

use super::terminal::{show_terminal, with_screen};
use super::topics::start_topic;
use super::*;
use crate::app::telling::About;

const LOST: &str = "the connection was lost";
const KEPT: &str = "It keeps its name: herdr-core terminal.label failed (failed): the connection was lost";

fn two_sessions(core: &FakeCore) {
    for (title, text) in [("Bakery", "The first."), ("Garden", "The second.")] {
        let address = core.add_session("omp", "work");
        core.set(&address, "title", json!(title));
        core.reply(&address, text);
    }
}

/// Gives the session in this row another name, which fails.
#[track_caller]
fn fail_to_rename(t: &mut E2e, address: &str) {
    rename(t, address, Some(LOST));
    t.until("its failure", |t| t.sees("notice-error"));
}

#[track_caller]
fn rename(t: &mut E2e, address: &str, failure: Option<&str>) {
    if let Some(failure) = failure {
        t.core.fail_next("terminal.label", failure);
    }
    let row = t.row(address).unwrap();
    t.hover(&row);
    let at = t.bounds(&row).center();
    t.move_to(at, None);
    t.press(MouseButton::Right, 1);
    t.release(MouseButton::Right, 1);
    t.run(200);
    t.click("sb-ctx-rename");
    t.bounds("rename-session-card");
    t.run(300);
    t.keys("cmd-a");
    t.type_text("Morning");
    t.keys("enter");
    t.until("the dialog to go", |t| !t.sees("rename-session-card"));
}

fn said(t: &mut E2e) -> String {
    t.app(|app, _| app.said()).unwrap_or_default()
}

/// Where something is said on screen.
pub(super) fn notices(t: &mut E2e) -> Vec<&'static str> {
    t.frame();
    SAID_AT.into_iter().filter(|place| t.sees(place)).collect()
}

const SAID_AT: [&str; 4] = ["chat-notice", "topic-notice", "hdr-notice", "notice-over"];

/// Clicks a file or a link in the conversation.
#[track_caller]
fn press(t: &mut E2e, text: &str) {
    let at = t.text_bounds(text);
    t.click_at(point(at.left() + px(12.0), at.center().y));
}

#[track_caller]
fn until_said(t: &mut E2e, text: &str) {
    t.until(text, |t| t.sees("notice-error") && said(t) == text);
}

fn open_does(t: &E2e, script: &str) {
    let open = t.home.join("bin/open");
    std::fs::write(&open, script).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_failure_is_said_once_above_a_terminal_and_beside_one() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.run(500);
        let (size, pane) = (t.core.screen_size("t1"), t.bounds("ghostty-terminal-root"));
        fail_to_rename(t, "t1");
        t.run(500);
        t.shot("terminal");
        assert_eq!(said(t), KEPT);
        assert_eq!(notices(t), ["hdr-notice"]);
        let notice = t.bounds("hdr-notice");
        assert!(notice.bottom() <= pane.top(), "{notice:?} covers the terminal at {pane:?}");
        assert!(notice.right() <= t.bounds("hdr-mode-chat").left());
        assert_eq!(t.bounds("ghostty-terminal-root"), pane);
        assert_eq!(t.core.screen_size("t1"), size);

        t.click("hdr-mode-split");
        t.run(900);
        t.shot("split");
        assert_eq!(notices(t), ["chat-notice"]);
        t.click("hdr-mode-chat");
        t.run(900);
        assert_eq!(notices(t), ["chat-notice"]);
        // It can be closed above the terminal as well, and leaves the size alone.
        t.click("hdr-mode-term");
        t.until("it above the terminal", |t| t.sees("hdr-notice"));
        t.run(500);
        t.click("notice-close");
        t.until("it to go", |t| notices(t).is_empty());
        assert_eq!(t.core.screen_size("t1"), size);
    });
}

#[test]
fn a_failure_is_said_where_nothing_can_be_written() {
    e2e(two_sessions, |t| {
        t.open_session("t2");
        t.core.exit("t2", 1);
        t.until("its end", |t| !t.sees("composer-input"));
        fail_to_rename(t, "t1");
        t.run(400);
        t.shot("ended");
        assert!(said(t).starts_with("Bakery · "));
        assert_eq!(notices(t), ["hdr-notice"]);
    });
}

#[test]
fn a_failure_is_said_without_a_session_and_in_an_archived_topic() {
    let fail = |t: &mut E2e| {
        t.app(|app, cx| app.show_error(About::Other, "It failed", &anyhow::anyhow!(LOST), cx));
        t.run(400);
    };
    e2e(|_| {}, |t| {
        fail(t);
        t.shot("welcome");
        assert!(t.sees("notice-error"));
        assert_eq!(notices(t), ["hdr-notice"]);
        t.click("notice-close");
        t.until("it to go", |t| notices(t).is_empty());

        std::fs::create_dir_all(t.home.join("work")).unwrap();
        start_topic(t, "Release plan", &[]);
        fail(t);
        assert_eq!(notices(t), ["topic-notice"]);
        t.click("notice-close");
        if !t.sees("topic-archive") {
            t.click("topic-panel");
        }
        t.click("topic-archive");
        t.until("it to be archived", |t| !t.sees("topic-input"));
        t.run(400);
        fail(t);
        t.shot("archived");
        assert_eq!(notices(t), ["notice-over"]);
    });
}

#[test]
fn a_failure_in_a_dialog_is_said_over_it() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("sb-new-bot-btn");
        t.type_text("Wheat");
        t.run(300);
        // The file can't be written.
        let file = t.home.join("config/workspace.json");
        let _ = std::fs::remove_file(&file);
        std::fs::create_dir_all(&file).unwrap();
        t.click("bot-save-btn");
        t.until("its failure", |t| t.sees("notice-over") && t.sees("notice-error"));
        t.run(400);
        t.shot("dialog");
        let said = said(t);
        assert!(said.starts_with("Not saved: ") && said.contains("directory"), "no reason: {said}");
        assert_eq!(notices(t), ["notice-over"]);
        // The dialog is there with what was written, also after this was closed.
        t.click("notice-close");
        t.until("it to go", |t| notices(t).is_empty());
        assert!(t.sees("bot-save-btn"));
    });
}

#[test]
fn a_failure_stays_in_every_session_until_it_is_closed_or_another_comes() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        fail_to_rename(t, "t1");
        t.run(3500);
        assert!(t.sees("notice-error"), "it went by itself");
        assert_eq!(said(t), KEPT);
        // It may fail when the user has gone to another session, so it is said there, by name.
        t.open_session("t2");
        t.run(400);
        assert!(t.sees("notice-error"));
        assert_eq!(said(t), format!("Bakery · {KEPT}"));
        t.shot("elsewhere");

        // What goes by itself covers it for a moment only.
        t.app(|app, cx| app.flash_banner("Something was copied".to_string(), cx));
        t.run(200);
        assert!(said(t) == "Something was copied" && !t.sees("notice-close"));
        t.run(2200);
        assert!(t.sees("notice-error"), "it was displaced");
        assert!(said(t).starts_with("Bakery · It keeps its name"));

        rename(t, "t2", Some("the disk is full"));
        t.until("the new failure", |t| said(t) == KEPT.replace(LOST, "the disk is full"));
        t.click("notice-close");
        t.until("it to go", |t| notices(t).is_empty());
        t.run(300);
        assert_eq!(said(t), "", "the one before comes back");
    });
}

#[test]
fn a_failure_to_send_is_taken_back_once_it_is_sent() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.core.fail_next("terminal.send", LOST);
        t.core.fail_next("terminal.run", LOST);
        t.send("Bake bread.");
        t.until("its failure", |t| t.sees("notice-error"));
        t.run(2500);
        assert!(said(t).starts_with("Not sent"));
        // Nothing else that works takes it back.
        rename(t, "t2", None);
        t.run(300);
        assert!(t.sees("notice-error"));
        t.click("cmp-send-btn");
        t.until("it to be taken back", |t| notices(t).is_empty());
    });
}

fn with_files(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.reply(&address, "[The plan](plan.pdf)\n\n[the list](list.txt) is here\n\n[line three](real.txt:3) is good\n\n\
                          [the shop](https://a.dev/shop) is open");
}

#[test]
fn what_cant_be_opened_is_said_by_name() {
    e2e(with_files, |t| {
        std::fs::write(t.home.join("work/real.txt"), "1\n2\n3\n").unwrap();
        t.until_text("The plan");
        t.run(300);
        press(t, "The plan");
        until_said(t, "This file can't be found: plan.pdf");
        t.shot("missing");
        press(t, "the list");
        until_said(t, "This file can't be found: list.txt");
        assert!(t.opened().is_empty(), "{:?}", t.opened());

        // A line after the name doesn't make it a file that is missing.
        t.click("notice-close");
        press(t, "line three");
        let real = t.home.join("work/real.txt").to_string_lossy().into_owned();
        t.until("the file", |t| t.opened().contains(&real));
        t.run(300);
        assert_eq!(said(t), "");

        open_does(t, "#!/bin/sh\necho 'No application knows how to open it' >&2\nexit 1\n");
        press(t, "line three");
        until_said(t, "This file can't be opened: real.txt");
        press(t, "the shop");
        until_said(t, "This link can't be opened: https://a.dev/shop");
    });
}

#[test]
fn a_file_of_a_far_session_is_not_said_to_be_missing() {
    let far = |core: &FakeCore| {
        let address = core.add_far_session("omp", "work");
        core.reply(&address, "[The plan](plan.pdf)");
    };
    e2e(far, |t| {
        t.open_session("box/t1");
        t.until_text("The plan");
        t.run(300);
        press(t, "The plan");
        until_said(t, "This file isn't on this computer, and the session is on box: plan.pdf");
        t.shot("far");
    });
}

#[test]
fn a_folder_that_is_gone_is_said() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        std::fs::remove_dir_all(t.home.join("work")).unwrap();
        let row = t.row("t1").unwrap();
        let at = t.bounds(&row).center();
        t.move_to(at, None);
        t.press(MouseButton::Right, 1);
        t.release(MouseButton::Right, 1);
        t.run(200);
        t.click("sb-ctx-reveal");
        until_said(t, "This folder can't be found: work");
    });
}

#[test]
fn the_window_goes_on_while_something_opens() {
    e2e(with_files, |t| {
        std::fs::write(t.home.join("work/plan.pdf"), "").unwrap();
        open_does(t, "#!/bin/sh\nsleep 3\nexit 1\n");
        t.until_text("The plan");
        t.run(300);
        let start = Instant::now();
        press(t, "The plan");
        t.click("hdr-mode-term");
        t.bounds("ghostty-terminal-root");
        assert!(start.elapsed() < Duration::from_millis(2500), "it waited: {:?}", start.elapsed());
        assert_eq!(said(t), "");
        until_said(t, "This file can't be opened: plan.pdf");
    });
}

/// A message waits while the agent works, and then it is to stop.
fn stop_with_one_waiting(t: &mut E2e) {
    t.open_session("t1");
    t.core.set("t1", "status", json!({ "state": "working" }));
    t.bounds("cmp-stop-btn");
    t.send("Bake more.");
    t.bounds("composer-prompt-queue-strip");
    t.click("cmp-stop-btn");
}

fn sent(t: &E2e) -> bool {
    std::fs::read_to_string(t.core.transcript("t1")).unwrap().contains("Bake more.")
}

#[test]
fn a_failed_stop_is_said_and_the_queue_stays_paused() {
    e2e(two_sessions, |t| {
        t.core.fail_next("terminal.interrupt", LOST);
        stop_with_one_waiting(t);
        t.until("its failure", |t| t.sees("notice-error"));
        let said = said(t);
        assert!(said.starts_with("It wasn't stopped, and the queue is paused: ") && said.ends_with(LOST), "{said}");
        t.run(400);
        t.shot("stop");
        assert!(t.sees("queue-resume") && t.sees("cmp-stop-btn"));
        // The agent comes to its end, and what waits still doesn't go.
        t.core.reply("t1", "Done baking.");
        t.until_text("Done baking.");
        t.run(1500);
        assert!(!sent(t), "it went though the queue is paused");
        assert!(t.sees("queue-resume") && t.sees("notice-error"));
        t.click("queue-resume");
        t.until("it to be sent", |t| sent(t));
    });
}

#[test]
fn a_stop_without_an_answer_isnt_called_failed_and_one_that_works_takes_it_back() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        t.core.break_at_next("terminal.interrupt");
        t.click("cmp-stop-btn");
        t.until("its failure", |t| t.sees("notice-error"));
        assert!(said(t).starts_with("It may not have stopped: "), "{}", said(t));
        t.click("cmp-stop-btn");
        t.until("it to be taken back", |t| notices(t).is_empty());
        assert_eq!(t.core.calls("terminal.interrupt").len(), 2);
    });
}

#[test]
fn a_link_of_an_agent_shows_what_could_run_and_opens_the_rest() {
    let said = |core: &FakeCore| {
        let address = core.add_session("omp", "work");
        let links = [
            ("the script", "run"),
            ("with a line", "run:3"),
            ("with an anchor", "run#L3"),
            ("by its address", "file://HOME/work/run"),
            ("by another name", "notes.txt"),
            ("without permission", "a.command"),
            ("an app", "b.app"),
            ("python", "bake.py:2"),
            ("a shell script", "bake.sh"),
            ("words", "words.txt"),
            ("words by address", "file://HOME/work/words.txt#L2"),
            ("sources", "src"),
            ("a page", "https://a.dev/run.command"),
            ("a letter", "mailto:bea@a.dev"),
        ];
        let home = core.terminal(&address)["cwd"].as_str().unwrap().trim_end_matches("/work").to_string();
        let lines = links.map(|(words, to)| format!("[{words}]({})", to.replace("HOME", &home)));
        core.reply(&address, &format!("[an image](setup.dmg)\n\n{}", lines.join("\n\n")));
    };
    e2e(said, |t| {
        let work = t.home.join("work");
        for (name, mode) in [("run", 0o755), ("a.command", 0o644), ("words.txt", 0o644), ("setup.dmg", 0o644), ("bake.py", 0o644), ("bake.sh", 0o755)] {
            std::fs::write(work.join(name), "1\n2\n3\n").unwrap();
            std::fs::set_permissions(work.join(name), std::fs::Permissions::from_mode(mode)).unwrap();
        }
        std::os::unix::fs::symlink(work.join("run"), work.join("notes.txt")).unwrap();
        for folder in ["b.app", "src"] {
            std::fs::create_dir(work.join(folder)).unwrap();
        }
        let at = |name: &str| work.join(name).to_string_lossy().into_owned();
        let shown = |name: &str| format!("-R {}", at(name));
        let edited = |name: &str| format!("-t {}", at(name));
        t.until_text("a letter");
        t.run(300);
        for (words, opened) in [
            ("the script", shown("run")),
            ("with a line", shown("run")),
            ("with an anchor", shown("run")),
            ("by its address", shown("run")),
            ("by another name", shown("notes.txt")),
            ("without permission", shown("a.command")),
            ("an app", shown("b.app")),
            ("python", edited("bake.py")),
            ("a shell script", edited("bake.sh")),
            // A card, as it is the kind of file that has one.
            ("an image", shown("setup.dmg")),
            ("words", at("words.txt")),
            ("words by address", at("words.txt")),
            ("sources", at("src")),
            ("a page", "https://a.dev/run.command".to_string()),
            ("a letter", "mailto:bea@a.dev".to_string()),
        ] {
            let count = t.opened().len();
            press(t, words);
            t.until(words, |t| t.opened().len() > count);
            assert_eq!(t.opened().pop().unwrap(), opened, "{words}");
        }
        assert_eq!(t.opened().len(), 15);
        assert!(!t.sees("notice-error"));
        open_does(t, "#!/bin/sh\nexit 1\n");
        press(t, "python");
        until_said(t, "This file can't be opened: bake.py");
    });
}
