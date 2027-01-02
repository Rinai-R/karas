//! Triggers that tell the main session of a bot, rather than start a new one each time.

use std::fs;

use karas_core::bots::workspace::{KarasBot, KarasProfileSession, load_workspace, update_workspace};
use serde_json::{Value, json};

use super::triggers::{config, emit, emit_or_code, runs};
use super::*;

/// 小安, whose main session is `t1` if she `has_one`, and a trigger that tells it.
fn brief(core: &FakeCore, has_one: bool) {
    if has_one {
        let address = core.add_session("omp", "work");
        core.reply(&address, "早上好。");
    }
    update_workspace(|file| {
        file.bots.push(KarasBot { id: "ann".into(), name: "小安".into(), base_prompt: "说中文。".into(), ..Default::default() });
        if has_one {
            file.sessions.push(KarasProfileSession::of_bot("ann", "", true, "t1"));
        }
        Ok(())
    })
    .unwrap();
    let trigger = json!({ "name": "每日简报", "bot": "小安", "prompt": "整理成五条。", "main": true });
    fs::write(config("settings.jsonc"), json!({ "language": "zh", "triggers": [trigger] }).to_string()).unwrap();
}

fn at_rest(core: &FakeCore) {
    brief(core, true);
}

fn sent(t: &E2e) -> Vec<String> {
    let text = |call: Value| call["text"].as_str().unwrap().to_string();
    t.core.calls("terminal.send").into_iter().map(text).collect()
}

/// How many events wait in files.
fn waiting() -> usize {
    fs::read_dir(config("trigger-inbox")).map_or(0, |files| files.count())
}

fn queued(t: &mut E2e, session: &str) -> Vec<(String, bool)> {
    let view = t.app(|app, _| app.outbox.view(session));
    view.waiting.into_iter().map(|q| (q.extra.map_or(q.text, |extra| extra.title), q.unsure)).collect()
}

/// A script waits for a while if Karas can't do it at once.
fn emit_meanwhile(t: &mut E2e) -> std::thread::JoinHandle<Result<String, String>> {
    // By then Karas looks for what comes.
    t.run(1000);
    std::thread::spawn(|| emit(&["每日简报", "三篇论文"]))
}

fn homes() -> Vec<String> {
    load_workspace().unwrap().0.homes_of("ann").into_iter().map(String::from).collect()
}

fn open_bot(t: &mut E2e, session: &str) {
    t.click("sb-bot-ann");
    t.until("its session", |t| t.is_open(session));
}

#[test]
fn a_brief_comes_to_the_main_session_and_is_answered_there() {
    e2e(at_rest, |t| {
        open_bot(t, "t1");
        t.click("composer-input");
        t.type_text("a draft");
        assert_eq!(emit(&["每日简报", "三篇论文"]).unwrap(), "queued for the main session of 小安");
        t.until("the card", |t| t.all("trigger-card-").len() == 1);
        t.core.reply("t1", "今天有三篇论文。");
        t.until_text("今天有三篇论文。");
        // Once it is in the conversation it isn't shown as on its way anymore.
        t.run(400);
        let text = t.text();
        assert!(!text.contains("Karas event") && text.contains("整理成五条。"), "{text}");
        assert_eq!(t.all("trigger-card-").len(), 1);
        assert_eq!((runs(&t.core).len(), sent(t).len(), waiting()), (0, 1, 0));
        // The user goes on where they were, and can ask about it.
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "a draft");
        t.keys("enter");
        t.until("the question", |t| sent(t).len() == 2);
        // The next day's is a card too.
        t.core.reply("t1", "好。");
        t.run(400);
        emit(&["每日简报", "两篇论文"]).unwrap();
        t.until("the second card", |t| t.all("trigger-card-").len() == 2);
    });
}

#[test]
fn a_brief_waits_for_a_bot_that_works_or_asks() {
    e2e(at_rest, |t| {
        open_bot(t, "t1");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.until("it to work", |t| t.app(|app, _| app.active_pane().unwrap().is_working()));
        assert_eq!(emit_or_code(&["每日简报", "三篇论文\n第二行"]).unwrap(), "queued for the main session of 小安");
        assert_eq!(queued(t, "t1"), [("每日简报 · 三篇论文".to_string(), false)]);
        assert!(sent(t).is_empty());
        t.shot("waits");
        // What it asks isn't answered by it.
        t.core.set("t1", "status", json!({ "state": "blocked" }));
        t.run(1500);
        assert!(sent(t).is_empty());
        t.core.reply("t1", "好了。");
        t.until("the card", |t| t.all("trigger-card-").len() == 1);
        assert!(queued(t, "t1").is_empty());
    });
}

#[test]
fn a_brief_is_not_added_to_what_is_written_in_the_terminal() {
    e2e(at_rest, |t| {
        open_bot(t, "t1");
        // A dialog hides the cursor.
        for (n, there) in ["half a thought", "\x1b[?25l"].into_iter().enumerate() {
            t.core.leave_in_input("t1", there);
            emit(&["每日简报", "三篇论文"]).unwrap();
            t.run(3000);
            assert_eq!((sent(t).len(), queued(t, "t1").len()), (n, 1), "{there:?}");
            t.core.empty_input("t1");
            t.until("it to go", |t| sent(t).len() == n + 1);
            t.core.reply("t1", "好。");
            t.run(300);
        }
    });
}

