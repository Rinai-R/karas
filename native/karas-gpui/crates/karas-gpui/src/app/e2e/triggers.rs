use std::sync::atomic::{AtomicI64, Ordering};

use chrono::TimeZone;
use karas_core::outbox::Queued;
use karas_core::review::Review;
use karas_core::triggers::{Engine, Stage};
use karas_core::workspace::{KarasBot, KarasProfileSession, update_workspace};
use serde_json::json;

use super::diff::{a_change, comment, open_panel, submit, turn};
use super::memory::memory_as;
use super::sessions::{two_sessions, words, working_bot};
use super::*;

fn one_session(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.reply(&address, "Ready.");
}

/// `t1` is the main session of the bot "ann".
fn bot_with_session(core: &FakeCore) {
    one_session(core);
    give_to_bot();
}

fn give_to_bot() {
    update_workspace(|file| {
        file.bots.push(KarasBot { id: "ann".into(), name: "Ann".into(), ..Default::default() });
        file.sessions.push(KarasProfileSession::of_bot("ann", "", true, "t1"));
        Ok(())
    })
    .unwrap();
}

fn sent(t: &E2e) -> Vec<String> {
    let calls = t.core.calls("terminal.send");
    calls.iter().map(|call| call["text"].as_str().unwrap().to_string()).collect()
}

/// The time triggers go by: this one on January 5, 2027, a Tuesday, here.
pub(super) struct Clock(Arc<AtomicI64>);

impl Clock {
    pub(super) fn start(t: &mut E2e) -> Self {
        let clock = Self(Arc::default());
        clock.set(5, 8, 0);
        let now = clock.0.clone();
        let now: karas_core::triggers::Clock = Arc::new(move || now.load(Ordering::Relaxed));
        let engine = Engine::new(karas_core::config::karas_config_dir(), false, now.clone());
        t.app(|app, _| {
            *app.triggers.engine.lock() = engine;
            app.triggers.clock = now;
        });
        clock
    }

    fn set(&self, day: u32, hour: u32, minute: u32) {
        let at = chrono::Local.with_ymd_and_hms(2027, 1, day, hour, minute, 0).unwrap();
        self.0.store(at.timestamp_millis(), Ordering::Relaxed);
    }
}

/// Changes the settings the way the user's own changes arrive.
fn settings(t: &mut E2e, change: fn(&mut karas_core::config::KarasConfig)) {
    let window = t.window;
    window.update(&mut t.cx, |app, window, cx| app.mutate_config(window, cx, change)).unwrap();
    t.run(300);
}

pub(super) fn add_bot(t: &mut E2e, name: &str, prompt: &str) -> String {
    t.click("sb-new-bot-btn");
    t.click("bot-name");
    t.type_text(name);
    t.click("bot-prompt");
    t.type_text(prompt);
    assert!(!t.sees("trigger-new"), "there is no bot to wake yet");
    t.click("bot-save-btn");
    t.until("the editor to close", |t| !t.sees("bot-modal-card"));
    t.app(|app, _| app.workspace.bots.last().unwrap().id.clone())
}

pub(super) fn edit_bot(t: &mut E2e, bot: &str) {
    t.hover(&format!("sb-bot-{bot}"));
    t.click(&format!("sb-bot-edit-{bot}"));
    t.bounds("bot-modal-card");
    t.run(400);
}

fn fill(t: &mut E2e, field: &str, text: &str) {
    t.click(field);
    t.keys("cmd-a backspace");
    t.type_text(text);
}

/// Creates a trigger from the bot's editor, as the form offers it but for `change`. Gives its id.
pub(super) fn add_trigger(t: &mut E2e, bot: &str, change: impl FnOnce(&mut E2e)) -> String {
    edit_bot(t, bot);
    t.click("trigger-new");
    t.bounds("trigger-card");
    t.run(300);
    change(t);
    t.click("trigger-save");
    t.until("the form to close", |t| !t.sees("trigger-card") && t.sees("bot-modal-card"));
    t.app(|app, _| app.triggers.list.last().unwrap().id.clone())
}

pub(super) fn close_editor(t: &mut E2e) {
    t.keys("escape");
    t.until("the editor to close", |t| !t.sees("bot-modal-card"));
    t.move_to(point(px(900.0), px(300.0)), None);
    t.run(300);
}

