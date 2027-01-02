use karas_core::bots::workspace::{KarasBot, KarasProfileSession, update_workspace};
use karas_core::sessions::outbox::Queued;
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
        t.app(|app, cx| app.resume_queue(cx));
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

// As Codex 0.155.1 shows it, which never reports a state.
const APPROVAL: &str = "• Running touch a\n\n\n  Would you like to run the following command?\n\n  \
    $ touch a\n\n› 1. Yes, proceed (y)\n  2. No, and tell Codex what to do differently (esc)\n\n  \
    Press enter to confirm or esc to cancel";
const TALK: &str = "• Would you like to:\n\n  1. Keep it\n  2. Drop it\n\n  Press enter to confirm or esc \
    to cancel, it says.\n\n\n› Ask Codex to do anything\n\n  gpt-6-astra default · ~/work";

#[test]
fn a_session_that_reports_nothing_shows_its_question_and_messages_wait() {
    let silent = |core: &FakeCore| {
        let address = core.add_session("codex", "work");
        core.set(&address, "status", json!(null));
    };
    e2e(silent, |t| {
        t.open_session("t1");
        t.core.set("t1", "screen", json!(APPROVAL));
        t.core.set("t1", "title", json!("[ ! ] Action Required | work"));
        t.bounds("prompt-opt-1");
        t.until("it to need the user", |t| t.sees("sb-need-hc:t1"));
        t.send("hello");
        t.run(1200);
        assert!(sent(t).is_empty(), "it would have approved the command");
        assert_eq!(queued(t), 1);
        t.shot("asks");
        t.click("prompt-opt-1");
        t.until("the answer", |t| t.core.calls("terminal.keys").len() == 1);
        assert_eq!(t.core.calls("terminal.keys")[0]["keys"], json!(["2"]));
        t.core.set("t1", "screen", json!(TALK));
        t.core.set("t1", "title", json!("work"));
        t.until("the message", |t| sent(t) == ["hello"]);
        assert_eq!(queued(t), 0);
    });
}

#[test]
fn a_message_never_answers_a_question_only_the_screen_shows() {
    let silent = |core: &FakeCore| {
        for agent in ["codex", "omp"] {
            let address = core.add_session(agent, "work");
            core.set(&address, "status", json!(null));
            core.set(&address, "screen", json!(APPROVAL));
        }
    };
    e2e(silent, |t| {
        t.open_session("t1");
        t.send("hello");
        t.until("it to come back", |t| written(t) == "hello");
        let banner = t.app(|app, _| app.said()).unwrap_or_default();
        assert!(banner.contains("waiting for your approval"), "{banner:?}");
        t.bounds("prompt-opt-1");
        t.shot("back");

        // Nor does one that waited and goes by itself. It is first in line again.
        t.app(|app, _| app.outbox.post("t1", Queued::new("later".into(), Vec::new())).unwrap());
        t.until("it to be held", |t| t.sees("queue-resume") && queued(t) == 1);
        assert!(sent(t).is_empty());
        // What an agent says about a question is none.
        t.core.set("t1", "screen", json!(TALK));
        t.click("queue-resume");
        t.until("it to go", |t| sent(t) == ["later"]);

        // omp has pictures pasted before the message.
        t.open_session("t2");
        let file = t.home.join("shot.png");
        std::fs::write(&file, "picture").unwrap();
        t.app(|app, cx| app.attach_files(vec![file], cx));
        t.until("the file", |t| t.all("att-chip-").len() == 1);
        t.send("look");
        t.until("both to come back", |t| written(t) == "look" && t.all("att-chip-").len() == 1);
        assert_eq!((t.core.pasted("t2"), sent(t).len()), (String::new(), 1));
        assert!(t.core.calls("terminal.keys").is_empty());
    });
}

/// Two sessions that ask something and report nothing.
fn two_silent_questions(core: &FakeCore) {
    for _ in 0..2 {
        let address = core.add_session("codex", "work");
        core.set(&address, "status", json!(null));
        core.set(&address, "screen", json!(APPROVAL));
    }
}

/// Sends the first of them a message, which comes upon its question.
fn come_upon_the_question(t: &mut E2e) {
    t.open_session("t1");
    t.send("hello");
    t.until("it to come back", |t| written(t) == "hello");
}

/// Has the app look at its sessions `times` times, and shows what came of it.
fn look(t: &mut E2e, times: usize) {
    for _ in 0..times {
        let title = uuid::Uuid::new_v4().to_string();
        t.core.set("t2", "title", json!(title));
        t.until("a look at the sessions", |t| {
            t.app(|app, _| app.sessions.snapshot().panes.iter().any(|p| p.title == title))
        });
    }
    t.run(400);
}

