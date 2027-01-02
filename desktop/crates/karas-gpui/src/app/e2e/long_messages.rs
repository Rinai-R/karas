//! Messages that omp wouldn't take in one piece, that stay in an input, and that are stopped on their way.
use serde_json::json;

use super::*;
use crate::chat::live_line::Way;

fn done(core: &FakeCore) {
    for text in ["The first.", "The second."] {
        let address = core.add_session("omp", "work");
        core.reply(&address, text);
        core.set(&address, "turn", json!(1));
    }
}

fn sent(t: &E2e) -> Vec<String> {
    let calls = t.core.calls("terminal.send");
    calls.iter().map(|c| c["text"].as_str().unwrap().to_string()).collect()
}

fn written(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn said(t: &mut E2e) -> String {
    t.app(|app, _| app.said()).unwrap_or_default()
}

fn lines(n: usize) -> String {
    (1..=n).map(|n| format!("line {n} 第{n}行 of it")).collect::<Vec<_>>().join("\n")
}

/// As from the clipboard, which takes less time than typing.
fn send(t: &mut E2e, text: &str) {
    t.app(|app, cx| app.composer_input.update(cx, |input, cx| input.set_text(text, cx)));
    t.click("composer-input");
    t.keys("enter");
}

#[track_caller]
fn is(t: &mut E2e, way: Way) {
    t.until(&format!("{way:?}"), |t| t.app(|app, _| app.way()) == Some(way) && t.sees("chat-working-label"));
    assert!(t.sees("cmp-stop-btn"), "it can't be stopped");
}

/// What a message to the open session becomes, and that nothing else is left anywhere.
#[track_caller]
fn arrives(t: &mut E2e, text: &str) {
    let before = sent(t).len();
    send(t, text);
    t.until("it to go", |t| sent(t).len() > before);
    assert!(sent(t)[before] == text, "{:?}", &sent(t)[before].chars().take(200).collect::<String>());
    t.until("it to work", |t| t.core.terminal("t1")["status"]["state"] == "working");
    assert_eq!((t.core.in_input("t1"), written(t)), Default::default());
    t.core.reply("t1", "Yes.");
    t.until("it to be done", |t| !t.sees("cmp-stop-btn"));
    assert_eq!(said(t), "");
}

#[test]
fn a_long_message_arrives_at_once_and_as_it_was_written() {
    e2e(done, |t| {
        t.open_session("t1");
        for n in [10, 11, 99, 100, 101, 2001] {
            arrives(t, &lines(n));
        }
        arrives(t, "一整行 in one line 👩‍👩‍👧‍👦 ".repeat(600).trim());
        arrives(t, &"没有空格的长行，".repeat(600));
        // omp would run these, and take the pictures for attachments.
        arrives(t, &format!("![a picture](a.png)\n{}", lines(120)));
        arrives(t, &format!("$ cargo test\n{}", lines(120)));
        arrives(t, &format!("These:\n{}", vec!["/tmp/a.png"; 150].join("\n")));
    });
}

#[test]
fn a_long_message_takes_its_files_along() {
    e2e(done, |t| {
        t.core.keep_files();
        t.open_session("t1");
        let (notes, picture) = (t.home.join("notes.txt"), t.home.join("a.png"));
        std::fs::write(&notes, "text").unwrap();
        image::RgbaImage::new(40, 40).save(&picture).unwrap();
        t.app(|app, cx| app.attach_files(vec![notes, picture], cx));
        t.until("the files", |t| t.all("att-chip-").len() == 2);
        send(t, &lines(300));
        t.until("it to go", |t| sent(t).len() == 1);
        let text = sent(t).remove(0);
        assert!(text.starts_with('@') && text.ends_with(&format!("\n{}", lines(300))), "{}", &text[..200]);
        assert!(text.lines().next().unwrap().contains("notes"));
        t.until("the picture", |t| !t.all("usr-img-").is_empty());
        assert_eq!(t.core.in_input("t1"), "");
    });
}

#[test]
fn a_long_message_waits_for_a_busy_agent_and_then_goes_whole() {
    e2e(done, |t| {
        t.open_session("t1");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        for n in [250, 150] {
            send(t, &lines(n));
        }
        t.until("both to wait", |t| t.all("queued-prompt-").len() == 2);
        assert!(t.core.in_input("t1").is_empty() && sent(t).is_empty());
        t.core.reply("t1", "Done.");
        t.until("the first", |t| sent(t) == [lines(250)]);
        t.core.reply("t1", "That too.");
        t.until("the second", |t| sent(t) == [lines(250), lines(150)]);
    });
}

#[test]
fn what_an_agent_does_not_take_is_never_sent_with_the_next_message() {
    e2e(done, |t| {
        t.open_session("t1");
        for text in [lines(300), "Short.".into()] {
            t.core.ignore_next_message();
            let before = sent(t).len();
            send(t, &text);
            t.until("it to come back", |t| written(t) == text);
            let said = said(t);
            assert!(said.ends_with("the agent didn't respond"), "{said}");
            assert_eq!(t.core.in_input("t1"), "");
            assert!(t.core.terminal("t1")["labels"]["karas.left"].as_str().unwrap_or_default().is_empty());
            // It goes by itself when it is sent again.
            t.click("composer-input");
            t.keys("enter");
            t.until("it to go", |t| sent(t).len() == before + 2);
            assert!(sent(t)[before + 1] == text);
            t.core.reply("t1", "Yes.");
            t.until("it to be done", |t| !t.sees("cmp-stop-btn"));
        }
    });
}

#[test]
fn nothing_is_sent_as_long_as_the_last_message_stays_in_the_input() {
    e2e(done, |t| {
        t.open_session("t1");
        t.core.keep_input();
        t.core.ignore_next_message();
        send(t, &lines(300));
        t.until("it to come back", |t| written(t) == lines(300));
        assert!(said(t).contains("still be in the input"), "{}", said(t));

        for _ in 0..2 {
            send(t, "Something else.");
            t.run(300);
            t.until("it to come back", |t| written(t) == "Something else.");
            assert!(said(t).contains("is still in the input"), "{}", said(t));
        }
        assert_eq!(sent(t).len(), 1);
        t.shot("blocked");

        t.core.empty_input("t1");
        t.keys("enter");
        t.until("it to go", |t| sent(t).len() == 2);
        assert_eq!(sent(t)[1], "Something else.");
    });
}

#[test]
fn what_someone_writes_in_the_terminal_is_neither_cleared_nor_sent_along() {
    e2e(done, |t| {
        t.open_session("t1");
        t.core.leave_in_input("t1", "half a thought");
        send(t, &lines(300));
        is(t, Way::Sending);
        t.run(1500);
        assert!(sent(t).is_empty() && t.core.in_input("t1") == "half a thought");
        t.click("cmp-stop-btn");
        t.until("it to come back", |t| written(t) == lines(300));

        // The core itself puts a short one behind it in the end. If that stays there, all of it does.
        t.core.ignore_next_message();
        send(t, "And this.");
        t.until("it to come back", |t| written(t) == "And this.");
        assert_eq!(t.core.in_input("t1"), "half a thoughtAnd this.");
        assert!(t.core.calls("terminal.keys").is_empty());
    });
}

#[test]
fn a_message_that_is_stopped_on_its_way_comes_back_and_never_goes_by_itself() {
    e2e(done, |t| {
        t.open_session("t1");
        for text in [lines(300), "Short.".into()] {
            t.core.hold(Some("terminal.send"));
            send(t, &text);
            is(t, Way::Sending);
            t.run(300);
            t.shot("sending");
            t.click("cmp-stop-btn");
            t.until("it to come back", |t| written(t) == text);
            t.core.hold(None);
            t.run(2500);
            assert!(sent(t).is_empty(), "it went later");
            assert_eq!(t.core.in_input("t1"), "");
            assert!(!t.sees("cmp-stop-btn") && !t.sees("chat-working-line"));
            assert!(t.all("queued-prompt-").is_empty() && written(t) == text);
        }
        t.shot("back");
        // It was only stopped once.
        t.click("composer-input");
        t.keys("enter");
        t.until("it to go", |t| sent(t) == ["Short."]);
    });
}

#[test]
fn a_queued_message_that_is_stopped_on_its_way_comes_back_too() {
    e2e(done, |t| {
        t.open_session("t1");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        send(t, "First.");
        send(t, "Second.");
        t.until("both to wait", |t| t.all("queued-prompt-").len() == 2);
        t.core.hold(Some("terminal.send"));
        t.core.reply("t1", "Done.");
        is(t, Way::Sending);
        t.click("cmp-stop-btn");
        t.until("it to come back", |t| written(t) == "First.");
        t.core.hold(None);
        t.run(2000);
        // The other waits until someone says so.
        assert!(sent(t).is_empty());
        assert_eq!(t.all("queued-prompt-").len(), 1);
    });
}

#[test]
fn a_stop_right_after_a_message_stops_the_agent_once_it_works() {
    e2e(done, |t| {
        t.open_session("t1");
        t.core.take_late();
        send(t, "Paint the fence.");
        t.until("it to go", |t| sent(t).len() == 1);
        is(t, Way::Arrived);
        t.click("cmp-stop-btn");
        is(t, Way::Stopping);
        assert!(t.core.calls("terminal.interrupt").is_empty());
        t.core.take_late();
        t.until("it to be stopped", |t| t.core.calls("terminal.interrupt").len() == 1);
        t.until("it to rest", |t| !t.sees("cmp-stop-btn"));
        assert_eq!(written(t), "");
    });
}

#[test]
fn a_bot_that_only_starts_is_stopped_once_it_works() {
    e2e(done, |t| {
        let bot = super::sessions::add_bot(t);
        t.click(&format!("sb-bot-{bot}"));
        t.core.take_late();
        send(t, "Tell me about rain.");
        t.until("its session", |t| t.is_open("t3"));
        is(t, Way::Sending);
        t.click("cmp-stop-btn");
        is(t, Way::Stopping);
        assert!(t.core.calls("terminal.interrupt").is_empty());
        t.core.take_late();
        t.until("it to be stopped", |t| t.core.calls("terminal.interrupt").len() == 1);
        t.until("it to rest", |t| !t.sees("cmp-stop-btn"));
    });
}

/// A core that restarts has often pasted a message without the Enter. Nobody tells it then.
#[test]
fn a_core_that_restarts_while_it_sends_neither_leaves_a_message_behind_nor_gets_it_twice() {
    e2e(done, |t| {
        t.open_session("t1");
        for text in [lines(300), "Short.".into()] {
            t.core.restart_after_paste(false);
            send(t, &text);
            t.until("it to come back", |t| written(t) == text);
            assert!(said(t).ends_with("the agent didn't respond"), "{}", said(t));
            assert_eq!(t.core.in_input("t1"), "");
            t.click("composer-input");
            arrives(t, &text);
        }
        // This one went, and only the answer didn't come.
        let before = sent(t).len();
        t.core.restart_after_paste(true);
        send(t, "Once.");
        t.until("it to work", |t| t.core.terminal("t1")["status"]["state"] == "working");
        t.run(3500);
        assert_eq!((written(t), said(t), sent(t).len()), (String::new(), String::new(), before + 1));
    });
}

/// Nor is it lost if it can't be taken out.
#[test]
fn what_a_restart_left_in_an_input_that_does_not_clear_holds_the_next_message_back() {
    e2e(done, |t| {
        t.open_session("t1");
        t.core.keep_input();
        t.core.restart_after_paste(false);
        send(t, &lines(300));
        t.until("it to come back", |t| written(t) == lines(300));
        send(t, "Next.");
        t.until("it to come back", |t| written(t) == "Next.");
        assert!(said(t).contains("is still in the input") && sent(t).is_empty(), "{}", said(t));
    });
}

/// Where the input of other agents is isn't known for sure, so nothing is cleared there.
#[test]
fn what_another_agent_leaves_in_its_input_holds_the_next_message_back() {
    let claude = |core: &FakeCore| {
        let address = core.add_session("claude", "work");
        core.set(&address, "turn", json!(1));
    };
    e2e(claude, |t| {
        t.open_session("t1");
        t.core.set("t1", "screen", json!("● Hello.\n\n─────\n❯ Go on.\n─────\n  ? for shortcuts"));
        t.core.ignore_next_message();
        send(t, "Go on.");
        t.until("it to come back", |t| written(t) == "Go on.");
        assert!(said(t).contains("still be in the input"), "{}", said(t));
        send(t, "Next.");
        t.until("it to be held back", |t| said(t).contains("is still in the input"));
        t.until("it to come back", |t| written(t) == "Next.");
        assert_eq!(sent(t).len(), 1);
        assert!(t.core.calls("terminal.keys").is_empty());

        // Someone cleared it. That the conversation says the same is no reason to wait.
        let talk = (1..=9).map(|n| format!("● Point {n}.\n")).collect::<String>();
        t.core.set("t1", "screen", json!(format!("❯ Go on.\n{talk}\n─────\n❯\n─────\n  ? for shortcuts")));
        t.core.empty_input("t1");
        t.click("composer-input");
        t.keys("enter");
        t.until("it to go", |t| sent(t).len() == 2);
        assert_eq!(sent(t)[1], "Next.");
    });
}