fn stages(t: &mut E2e, id: &str) -> Vec<Stage> {
    t.app(|app, _| {
        let trigger = app.triggers.list.iter().find(|t| t.id == id);
        trigger.map(|t| t.state.runs.iter().map(|run| run.stage).collect()).unwrap_or_default()
    })
}

fn task(run: &serde_json::Value) -> String {
    run["argv"].as_array().unwrap().last().unwrap().as_str().unwrap().to_string()
}

#[test]
fn a_bot_is_woken_each_day_beside_what_the_user_does() {
    e2e(one_session, |t| {
        let clock = Clock::start(t);
        t.open_session("t1");
        let bot = add_bot(t, "Daily brief", "Look through my sessions and the new papers.");
        let id = add_trigger(t, &bot, |t| {
            t.type_text("Morning");
            fill(t, "trigger-time", "9:30");
            fill(t, "trigger-prompt", "Brief me.");
            t.shot("form");
        });
        t.shot("list");
        close_editor(t);
        t.type_text("a draft");
        clock.set(5, 9, 29);
        t.run(1500);
        assert!(t.core.calls("terminal.run").is_empty());

        clock.set(5, 9, 30);
        t.until("the bot to be woken", |t| t.core.calls("terminal.run").len() == 1);
        let run = t.core.calls("terminal.run")[0].clone();
        let task_text = task(&run);
        assert!(task_text.starts_with("Brief me.\n\n[Karas event: Schedule · Morning · 2027-01-05T09:30:00"));
        assert!(super::core::note_of(&run).contains("the new papers"));
        assert_eq!(run["cwd"], json!(t.home.join("work")));
        // It is the bot's, and the user goes on where they were.
        t.until("its session under the bot", |t| t.row("t2").is_some());
        assert!(t.is_open("t1"));
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "a draft");
        t.app(|app, _| assert_eq!(app.partition.worker_panes_by_bot[&bot], ["hc:t2"]));
        assert_eq!(stages(t, &id), [Stage::Running]);
        t.core.reply("t2", "Nothing new.");
        t.until("the run to be over", |t| stages(t, &id) == [Stage::Done]);

        clock.set(6, 9, 30);
        t.until("the next day", |t| t.core.calls("terminal.run").len() == 2);
        t.run(2500);
        assert_eq!(t.core.calls("terminal.run").len(), 2);

        // From its history one gets to what came of it.
        edit_bot(t, &bot);
        t.click(&format!("trigger-{id}"));
        t.bounds("trigger-run-1");
        t.run(300);
        t.shot("history");
        t.click("trigger-run-1");
        t.until("the session of the first run", |t| t.is_open("t2"));
        t.until_text("Nothing new.");
    });
}

#[test]
fn a_trigger_waits_until_the_main_session_is_free() {
    e2e(|_| {}, |t| {
        let clock = Clock::start(t);
        let bot = add_bot(t, "Ann", "Answer in rhymes.");
        t.click(&format!("sb-bot-{bot}"));
        t.send("Tell me about rain.");
        t.until("its session", |t| t.is_open("t1"));
        let id = add_trigger(t, &bot, |t| t.click("trigger-place-1"));
        close_editor(t);
        clock.set(5, 9, 0);
        t.until("it to wait", |t| stages(t, &id) == [Stage::Waiting]);
        t.run(1500);
        assert!(t.core.calls("terminal.send").is_empty());
        t.core.reply("t1", "It falls, again.");
        t.until("the message", |t| t.core.calls("terminal.send").len() == 1);
        let sent = t.core.calls("terminal.send")[0].clone();
        assert_eq!(sent["terminal"], "t1");
        assert!(sent["text"].as_str().unwrap().starts_with("Do your scheduled work now."));
        t.until_text("Do your scheduled work now.");
        t.core.reply("t1", "Done, no fun.");
        t.until("the run to be over", |t| stages(t, &id) == [Stage::Done]);
        assert_eq!(t.core.calls("terminal.run").len(), 1);
    });
}