#[test]
fn a_brief_starts_the_main_session_of_a_bot_that_has_none() {
    e2e(|core| brief(core, false), |t| {
        t.click("sb-bot-ann");
        t.click("composer-input");
        t.type_text("a draft");
        emit(&["每日简报", "三篇论文"]).unwrap();
        t.until("its session", |t| t.is_open("t1"));
        assert_eq!(homes(), ["t1"]);
        t.until("the card", |t| t.all("trigger-card-").len() == 1);
        assert!(super::core::note_of(&runs(&t.core)[0]).contains("说中文。"));
        // What was being written is still there.
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "a draft");
        t.core.reply("t1", "今天有三篇。");
        t.run(300);
        emit(&["每日简报", "两篇论文"]).unwrap();
        t.until("the second card", |t| t.all("trigger-card-").len() == 2);
        assert_eq!((runs(&t.core).len(), homes().len()), (1, 1));
    });
}

/// The user writes to a bot just as a trigger starts it. Neither is lost.
#[test]
fn a_bot_started_by_the_user_and_a_trigger_at_once_shows_both() {
    e2e(|core| brief(core, false), |t| {
        t.click("sb-bot-ann");
        t.click("composer-input");
        t.type_text("my question");
        t.core.hold(Some("terminal.run"));
        let script = emit_meanwhile(t);
        t.run(1000);
        // Here the app itself waits for the core.
        let core = t.core.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1000));
            core.hold(None);
        });
        t.keys("enter");
        t.until("both", |t| runs(&t.core).len() == 2 && t.app(|app, _| app.partition.owned_panes.len() == 2));
        let (mains, workers) = t.app(|app, _| {
            let partition = &app.partition;
            (partition.home_pane_by_bot.len(), partition.worker_panes_by_bot["ann"].len())
        });
        assert_eq!((mains, workers, homes().len()), (1, 1, 1));
        script.join().unwrap().unwrap();
        t.shot("both");
    });
}

#[test]
fn a_brief_that_cant_start_its_bot_is_told_of_and_kept() {
    e2e(|core| brief(core, false), |t| {
        t.core.fail_next("terminal.run", "no omp here");
        let script = emit_meanwhile(t);
        t.until("why", |t| t.sees("notice-error"));
        assert_eq!((waiting(), homes().len()), (1, 0));
        t.shot("not-started");
        script.join().unwrap().unwrap();
    });
}

#[test]
fn a_brief_wakes_a_main_session_whose_agent_was_quit() {
    e2e(at_rest, |t| {
        t.core.put_to_sleep("t1");
        t.run(300);
        emit(&["每日简报", "三篇论文"]).unwrap();
        t.until("it to be told", |t| sent(t).iter().any(|text| text.contains("三篇论文")));
        assert_eq!((runs(&t.core).len(), homes().len()), (0, 1));
    });
}

/// Nobody has to have Karas open. What the bot has no time for waits until someone does.
#[test]
fn a_brief_comes_without_karas_too() {
    in_own_process_with_core(|core, home, name| {
        brief(&core, true);
        let sends = || core.calls("terminal.send").len();
        assert_eq!(emit_or_code(&["每日简报", "一"]).unwrap(), "told t1, the main session of 小安");
        assert_eq!((sends(), waiting()), (1, 0));
        // It works on that now.
        for text in ["二", "三"] {
            let said = emit_or_code(&["每日简报", text]).unwrap();
            assert_eq!(said, "waits for the main session of 小安, which gets it while Karas is open");
        }
        assert_eq!((sends(), waiting()), (1, 2));
        // They go in the order they came.
        core.reply("t1", "好。");
        emit(&["每日简报", "四"]).unwrap();
        assert!(core.calls("terminal.send")[1]["text"].as_str().unwrap().contains("\n二\n"));
        assert_eq!(waiting(), 2);

        // Nobody knows whether this one arrived, so it isn't sent again.
        core.reply("t1", "好。");
        core.break_at_next("terminal.send");
        let _ = emit(&["每日简报", "五"]);
        let before = sends();
        core.reply("t1", "好。");

        let mut t = E2e::open(core.clone(), home, name);
        open_bot(&mut t, "t1");
        t.until("the queue to have them", |_| waiting() == 0);
        t.until("the next to go", |t| t.core.calls("terminal.send").len() > before);
        let left = queued(&mut t, "t1");
        assert!(left.iter().any(|(title, unsure)| title == "每日简报 · 三" && *unsure), "{left:?}");
        t.shot("unsure");
    });
}

#[test]
fn a_script_is_told_to_try_again_only_if_nothing_is_kept() {
    in_own_process_with_core(|core, home, _| {
        brief(&core, true);
        // This process is the test's own.
        unsafe { std::env::set_var("HC_TERMINAL_SOCKET", home.join("none.sock")) };
        assert_eq!(emit_or_code(&["每日简报", "x"]).unwrap_err().1, 75);
        assert_eq!(waiting(), 0);
        unsafe { std::env::set_var("HC_TERMINAL_SOCKET", home.join("s")) };
        // It counts as often as any other.
        let now = chrono::Utc::now().timestamp_millis();
        fs::write(config("trigger-times.json"), json!({ "每日简报": vec![now - 1000; 12] }).to_string()).unwrap();
        assert_eq!(emit_or_code(&["每日简报", "x"]).unwrap_err().1, 75);
        assert!(core.calls("terminal.send").is_empty());
    });
}