#[test]
fn a_question_only_the_screen_shows_stays_until_it_is_answered() {
    e2e(two_silent_questions, |t| {
        come_upon_the_question(t);
        for _ in 0..3 {
            look(t, 1);
            assert!(t.sees("prompt-opt-1"), "it still asks");
        }
        t.shot("stays");
        t.click("prompt-opt-1");
        t.until("the answer", |t| t.core.calls("terminal.keys").len() == 1);
        assert_eq!(t.core.calls("terminal.keys")[0]["keys"], json!(["2"]));
        // It asks the next thing.
        t.core.set("t1", "screen", json!(APPROVAL.replace("touch a", "touch b")));
        t.until("the next question", |t| {
            let asked = t.app(|app, _| app.asked().map(|a| format!("{:?}", a.prompt)));
            asked.is_some_and(|asked| asked.contains("touch b"))
        });
        t.click("prompt-opt-0");
        t.until("the other answer", |t| t.core.calls("terminal.keys").len() == 2);
        // What it says about a question is none.
        t.core.set("t1", "screen", json!(TALK));
        t.until("it to go", |t| !t.sees("prompt-opt-1"));
        look(t, 2);
        assert!(!t.sees("prompt-opt-1"));
    });
}

#[test]
fn a_question_only_the_screen_shows_goes_with_it_and_with_its_session() {
    e2e(two_silent_questions, |t| {
        come_upon_the_question(t);
        t.bounds("prompt-opt-1");
        // One look that fails says nothing.
        t.core.fail_next("terminal.read", "busy");
        let reads = t.core.reads("t1");
        t.until("the look", |t| t.core.reads("t1") > reads);
        t.run(300);
        assert!(t.sees("prompt-opt-1"), "it still asks");

        // The other session asks something, too, but nobody has tried to tell it anything.
        t.open_session("t2");
        assert!(!t.sees("prompt-opt-1"));
        let reads = t.core.reads("t1");
        look(t, 3);
        assert!(!t.sees("prompt-opt-1"));
        assert_eq!((t.core.reads("t1"), t.core.reads("t2")), (reads, 0), "read for nothing");

        t.open_session("t1");
        t.bounds("prompt-opt-1");
        // Someone answers in the terminal.
        t.core.set("t1", "screen", json!(TALK));
        t.until("it to go", |t| !t.sees("prompt-opt-1"));
        let reads = t.core.reads("t1");
        look(t, 3);
        assert_eq!(t.core.reads("t1"), reads, "read for nothing");
        t.click("cmp-send-btn");
        t.until("the message", |t| sent(t) == ["hello"]);
    });
}

#[test]
fn a_question_that_a_waiting_message_came_upon_stays_as_well() {
    e2e(two_silent_questions, |t| {
        t.open_session("t1");
        t.app(|app, _| app.outbox.post("t1", Queued::new("later".into(), Vec::new())).unwrap());
        t.until("it to be held", |t| t.sees("queue-resume") && queued(t) == 1);
        t.bounds("prompt-opt-1");
        look(t, 3);
        assert!(t.sees("prompt-opt-1"), "it still asks");
        assert!(sent(t).is_empty());
        t.click("prompt-opt-1");
        t.until("the answer", |t| t.core.calls("terminal.keys").len() == 1);
        t.core.set("t1", "screen", json!(TALK));
        t.until("it to go", |t| !t.sees("prompt-opt-1"));
        t.click("queue-resume");
        t.until("the message", |t| sent(t) == ["later"]);
    });
}

#[test]
fn a_look_that_began_before_a_question_was_found_or_answered_changes_nothing() {
    e2e(two_silent_questions, |t| {
        come_upon_the_question(t);
        t.bounds("prompt-opt-1");
        let stays = t.app(|app, _| {
            app.take_asked(None, None, None);
            app.asked().is_some()
        });
        assert!(stays, "it was found meanwhile");
        let back = t.app(|app, cx| {
            let knew = app.asked.clone();
            app.answer(Answer::Option(1), cx);
            app.take_asked(knew.clone(), knew, None);
            app.asked().is_some()
        });
        assert!(!back, "it was answered meanwhile");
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
        let told = sent[0].strip_prefix(" 'omp' '--resume' 'session_t1' '--append-system-prompt' '");
        let file = told.unwrap().split('\'').next().unwrap();
        assert!(std::fs::read_to_string(file).unwrap().starts_with("Don't rush.\n\n"));
        assert_eq!(sent[1], "rm -rf notes");
        t.until("it to work on it", |t| t.sees("cmp-stop-btn"));
        t.core.reply("t1", "Which ones?");
        t.until_text("Which ones?");
    });
}