#[test]
fn a_trigger_does_not_get_in_while_a_queued_message_is_being_changed() {
    e2e(one_session, |t| {
        let clock = Clock::start(t);
        let bot = add_bot(t, "Ann", "Answer in rhymes.");
        t.click(&format!("sb-bot-{bot}"));
        t.send("Tell me about rain.");
        t.until("its session", |t| t.is_open("t2"));
        let id = add_trigger(t, &bot, |t| t.click("trigger-place-1"));
        close_editor(t);
        t.send("And snow.");
        t.click("queued-edit-0");
        t.type_text(" Please.");
        // The session is free from now on, and only the change is in the way.
        t.core.reply("t2", "It falls, again.");
        t.until("it to be free", |t| !t.sees("cmp-stop-btn"));
        clock.set(5, 9, 0);
        t.until("it to wait", |t| stages(t, &id) == [Stage::Waiting]);
        t.run(2500);
        assert!(t.core.calls("terminal.send").is_empty());
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "And snow. Please.");
        t.shot("waits");
        // Nor while another session is open.
        t.open_session("t1");
        t.run(2500);
        assert!(t.core.calls("terminal.send").is_empty());
        assert_eq!(stages(t, &id), [Stage::Waiting]);

        // What the user wrote goes first, then the trigger's turn comes.
        t.click(&format!("sb-bot-{bot}"));
        t.until("the change", |t| t.sees("queued-editing"));
        t.click("cmp-send-btn");
        t.until("the change to be sent", |t| sent(t) == ["And snow. Please."]);
        t.run(1500);
        assert_eq!(sent(t).len(), 1);
        t.core.reply("t2", "It falls, but slow.");
        t.until("the trigger's message", |t| sent(t).len() == 2);
        assert!(sent(t)[1].starts_with("Do your scheduled work now."));
        t.core.reply("t2", "Done, no fun.");
        t.until("the run to be over", |t| stages(t, &id) == [Stage::Done]);
    });
}

#[test]
fn what_a_phone_wrote_goes_before_a_trigger() {
    e2e(bot_with_session, |t| {
        let clock = Clock::start(t);
        t.core.set("t1", "status", json!({ "state": "working" }));
        let id = add_trigger(t, "ann", |t| t.click("trigger-place-1"));
        close_editor(t);
        let phone = Queued { id: "p".into(), text: "From the phone.".into(), ..Queued::default() };
        t.app(|app, _| app.outbox.post("t1", phone)).unwrap();
        clock.set(5, 9, 0);
        t.until("it to wait", |t| stages(t, &id) == [Stage::Waiting]);

        t.core.reply("t1", "Free.");
        t.until("the phone's message", |t| sent(t) == ["From the phone."]);
        t.run(2500);
        assert_eq!((sent(t).len(), stages(t, &id)), (1, vec![Stage::Waiting]));
        t.core.reply("t1", "Did that.");
        t.until("the trigger's message", |t| sent(t).len() == 2);
        assert!(sent(t)[1].starts_with("Do your scheduled work now."));
        t.core.reply("t1", "Did that too.");
        t.until("the run to be over", |t| stages(t, &id) == [Stage::Done]);
        t.run(1500);
        assert_eq!(sent(t).len(), 2);
    });
}

#[test]
fn a_trigger_waits_behind_a_queued_review() {
    let changed = |core: &FakeCore| {
        a_change(core, "omp");
        give_to_bot();
    };
    e2e(changed, |t| {
        let clock = Clock::start(t);
        t.click("sb-bot-ann");
        t.until_text("排好了");
        let id = add_trigger(t, "ann", |t| t.click("trigger-place-1"));
        close_editor(t);
        open_panel(t);
        turn(t, "trip.ts");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        comment(t, "trip.ts", "分钟", "分钟", "In English, please.");
        submit(t);
        t.bounds("queued-review-0");
        t.run(700);
        // The session is free from now on, and only the review, which is being changed, is in the way.
        t.click("queued-edit-0");
        t.run(900);
        t.core.reply("t1", "Free.");
        t.until("it to be free", |t| !t.sees("cmp-stop-btn"));
        clock.set(5, 9, 0);
        t.until("it to wait", |t| stages(t, &id) == [Stage::Waiting]);
        t.run(2500);
        assert_eq!((sent(t).len(), stages(t, &id)), (0, vec![Stage::Waiting]));
        t.shot("waits");

        t.click("queued-cancel-0");
        t.until("the review", |t| sent(t).len() == 1);
        let review = Review::read(&sent(t)[0]).expect("a review");
        assert_eq!(review.comments[0].text, "In English, please.");
        t.run(2500);
        assert_eq!((sent(t).len(), stages(t, &id)), (1, vec![Stage::Waiting]));

        t.core.reply("t1", "Did that.");
        t.until("the trigger's message", |t| sent(t).len() == 2);
        assert!(sent(t)[1].starts_with("Do your scheduled work now."));
        t.core.reply("t1", "Did that too.");
        t.until("the run to be over", |t| stages(t, &id) == [Stage::Done]);
        t.run(1500);
        assert_eq!(sent(t).len(), 2);
        t.app(|app, _| {
            let history = app.reviews.history.iter().map(|sent| &sent.review);
            assert_eq!(history.collect::<Vec<_>>(), [&review]);
        });
    });
}

