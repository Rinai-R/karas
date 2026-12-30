use std::sync::atomic::{AtomicI64, Ordering};

use chrono::TimeZone;
use karas_core::triggers::{Engine, Stage};
use serde_json::json;

use super::*;

fn one_session(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.reply(&address, "Ready.");
}

/// The time triggers go by: this one on January 5, 2027, a Tuesday, here.
struct Clock(Arc<AtomicI64>);

impl Clock {
    fn start(t: &mut E2e) -> Self {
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

fn add_bot(t: &mut E2e, name: &str, prompt: &str) -> String {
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

fn edit_bot(t: &mut E2e, bot: &str) {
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
fn add_trigger(t: &mut E2e, bot: &str, change: impl FnOnce(&mut E2e)) -> String {
    edit_bot(t, bot);
    t.click("trigger-new");
    t.bounds("trigger-card");
    t.run(300);
    change(t);
    t.click("trigger-save");
    t.until("the form to close", |t| !t.sees("trigger-card") && t.sees("bot-modal-card"));
    t.app(|app, _| app.triggers.list.last().unwrap().id.clone())
}

fn close_editor(t: &mut E2e) {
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