#[test]
fn a_message_waits_until_an_agent_that_the_core_started_again_takes_it() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.core.set("t1", "labels", json!({ "karas.session": "omp:id:session_t1" }));
        let script = "exec \"$1\" __resume \"$2\" --first";
        let shell = json!({ "name": "zsh", "argv": ["/bin/zsh", "-lic", script, "/bin/zsh", "/hc", "/r"] });
        t.core.set("t1", "status", serde_json::Value::Null);
        t.core.set("t1", "agent", json!("zsh"));
        t.core.set("t1", "argv", json!(["/bin/zsh", "-l"]));
        t.core.set("t1", "foreground", shell);
        // From another thread, as the test stands still while the message waits.
        let core = t.core.clone();
        let too_early = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            core.set("t1", "foreground", json!({ "name": "omp" }));
            std::thread::sleep(Duration::from_millis(700));
            let too_early = core.calls("terminal.send");
            core.set("t1", "status", json!({ "state": "idle" }));
            too_early
        });
        t.send("Go on.");
        t.until("it to work on it", |t| t.core.terminal("t1")["status"]["state"] == "working");
        assert_eq!(too_early.join().unwrap(), Vec::<serde_json::Value>::new());
        assert_eq!(sent(t), ["Go on."]);
    });
}

#[test]
fn an_omp_that_never_says_what_it_does_gets_messages_unless_it_asks() {
    e2e(two_sessions, |t| {
        t.core.never_reports("t1");
        t.core.set("t1", "screen", json!(APPROVAL));
        t.open_session("t1");
        t.send("hello");
        t.until("it to come back", |t| written(t) == "hello");
        let banner = t.app(|app, _| app.said()).unwrap_or_default();
        assert!(banner.contains("waiting for your approval"), "{banner:?}");
        assert!(sent(t).is_empty(), "it would have approved the command");

        t.core.set("t1", "screen", json!(TALK));
        t.keys("enter");
        t.until("it to go", |t| sent(t) == ["hello"]);
        t.until_text("hello");
        t.run(1000);
        assert_eq!(written(t), "");

        // One that only starts may ask something, too, such as whether it trusts the folder.
        t.core.set("t2", "status", json!(null));
        t.core.set("t2", "screen", json!(APPROVAL));
        t.open_session("t2");
        t.send("and you?");
        t.until("it to come back", |t| written(t) == "and you?");
        let banner = t.app(|app, _| app.said()).unwrap_or_default();
        assert!(banner.contains("waiting for your approval"), "{banner:?}");
        assert_eq!(sent(t), ["hello"]);
    });
}

#[test]
fn a_silent_agent_is_not_said_to_have_missed_a_message() {
    let after_another = |core: &FakeCore| {
        let address = core.add_session("codex", "work");
        core.set(&address, "status", json!(null));
        core.set(&address, "reported", json!(true));
        core.set(&address, "screen", json!(TALK));
    };
    e2e(after_another, |t| {
        t.open_session("t1");
        t.send("hello");
        t.until("it to go", |t| sent(t) == ["hello"]);
        // For longer than one that does tell is watched.
        t.run(6500);
        assert_eq!((written(t).as_str(), sent(t).len()), ("", 1));
        assert_eq!(t.app(|app, _| app.said()), None);
    });
}

#[test]
fn a_message_that_stays_in_the_input_of_the_agent_is_not_shown_as_sent() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        // It says this, and asks nothing.
        t.core.set("t1", "screen", json!(QUESTION));
        t.core.ignore_next_message();
        t.send("Paint the fence.");
        t.until("it to come back", |t| written(t) == "Paint the fence.");
        let said = t.app(|app, _| app.said().unwrap());
        assert!(said.ends_with("the agent didn't respond"), "{said}");
        assert!(!t.sees("cmp-stop-btn"));
        assert!(!t.sees("prompt-opt-1"), "taken for a question");
        t.shot("back");
        assert_eq!(sent(t).len(), 1, "it was sent again");
    });
}

#[test]
fn a_message_an_agent_takes_late_is_shown_all_the_while_and_once() {
    let shown = |t: &E2e| t.text().matches("Paint the fence.").count();
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        t.core.take_late();
        for n in 1..=2 {
            t.send("Paint the fence.");
            t.until("it to wait", |t| queued(t) == 1);
            let id = t.app(|app, _| app.outbox.view("t1").waiting[0].id.clone());
            t.app(|app, cx| app.send_queued_now(&id, cx));
            t.until("it to go", |t| sent(t).len() == n && queued(t) == 0);
            t.core.say("t1", &format!("Board {n} is done."));
            t.until_text(&format!("Board {n} is done."));
            assert_eq!(shown(t), n);
        }
        // Nor is it gone after a look elsewhere.
        t.open_session("t2");
        t.run(300);
        assert_eq!(shown(t), 0);
        t.open_session("t1");
        t.until_text("Board 2 is done.");
        assert_eq!(shown(t), 2);
        t.shot("waits");
        t.core.take_late();
        t.core.say("t1", "Which color?");
        t.until_text("Which color?");
        assert_eq!(shown(t), 2);
    });
}