#[test]
fn a_trigger_waits_for_a_queue_that_is_paused_after_a_restart_until_it_is_too_late() {
    let quit = |core: &FakeCore| {
        bot_with_session(core);
        let queue = json!({ "version": 1, "sessions": { "t1": {
            "waiting": [{ "id": "p", "text": "From before." }],
        } } });
        std::fs::write(karas_core::config::karas_config_dir().join("queue.json"), queue.to_string()).unwrap();
    };
    e2e(quit, |t| {
        let clock = Clock::start(t);
        t.click("sb-bot-ann");
        t.until("its session", |t| t.is_open("t1"));
        t.bounds("queue-resume");
        let id = add_trigger(t, "ann", |t| t.click("trigger-place-1"));
        close_editor(t);
        clock.set(5, 9, 0);
        t.until("it to wait", |t| stages(t, &id) == [Stage::Waiting]);
        clock.set(5, 13, 0);
        t.run(2500);
        assert_eq!((sent(t).len(), stages(t, &id)), (0, vec![Stage::Waiting]));
        clock.set(5, 13, 1);
        t.until("it to be too late", |t| stages(t, &id) == [Stage::Missed]);

        t.click("queue-resume");
        t.until("what waited", |t| sent(t) == ["From before."]);
        t.core.reply("t1", "Did that.");
        t.run(2500);
        assert_eq!((sent(t).len(), stages(t, &id)), (1, vec![Stage::Missed]));
    });
}

#[test]
fn a_trigger_that_can_not_be_sent_is_told_once_and_leaves_what_the_user_writes_alone() {
    e2e(bot_with_session, |t| {
        let clock = Clock::start(t);
        t.click("sb-bot-ann");
        t.until("its session", |t| t.is_open("t1"));
        let id = add_trigger(t, "ann", |t| t.click("trigger-place-1"));
        close_editor(t);
        t.click("composer-input");
        t.type_text("a draft");
        t.core.fail_next("terminal.send", "no");
        clock.set(5, 9, 0);
        t.until("it to fail", |t| stages(t, &id) == [Stage::Failed]);
        t.run(2500);
        assert_eq!((sent(t).len(), stages(t, &id)), (1, vec![Stage::Failed]));
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "a draft");
        assert!(t.app(|app, _| app.queue_view().waiting.is_empty() && app.status_banner.is_none()));
        assert!(!t.text().contains("Do your scheduled work now."));
    });
}

/// The hook that has a bot's omp ask for its memory, among the words that started it.
fn memory_hook(run: &serde_json::Value) -> String {
    words(run).into_iter().find(|word| word.contains("omp-memory-")).expect("it has no memory")
}

