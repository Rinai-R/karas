use karas_core::workspace::{KarasBot, KarasProfileSession, update_workspace};
use serde_json::json;

use super::*;
use crate::app::sends::Answer;

const QUESTION: &str = "Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel";

fn two_sessions(core: &FakeCore) {
    for text in ["The first.", "The second."] {
        let address = core.add_session("omp", "work");
        core.reply(&address, text);
    }
}

fn asks(t: &E2e, screen: &str) {
    t.core.set("t1", "screen", json!(screen));
    t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
}

fn sent(t: &E2e) -> Vec<String> {
    let calls = t.core.calls("terminal.send");
    calls.iter().map(|c| c["text"].as_str().unwrap().to_string()).collect()
}

fn written(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn queued(t: &E2e) -> usize {
    t.all("queued-prompt-").len()
}

#[test]
fn an_answer_only_goes_to_the_session_that_asked_and_to_what_it_asked() {
    e2e(two_sessions, |t| {
        t.open_session("t2");
        t.open_session("t1");
        asks(t, QUESTION);
        t.bounds("prompt-opt-1");
        // The question stays with its session from the first frame on.
        let row = t.row("t2").unwrap();
        t.click(&row);
        assert!(t.is_open("t2") && !t.sees("prompt-opt-1"));
        t.run(1200);
        assert!(!t.sees("prompt-opt-1"));

        // It asks something else by the time of the click.
        t.open_session("t1");
        t.bounds("prompt-opt-1");
        t.core.set("t1", "screen", json!("Delete everything?\n❯ 1. Yes\n  2. No\n\nEsc to cancel"));
        t.app(|app, cx| app.answer(Answer::Option(0), cx));
        t.run(500);
        assert!(t.core.calls("terminal.keys").is_empty(), "answered another question");

        // The cursor is elsewhere by now, which changes the way to the answer.
        let menu = |at: usize| {
            let row = |n: usize, label: &str| format!("{} {label}\n", if n == at { "❯" } else { " " });
            format!("Allow this?\n{}{}{}\nEsc to cancel", row(0, "Allow once"), row(1, "Always"), row(2, "Deny"))
        };
        asks(t, &menu(0));
        t.until("three answers", |t| t.sees("prompt-opt-2"));
        t.core.set("t1", "screen", json!(menu(1)));
        t.app(|app, cx| app.answer(Answer::Option(2), cx));
        t.until("the answer", |t| t.core.calls("terminal.keys").len() == 2);
        let keys = t.core.calls("terminal.keys");
        assert_eq!(keys[0], json!({ "terminal": "t1", "keys": ["down"] }));
        assert_eq!(keys[1]["keys"], json!(["enter"]));
    });
}

#[test]
fn a_message_that_cannot_be_sent_comes_back_where_it_was_written() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        let file = t.home.join("notes.txt");
        std::fs::write(&file, "text").unwrap();
        t.app(|app, cx| app.attach_files(vec![file], cx));
        t.until("the file", |t| t.all("att-chip-").len() == 1);
        t.click("composer-input");
        t.type_text("read this");
        // Something else is written while it is on its way.
        t.core.fail_next("terminal.send", "no room");
        t.app(|app, cx| {
            app.send_composer(cx);
            assert!(app.attachments.is_empty());
            app.composer_input.update(cx, |input, cx| input.set_text("and that", cx));
        });
        t.until("it to come back", |t| written(t) != "and that");
        assert_eq!(written(t), "read this\n\nand that");
        assert_eq!(t.all("att-chip-").len(), 1);
        t.shot("back");

        // Also when another session is open by then, whose own words stay.
        t.core.fail_next("terminal.send", "no room");
        t.app(|app, cx| {
            app.send_composer(cx);
            app.select_pane("hc:t2".to_string(), cx);
            app.composer_input.update(cx, |input, cx| input.set_text("other words", cx));
        });
        t.until("it to go again", |t| sent(t).len() == 2);
        t.run(300);
        assert_eq!(written(t), "other words");
        t.open_session("t1");
        t.run(200);
        assert_eq!(written(t), "read this\n\nand that");
        assert_eq!(t.all("att-chip-").len(), 1);
    });
}