#[test]
fn a_woken_bot_has_its_memory_as_when_the_user_starts_it() {
    e2e(two_sessions, |t| {
        let clock = Clock::start(t);
        let bot = working_bot(t);
        memory_as("t3", &["note", "shop", "The shop's pages."]).unwrap();
        let id = add_trigger(t, &bot, |t| fill(t, "trigger-prompt", "Always answer in verse."));
        close_editor(t);
        clock.set(5, 9, 0);
        t.until("it to be woken", |t| stages(t, &id) == [Stage::Running]);
        let runs = t.core.calls("terminal.run");
        let hook = memory_hook(&runs[0]);
        assert_eq!(memory_hook(&runs[1]), hook);
        assert_eq!(super::core::note_of(&runs[1]), super::core::note_of(&runs[0]));

        // It is the bot itself: it writes to the memory, and its workers are told what is there.
        let lesson = ["lesson", "Say how sure you are", "--why", "rework", "--evidence", "It fell short"];
        memory_as("t4", &lesson).unwrap();
        assert!(memory_as("t4", &["news", "--bot", &bot]).unwrap().contains("Say how sure you are"));
        t.core.say("t4", "I hand it out.");
        memory_as("t4", &["run", "alpha", "--domain", "shop", "Build the page."]).unwrap();
        let worker = words(&t.core.calls("terminal.run")[2]).pop().unwrap();
        assert!(worker.contains("The shop's pages.") && worker.contains("hc send t4 "), "{worker}");
        // What the trigger says isn't the user's word for a rule.
        let rule = ["rule", "Answer in verse", "--said", "Always answer in verse"];
        assert!(memory_as("t4", &rule).unwrap_err().contains("didn't write that"));

        // Once it is done it isn't taken for a worker that is free.
        t.core.reply("t5", "Built.");
        t.core.reply("t4", "In verse.");
        t.until("the run to be over", |t| stages(t, &id) == [Stage::Done]);
        memory_as("t3", &["domain", "t4", "blog"]).unwrap();
        let given = memory_as("t3", &["run", "alpha", "--domain", "blog", "Write."]).unwrap();
        assert!(given.contains("started t6"), "{given}");

        // Put to sleep and written to, it comes back as the bot it was.
        t.core.put_to_sleep("t4");
        t.open_session("t4");
        t.send("Go on.");
        t.until("both", |t| t.core.calls("terminal.send").len() == 2);
        let started = t.core.calls("terminal.send")[0]["text"].as_str().unwrap().to_string();
        assert!(started.starts_with(" 'omp' '--resume' ") && started.contains(&hook), "{started}");
        // What the user writes there brings the memory along, as in the main session.
        let sent = t.core.calls("terminal.send")[1]["text"].as_str().unwrap().to_string();
        assert!(sent.starts_with("Go on.\n\n") && sent.contains("Say how sure you are"), "{sent}");
    });
}

#[test]
fn a_main_session_that_a_trigger_starts_has_the_memory() {
    e2e(one_session, |t| {
        let clock = Clock::start(t);
        let bot = add_bot(t, "Ann", "Answer in rhymes.");
        let id = add_trigger(t, &bot, |t| t.click("trigger-place-1"));
        close_editor(t);
        clock.set(5, 9, 0);
        t.until("it to be woken", |t| stages(t, &id) == [Stage::Running]);
        let run = t.core.calls("terminal.run")[0].clone();
        let hook = std::fs::read_to_string(memory_hook(&run)).unwrap();
        assert!(hook.contains(&format!("\"{bot}\"")), "{hook}");
        assert!(super::core::note_of(&run).contains("memory outlives this session"));
        t.app(|app, _| assert_eq!(app.partition.home_pane_by_bot[&bot], "hc:t2"));
        t.core.reply("t2", "Done, no fun.");
        t.until("the run to be over", |t| stages(t, &id) == [Stage::Done]);

        // The next one goes to that same session, which asks for the memory at each message.
        clock.set(6, 9, 0);
        t.until("the message", |t| t.core.calls("terminal.send").len() == 1);
        assert_eq!(t.core.calls("terminal.send")[0]["terminal"], "t2");
        assert_eq!(t.core.calls("terminal.run").len(), 1);
    });
}

#[test]
fn a_long_editor_scrolls_in_a_low_window_and_can_always_be_saved_or_left() {
    e2e(one_session, |t| {
        Clock::start(t);
        let bot = add_bot(t, "Daily brief", "Look through my sessions.");
        let folder = t.home.join("config/memory").join(&bot);
        std::fs::create_dir_all(&folder).unwrap();
        add_trigger(t, &bot, |t| t.type_text("Morning"));
        close_editor(t);
        t.app(|app, _| {
            let mut engine = app.triggers.engine.lock();
            let setup = engine.triggers().unwrap()[0].setup.clone();
            for n in 2..=8 {
                let setup = karas_core::triggers::Setup { name: format!("Morning {n}"), ..setup.clone() };
                engine.save(None, setup).unwrap();
            }
        });
        t.until("all", |t| t.app(|app, _| app.triggers.list.len() == 8));
        let last = t.app(|app, _| app.triggers.list[7].id.clone());

        for height in [560.0, 400.0] {
            t.window(|window, cx| {
                window.resize(size(px(1440.0), px(height)));
                window.bounds_changed(cx);
            });
            t.run(200);
            let inside = |t: &mut E2e, id: &str| {
                let at = t.bounds(id);
                assert!(at.top() >= px(0.0) && at.bottom() <= px(height), "{id} at {at:?} of {height}");
                assert!(at.size.height > px(20.0), "{id} is cut: {at:?}");
            };
            edit_bot(t, &bot);
            for id in ["bot-save-btn", "bot-cancel-btn", "bot-del-btn", "bot-modal-close"] {
                inside(t, id);
            }
            t.shot(&format!("top-{height}"));
            assert!(!t.sees("bot-memory-open"), "it is to be longer than the window");
            t.hover("bot-name");
            t.wheel(-5000.0);
            t.run(300);
            for id in ["bot-memory-open", "bot-save-btn", "bot-cancel-btn"] {
                inside(t, id);
            }
            t.shot(&format!("bottom-{height}"));
            // What is at the very end works, and so do both ways out.
            let on = |t: &mut E2e| t.app(|app, _| app.triggers.list[7].setup.on);
            let before = on(t);
            t.click(&format!("trigger-on-{last}"));
            t.until("the last one to turn", |t| on(t) != before);
            let opened = t.opened().len();
            t.click("bot-memory-open");
            t.until("the folder", |t| t.opened().len() > opened);
            t.click("bot-cancel-btn");
            // Opened again on its way out, it would still be scrolled.
            t.until("the editor to go", |t| t.all("bot-modal-card").is_empty());

            edit_bot(t, &bot);
            t.click("bot-name");
            t.keys("cmd-a backspace");
            t.type_text(&format!("Brief {height}"));
            t.wheel(-5000.0);
            t.click("bot-save-btn");
            t.until("the new name", |t| t.app(|app, _| app.workspace.bots[0].name.clone()) == format!("Brief {height}"));
            t.until("the editor to go", |t| !t.sees("bot-modal-card"));
        }
    });
}

#[test]
fn a_run_that_fails_shows_on_the_bot_until_one_works() {
    e2e(one_session, |t| {
        let clock = Clock::start(t);
        let bot = add_bot(t, "Daily brief", "Look through my sessions.");
        let id = add_trigger(t, &bot, |_| {});
        close_editor(t);
        assert_eq!(t.app(|app, _| app.triggers.notes[&bot].short.to_string()), "09:00");
        t.core.fail_next("terminal.run", "no room for another terminal");
        clock.set(5, 9, 0);
        t.until("it to fail", |t| stages(t, &id) == [Stage::Failed]);
        let note = t.app(|app, _| app.triggers.notes[&bot].clone());
        assert!(note.short.is_empty() && note.text.ends_with("Failed: no room for another terminal"), "{note:?}");
        t.run(300);
        t.shot("sidebar");
        edit_bot(t, &bot);
        t.shot("list");
        t.click(&format!("trigger-{id}"));
        t.click("trigger-run");
        t.until("it to run", |t| t.core.calls("terminal.run").len() == 2);
        t.until("its session", |t| stages(t, &id) == [Stage::Failed, Stage::Running]);
        assert_eq!(t.app(|app, _| app.triggers.notes[&bot].short.to_string()), "09:00");
    });
}