#[test]
fn what_waits_goes_one_at_a_time_and_stays_when_the_session_is_stopped() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        for text in ["one", "two", "three"] {
            t.send(text);
        }
        t.until("all to wait", |t| queued(t) == 3);
        t.click("cmp-stop-btn");
        t.until("it to stop", |t| !t.sees("cmp-stop-btn"));
        t.run(1500);
        assert!(sent(t).is_empty() && queued(t) == 3);
        t.shot("held");

        // The session looks free all the while the first is on its way.
        t.app(|app, cx| {
            app.resume_queue(cx);
            app.send_queued(cx);
        });
        t.until("it to work", |t| t.sees("cmp-stop-btn"));
        t.run(1200);
        assert_eq!(sent(t), ["one"]);
        assert_eq!(queued(t), 2);

        // One that can't be sent waits first in line again, and nothing passes it.
        t.core.fail_next("terminal.send", "no room");
        t.core.reply("t1", "Did one.");
        t.until("it to come back", |t| t.sees("queue-resume") && queued(t) == 2);
        t.run(1200);
        assert_eq!(sent(t), ["one", "two"]);
        t.click("queue-resume");
        t.until("it to go", |t| sent(t).len() == 3);
        t.core.reply("t1", "Did two.");
        t.until("the last", |t| sent(t) == ["one", "two", "two", "three"]);
        assert_eq!(queued(t), 0);
    });
}

#[test]
fn a_message_waits_for_a_question_and_for_a_session_that_does_not_show_it_was_told() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        asks(t, QUESTION);
        t.bounds("prompt-opt-1");
        t.send("later");
        t.run(1200);
        assert!(sent(t).is_empty(), "it would have been the answer");
        assert_eq!(queued(t), 1);
        t.core.set("t1", "status", json!({ "state": "idle" }));
        t.until("it to go", |t| sent(t) == ["later"]);
        t.core.reply("t1", "Good.");
        t.until("it to be done", |t| !t.sees("cmp-stop-btn"));

        // The fake agent does nothing about a command, as a real one may not at first.
        t.run(1200);
        t.app(|app, cx| {
            for text in ["/first", "/second"] {
                app.composer_input.update(cx, |input, cx| input.set_text(text, cx));
                app.send_composer(cx);
            }
        });
        t.run(1200);
        assert_eq!(sent(t).last().unwrap(), "/first");
        t.until("the other", |t| sent(t).last().unwrap() == "/second");
    });
}

#[test]
fn a_bot_that_was_put_to_sleep_wakes_up_for_a_message() {
    let asleep = |core: &FakeCore| {
        two_sessions(core);
        core.put_to_sleep("t1");
        let bot = KarasBot {
            id: "b".into(),
            name: "Bea".into(),
            base_prompt: "Don't rush.".into(),
            ..Default::default()
        };
        update_workspace(|file| {
            file.sessions.push(KarasProfileSession::of_bot("b", &bot.base_prompt, true, "t1"));
            file.bots.push(bot);
            Ok(())
        })
        .unwrap();
    };
    e2e(asleep, |t| {
        t.click("sb-bot-b");
        t.until("its conversation", |t| t.is_open("t1"));
        t.until_text("The first.");
        t.send("rm -rf notes");
        t.until("both", |t| sent(t).len() == 2);
        // The shell is told to start the agent, as the bot it was, and the agent gets the message.
        let sent = sent(t);
        assert!(sent[0].starts_with(" 'omp' '--resume' 'session_t1' '--append-system-prompt' "));
        assert!(sent[0].contains(r"Don'\''t rush."), "{}", sent[0]);
        assert_eq!(sent[1], "rm -rf notes");
        t.core.reply("t1", "Which ones?");
        t.until_text("Which ones?");
    });
}