#[test]
fn a_trigger_is_tried_changed_turned_off_and_deleted() {
    e2e(one_session, |t| {
        let clock = Clock::start(t);
        let bot = add_bot(t, "Daily brief", "Look through my sessions.");
        let id = add_trigger(t, &bot, |t| {
            // Trying it starts nothing.
            t.click("trigger-try");
            t.bounds("trigger-preview");
            // Nor can it be saved while it makes no sense.
            fill(t, "trigger-time", "25:00");
            t.click("trigger-save");
            assert!(t.sees("trigger-card"));
            t.click("trigger-kind-2");
            fill(t, "trigger-time", "7:15");
            t.click("trigger-day-3");
            t.run(300);
            t.shot("weekly");
        });
        let when = |t: &mut E2e| {
            let source = t.app(|app, _| app.triggers.list[0].setup.source.clone());
            serde_json::to_value(source).unwrap()["when"].clone()
        };
        assert_eq!(when(t), json!({ "kind": "days", "days": [1, 3], "hour": 7, "minute": 15 }));

        t.click(&format!("trigger-{id}"));
        t.click("trigger-kind-3");
        fill(t, "trigger-every", "2");
        t.click("trigger-unit-1");
        t.click("trigger-advanced");
        fill(t, "trigger-most-runs", "3");
        t.click("trigger-waits-true");
        t.run(300);
        t.shot("advanced");
        t.click("trigger-save");
        t.until("the form to close", |t| !t.sees("trigger-card"));
        assert_eq!(when(t), json!({ "kind": "every", "minutes": 120, "mostRuns": 3 }));

        t.click(&format!("trigger-on-{id}"));
        t.until("it to be off", |t| t.app(|app, _| !app.triggers.list[0].setup.on));
        clock.set(5, 12, 0);
        t.run(1500);
        assert!(t.core.calls("terminal.run").is_empty() && stages(t, &id).is_empty());

        t.click(&format!("trigger-{id}"));
        t.click("trigger-delete");
        t.until("it to be gone", |t| t.app(|app, _| app.triggers.list.is_empty()));
        // One of a bot that is deleted goes as well.
        t.click("trigger-new");
        t.click("trigger-save");
        t.until("another one", |t| t.app(|app, _| app.triggers.list.len() == 1));
        t.click("bot-del-btn");
        t.until("both to be gone", |t| t.app(|app, _| app.triggers.list.is_empty()));
    });
}

type Look = (&'static str, fn(&mut karas_core::config::KarasConfig));

/// How it looks, for people to compare.
#[test]
fn triggers_in_a_dark_window() {
    e2e(one_session, |t| {
        pictures_of(t, [
            ("en", |c| (c.appearance, c.language) = ("dark".into(), "en".into())),
            ("zh", |c| (c.appearance, c.language) = ("dark".into(), "zh".into())),
        ]);
    });
}

#[test]
fn triggers_in_a_light_window() {
    e2e(one_session, |t| {
        pictures_of(t, [
            ("en", |c| (c.appearance, c.language) = ("light".into(), "en".into())),
            ("zh", |c| (c.appearance, c.language) = ("light".into(), "zh".into())),
        ]);
    });
}

fn pictures_of(t: &mut E2e, looks: [Look; 2]) {
    let clock = Clock::start(t);
    let bot = add_bot(t, "Daily brief", "Look through my sessions and the new papers.");
    let other = add_bot(t, "Reviewer", "Review what changed.");
    add_trigger(t, &bot, |t| t.type_text("Morning"));
    t.click("trigger-new");
    t.click("trigger-kind-3");
    fill(t, "trigger-every", "4");
    t.click("trigger-unit-1");
    t.click("trigger-save");
    t.until("two", |t| t.app(|app, _| app.triggers.list.len() == 2));
    close_editor(t);
    let failing = add_trigger(t, &other, |t| fill(t, "trigger-time", "8:30"));
    close_editor(t);
    t.core.fail_next("terminal.run", "no room for another terminal");
    clock.set(5, 8, 30);
    t.until("one to fail", |t| stages(t, &failing) == [Stage::Failed]);
    clock.set(5, 9, 0);
    t.until("the brief", |t| t.row("t2").is_some());
    t.core.reply("t2", "Nothing new today.");
    t.run(1500);

    for (name, look) in looks {
        settings(t, look);
        t.move_to(point(px(900.0), px(300.0)), None);
        t.run(400);
        t.shot(&format!("sidebar-{name}"));
        edit_bot(t, &bot);
        t.move_to(point(px(1300.0), px(850.0)), None);
        t.run(300);
        t.shot(&format!("editor-{name}"));
        let first = t.app(|app, _| app.triggers.list[0].id.clone());
        t.click(&format!("trigger-{first}"));
        t.click("trigger-try");
        t.move_to(point(px(1300.0), px(850.0)), None);
        t.run(400);
        t.shot(&format!("form-{name}"));
        t.keys("escape");
        t.until("the bot again", |t| t.sees("bot-modal-card"));
        close_editor(t);
    }
}
