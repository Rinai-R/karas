use karas_core::outbox::Queued;
use serde_json::json;

use super::exits::{assert_glides, step};
use super::*;

/// Two sessions someone started in terminals of their own, each in its folder.
pub(super) fn two_sessions(core: &FakeCore) {
    for (folder, words) in [("alpha", "First answer."), ("beta", "Second answer.")] {
        let address = core.add_session("omp", folder);
        core.reply(&address, words);
    }
}

pub(super) fn add_bot(t: &mut E2e) -> String {
    t.click("sb-new-bot-btn");
    t.click("bot-name");
    t.type_text("Ann");
    t.click("bot-prompt");
    t.type_text("Answer in rhymes.");
    t.click("bot-save-btn");
    t.until("the editor to close", |t| !t.sees("bot-modal-card"));
    t.app(|app, _| app.workspace.bots[0].id.clone())
}

fn typed(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

#[test]
fn a_session_started_in_a_terminal_shows_up_and_can_be_talked_to() {
    e2e(two_sessions, |t| {
        t.open_session("t2");
        t.until_text("Second answer.");
        t.send("What now?");
        t.until_text("What now?");
        assert_eq!(t.core.calls("terminal.send")[0]["text"], "What now?");
        t.core.reply("t2", "Lunch.");
        t.until_text("Lunch.");
        assert!(!t.text().contains("First answer."));

        let late = t.core.add_session("claude", "gamma");
        t.until("a session started later", |t| t.row(&late).is_some());
    });
}

/// A program that has a file open, as omp has that of its session.
struct Holder(std::process::Child);

impl Holder {
    fn of(file: &std::path::Path) -> Self {
        use std::io::Read;
        // It ends with the pipe it reads from, so also when the test's process is ended.
        let mut program = std::process::Command::new("/bin/sh")
            .args(["-c", "exec 3>>\"$1\" && echo open && read _", "sh"])
            .arg(file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = program.stdout.take().unwrap();
        let this = Self(program);
        stdout.read_exact(&mut [0; 5]).expect("it opens the file");
        this
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_session_with_an_outdated_label_shows_the_conversation_its_agent_is_in() {
    e2e(|_| {}, |t| {
        let folder = t.home.join(".omp/agent/sessions/-work");
        std::fs::create_dir_all(&folder).unwrap();
        let write = |time: &str, id: &str, question: &str, answer: &str| {
            let head = json!({ "type": "session", "version": 3, "id": id, "cwd": t.home.join("work") });
            let message = |id: &str, role: &str, text: &str| {
                let content = json!([{ "type": "text", "text": text }]);
                json!({ "type": "message", "id": id, "timestamp": time, "message": { "role": role, "content": content } })
            };
            let lines = [head, message("m1", "user", question), message("m2", "assistant", answer)];
            let file = folder.join(format!("{}_{id}.jsonl", time.replace([':', '.'], "-")));
            std::fs::write(&file, lines.map(|line| format!("{line}\n")).concat()).unwrap();
            file
        };
        let before = "01a2b29d-cb13-7540-8cf3-000000000001";
        write("2026-12-26T13:50:15.315Z", before, "Plan the trip", "Three days by the sea.");
        let now = "01a2ac40-da0a-72cc-adcc-000000000002";
        let file = write("2026-12-27T08:11:01.002Z", now, "What is a tide?", "The sea rising and falling.");
        let omp = Holder::of(&file);

        let address = t.core.add_session("omp", "work");
        t.core.set(&address, "labels", json!({ "alma.session": format!("omp:id:{before}") }));
        t.core.set(&address, "foreground", json!({ "name": "omp", "argv": ["omp"], "pid": omp.0.id() }));
        t.core.set(&address, "turn", json!(2));
        t.core.set(&address, "status", json!({ "state": "done" }));
        t.open_session(&address);
        t.until_text("The sea rising and falling.");
        assert!(t.text().contains("What is a tide?"));
        assert!(!t.text().contains("Three days by the sea."), "the earlier session shows");
        t.shot("current");
    });
}

#[test]
fn a_session_on_another_computer_shows_its_conversation() {
    fn one_here_one_there(core: &FakeCore) {
        let here = core.add_session("omp", "work");
        core.reply(&here, "Answer from here.");
        let there = core.add_far_session("omp", "work");
        core.reply(&there, "Answer from there.");
    }
    e2e(one_here_one_there, |t| {
        t.open_session("box/t2");
        t.until_text("Answer from there.");
        t.send("And now?");
        t.until_text("And now?");
        t.core.reply("box/t2", "Now as well.");
        t.until_text("Now as well.");
        assert!(!t.text().contains("Answer from here."));
        t.keys("cmd-shift-i");
        t.until("the panel to know", |t| t.app(|app, _| app.inspector_snap.elsewhere));
        t.shot("panel");

        // Beside it, and not on this computer.
        t.keys("cmd-alt-s");
        t.click("side-input");
        t.type_text("Why?");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        assert_eq!(t.core.calls("terminal.run")[0]["on"], "box");

        // A new session starts here, in a folder there is here.
        let folder = t.home.join("work").to_string_lossy().into_owned();
        t.keys("cmd-n");
        assert_eq!(t.app(|app, _| app.new_chat_cwd.clone()), folder);
    });
}

#[test]
fn a_session_keeps_the_name_it_is_given_until_that_is_taken_back() {
    e2e(two_sessions, |t| {
        let title = |t: &mut E2e| {
            let panes = |app: &KarasApp| app.sessions.snapshot().panes.clone();
            let panes = t.app(|app, _| panes(app));
            panes.iter().find(|p| p.address == "t2").unwrap().conversation_title()
        };
        let own = title(t);
        let rename = |t: &mut E2e, name: &str| {
            t.hover("sb-pane-hc:t2");
            t.press(MouseButton::Right, 1);
            t.release(MouseButton::Right, 1);
            t.click("sb-ctx-rename");
            t.bounds("rename-session-card");
            t.run(400);
            // The old name is selected, so typing replaces it.
            t.keys("backspace");
            t.type_text(name);
            t.shot("rename");
            t.keys("enter");
            t.until("the dialog to go", |t| !t.sees("rename-session-card"));
        };
        rename(t, "Release work");
        assert_eq!(title(t), "Release work");
        let label = json!({ "terminal": "t2", "labels": { "karas.title": "Release work" } });
        t.until("the core to know", |t| t.core.calls("terminal.label").contains(&label));
        rename(t, "");
        t.until("its own name", |t| title(t) == own);
    });
}

#[test]
fn closing_a_session_asks_and_then_ends_it() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.hover("sb-pane-hc:t2");
        t.click("sb-pane-x-hc:t2");
        t.click("close-session-cancel");
        t.until("the question to go", |t| !t.sees("close-session-card"));
        assert!(t.core.calls("terminal.kill").is_empty());

        t.hover("sb-pane-hc:t2");
        t.click("sb-pane-x-hc:t2");
        t.bounds("close-session-card");
        t.keys("enter");
        t.until("the session to go", |t| t.row("t2").is_none());
        assert_eq!(t.core.calls("terminal.kill"), [json!({ "terminal": "t2" })]);
        assert!(t.is_open("t1"));

        // One that is left in order goes too, and nothing of it stays open.
        t.core.exit("t1", 0);
        t.until("the ended session to go", |t| t.row("t1").is_none());
        t.until("its conversation to go", |t| !t.text().contains("First answer."));
    });
}

#[test]
fn a_bot_is_talked_to_right_away_and_its_first_message_starts_its_session() {
    e2e(two_sessions, |t| {
        let bot = add_bot(t);
        t.click(&format!("sb-bot-{bot}"));
        t.until("the bot's page", |t| t.app(|app, _| app.active_pane_id.is_none()));
        assert!(t.sees("composer-input") && t.core.calls("terminal.run").is_empty());

        t.click("cmp-model-btn");
        t.click("mdl-opt-1");
        t.send("Tell me about rain.");
        t.until("its session", |t| t.is_open("t3"));
        let argv = t.core.calls("terminal.run")[0]["argv"].clone();
        let argv: Vec<_> = argv.as_array().unwrap().iter().filter_map(|a| a.as_str()).collect();
        assert_eq!(argv[..3], ["omp", "--model", "fake/small"]);
        assert_eq!(argv.last(), Some(&"Tell me about rain."));
        t.until_text("Tell me about rain.");
        t.core.reply("t3", "It falls, again.");
        t.until_text("It falls, again.");

        // It belongs to the bot, not among the chats, and a click comes back to it.
        assert!(t.row("t3").is_none());
        t.open_session("t1");
        t.click(&format!("sb-bot-{bot}"));
        t.until_text("It falls, again.");
        t.send("More.");
        t.until_text("More.");
        t.run(1200);
        assert_eq!(t.bounds("sb-active-row"), t.bounds(&format!("sb-bot-{bot}")));
        assert_eq!(t.core.calls("terminal.run").len(), 1);
    });
}

/// A bot at work in `t3`. Returns its id.
pub(super) fn working_bot(t: &mut E2e) -> String {
    let bot = add_bot(t);
    t.click(&format!("sb-bot-{bot}"));
    t.send("Tell me about rain.");
    t.until("its session", |t| t.is_open("t3"));
    t.core.reply("t3", "It falls, again.");
    t.until_text("It falls, again.");
    bot
}

pub(super) fn words(run: &serde_json::Value) -> Vec<String> {
    run["argv"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect()
}

#[test]
fn what_a_bot_starts_is_listed_under_it_until_it_is_moved_to_the_chats() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        let fold = format!("sb-bot-exp-{bot}");
        assert!(!t.sees(&fold));
        // As with `hc run`: Karas only learns who started it.
        let workers = [t.core.add_child("t3", "claude", "gamma"), t.core.add_child("t3", "omp", "gamma")];
        t.until("both, though the bot was folded", |t| workers.iter().all(|w| t.row(w).is_some()));
        // The rows glide to their places.
        t.run(600);
        let bot_row = t.bounds(&format!("sb-bot-{bot}"));
        let chats = t.bounds("sb-chats-new-btn");
        for worker in &workers {
            let row = t.row(worker).unwrap();
            let row = t.bounds(&row);
            assert!(row.top() >= bot_row.bottom() && row.bottom() <= chats.top());
        }
        t.shot("workers");

        let row = t.row(&workers[0]).unwrap();
        t.hover(&row);
        t.press(MouseButton::Right, 1);
        t.release(MouseButton::Right, 1);
        t.click("sb-ctx-out");
        let in_chats = |t: &mut E2e| {
            let row = t.row(&workers[0]).unwrap();
            t.bounds(&row).top() > t.bounds("sb-chats-new-btn").bottom()
        };
        t.until("it among the chats", in_chats);
        // Nothing the core tells of it later brings it back, nor does the bot's next worker.
        t.core.reply(&workers[0], "Done.");
        let next = t.core.add_child("t3", "omp", "gamma");
        t.until("the next worker", |t| t.row(&next).is_some());
        t.run(1200);
        assert!(in_chats(t));
        t.shot("moved");
        t.click(&fold);
        t.until("the workers to fold away", |t| t.row(&workers[1]).is_none() && t.row(&next).is_none());
        assert!(in_chats(t));
        // It is written down, so a Karas that starts later leaves it there, too.
        let file = karas_core::workspace::load_workspace().unwrap().0;
        let record = file.sessions.iter().find(|s| s.address == workers[0]).unwrap();
        assert_eq!(record.owner, "");
    });
}

#[test]
fn a_bots_workers_stand_by_what_they_are_up_to_and_stay_while_they_are() {
    e2e(two_sessions, |t| {
        working_bot(t);
        let workers: Vec<String> = (0..5).map(|_| t.core.add_child("t3", "omp", "gamma")).collect();
        let now = chrono::Utc::now().timestamp_millis();
        let does = |t: &E2e, n: usize, status: serde_json::Value, minutes_ago: i64| {
            t.core.set(&workers[n], "status", status);
            t.core.set(&workers[n], "status_ms", json!(now - minutes_ago * 60_000));
        };
        does(t, 0, json!({ "state": "working" }), 30);
        does(t, 1, json!({ "state": "done" }), 20);
        does(t, 2, json!({ "state": "blocked", "kind": "approval" }), 50);
        does(t, 3, json!({ "state": "working" }), 10);
        does(t, 4, json!({ "state": "done" }), 5);
        let asks = format!("sb-need-hc:{}", workers[2]);
        t.until("the one that asks", |t| t.sees(&asks));
        // The rows glide to their places.
        t.run(600);
        // Else it would show among the chats, too.
        t.click("sb-ws-chip-alpha");
        t.until("the chats of alpha", |t| {
            t.app(|app, _| app.selected_workspace.as_deref() == Some("alpha"))
        });
        let order = |t: &E2e| -> Vec<usize> {
            let top = |n: usize| {
                let row = t.row(&workers[n]).and_then(|row| t.find(&row));
                row.map_or(f32::MAX, |at| f32::from(at.top()))
            };
            let mut all: Vec<usize> = (0..workers.len()).collect();
            all.sort_by(|a, b| top(*a).total_cmp(&top(*b)));
            all
        };
        t.until("them in order", |t| order(t) == [2, 3, 0, 4, 1]);

        // What one says while it works doesn't move it.
        t.core.set(&workers[0], "title", json!("Halfway there"));
        t.core.say(&workers[0], "Halfway there.");
        t.core.set(&workers[0], "status", json!({ "state": "working" }));
        t.until("its new title", |t| t.app(|app, _| {
            app.sessions.snapshot().panes.iter().any(|p| p.title == "Halfway there")
        }));
        t.run(600);
        assert_eq!(order(t), [2, 3, 0, 4, 1]);
        t.shot("in-order");

        // One that starts to work goes to the front of those, and doesn't jump there.
        t.core.set(&workers[1], "status", json!({ "state": "working" }));
        let row = format!("sb-work-hc:{}", workers[1]);
        t.until("it at work", |t| t.sees(&row));
        let mut tops = vec![f64::from(t.bounds(&row).top())];
        for _ in 0..40 {
            t.run(16);
            tops.push(f64::from(t.bounds(&row).top()));
        }
        assert_glides(&tops, "the row");
        assert_eq!(order(t), [2, 1, 3, 0, 4]);
    });
}

#[test]
fn a_worker_joins_its_bot_in_herdr_and_keeps_its_model() {
    e2e(two_sessions, |t| {
        working_bot(t);
        t.core.append("t3", json!({
            "type": "thinking_level_change", "thinkingLevel": "low", "configured": "auto",
        }));
        t.core.set("t3", "labels", json!({ "herdr.space": "sp1", "herdr.tab": "tb1" }));
        // This process is the test's own.
        unsafe { std::env::set_var("HC_TERMINAL_ID", "t3") };
        let start = |args: &[&str]| {
            let args = ["run", "alpha"].iter().chain(args).map(|a| a.to_string()).collect::<Vec<_>>();
            karas_core::workspace_cli::run(&args)
        };
        let said = start(&["Fix the roof."]).unwrap();
        assert!(said.contains("t4") && said.contains("fake/large"), "{said}");
        start(&["--model", "fake/small", "--effort", "high", "Paint it."]).unwrap();
        start(&["--agent", "claude", "Look at it."]).unwrap();
        t.until("the workers under the bot", |t| ["t4", "t5", "t6"].iter().all(|w| t.row(w).is_some()));
        t.app(|app, _| {
            let bot = &app.workspace.bots[0].id;
            assert_eq!(app.partition.worker_panes_by_bot[bot], ["hc:t4", "hc:t5", "hc:t6"]);
        });

        let runs = t.core.calls("terminal.run");
        for run in &runs[1..] {
            assert_eq!((&run["parent"], &run["outlive_parent"]), (&json!("t3"), &json!(true)));
            // The space, but a tab of its own.
            assert_eq!(run["labels"]["herdr.space"], "sp1");
            assert!(run["labels"]["herdr.tab"].is_null());
            assert!(words(run).last().unwrap().contains("hc send t3 "));
        }
        assert_eq!(words(&runs[1])[..5], ["omp", "--model", "fake/large", "--thinking", "auto"]);
        assert_eq!(words(&runs[2])[..5], ["omp", "--model", "fake/small", "--thinking", "high"]);
        assert!(!words(&runs[3]).contains(&"--model".to_string()));

        // Only the bot is told to lead, after what the user wrote for it.
        let told = core::note_of(&runs[0]);
        assert!(told.starts_with("Answer in rhymes.\n\n") && told.contains("workers do the work"));
        assert!(!core::note_of(&runs[1]).contains("workers do the work"));
        for note in std::fs::read_dir(t.home.join("config/notes")).unwrap() {
            let mode = note.unwrap().metadata().unwrap().permissions();
            assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777, 0o600);
        }
        // The core starts omp again after a loss only if none of its options has several lines, and
        // the task is no option.
        for run in runs.iter().filter(|run| words(run)[0] == "omp") {
            assert_eq!(run["keep"], true);
            let words = words(run);
            assert!(!words[..words.len() - 1].iter().any(|w| w.contains('\n')));
        }

        // Rather than with another model than the bot's.
        std::fs::remove_dir_all(t.home.join(".omp")).unwrap();
        assert!(start(&["And now?"]).unwrap_err().to_string().contains("--model"));
        assert_eq!(t.core.calls("terminal.run").len(), 4);
    });
}

#[test]
fn a_worker_gets_the_model_of_the_conversation_its_bot_is_in_not_of_an_earlier_one() {
    e2e(two_sessions, |t| {
        let folder = t.home.join(".omp/agent/sessions/-work");
        std::fs::create_dir_all(&folder).unwrap();
        let write = |id: &str, model: &str| {
            let head = json!({ "type": "session", "version": 3, "id": id, "cwd": t.home.join("work") });
            let set = json!({ "type": "model_change", "id": "m", "model": model });
            let file = folder.join(format!("2026-12-27T08-11-01-002Z_{id}.jsonl"));
            std::fs::write(&file, format!("{head}\n{set}\n")).unwrap();
            file
        };
        let (before, now) =
            ("01a2b29d-cb13-7540-8cf3-000000000001", "01a2ac40-da0a-72cc-adcc-000000000002");
        write(before, "fake/small");
        let omp = Holder::of(&write(now, "fake/large"));
        let bot = t.core.add_session("omp", "work");
        t.core.set(&bot, "labels", json!({ "alma.session": format!("omp:id:{before}") }));
        t.core.set(&bot, "foreground", json!({ "name": "omp", "argv": ["omp"], "pid": omp.0.id() }));
        // This process is the test's own.
        unsafe { std::env::set_var("HC_TERMINAL_ID", &bot) };
        let said = karas_core::workspace_cli::run(&["run", "alpha", "Go."].map(String::from)).unwrap();
        assert!(said.contains("fake/large"), "{said}");
    });
}

#[test]
fn a_prompt_that_would_be_changed_in_a_file_is_given_as_it_is() {
    e2e(two_sessions, |t| {
        let bot = add_bot(t);
        t.app(|app, cx| {
            app.change_workspace(cx, |file| file.bots[0].base_prompt = "Follow @~/rules.md.".into());
        });
        t.click(&format!("sb-bot-{bot}"));
        t.send("Hello.");
        t.until("its session", |t| t.is_open("t3"));
        let run = words(&t.core.calls("terminal.run")[0]);
        assert!(run.iter().any(|w| w.starts_with("Follow @~/rules.md.\n\n")));
    });
}

#[test]
fn what_is_written_to_a_bot_is_kept_until_its_session_starts() {
    e2e(two_sessions, |t| {
        let bot = format!("sb-bot-{}", add_bot(t));
        t.click(&bot);
        t.click("composer-input");
        t.type_text("half a thought");
        t.open_session("t1");
        assert_eq!(typed(t), "");
        t.click(&bot);
        assert_eq!(typed(t), "half a thought");

        t.core.fail_next("terminal.run", "no such program");
        t.click("composer-input");
        t.keys("enter");
        t.until("the try", |t| t.core.calls("terminal.run").len() == 1);
        t.until("the text to come back", |t| typed(t) == "half a thought");
        t.keys("enter");
        t.until("its session", |t| t.is_open("t3"));
        assert_eq!(typed(t), "");
    });
}

#[test]
fn a_bot_gets_an_animal_or_a_picture_as_its_avatar() {
    e2e(two_sessions, |t| {
        let bot = add_bot(t);
        let row = format!("sb-bot-{bot}");
        let face = |t: &mut E2e| {
            t.move_to(point(px(700.0), px(5.0)), None);
            t.run(400);
            let row = t.bounds(&row);
            t.picture_of(Bounds::new(row.origin, size(px(32.0), row.size.height)))
        };
        let first = face(t);
        assert!(colours(&first) > 12, "no animal is drawn");

        t.hover(&row);
        t.click(&format!("sb-bot-edit-{bot}"));
        t.bounds("bot-photo");
        assert_eq!(t.all("bot-pre-").len(), 19);
        t.click("bot-pre-J1");
        t.click("bot-col-#1f2126");
        t.run(300);
        t.shot("choosing");
        t.click("bot-save-btn");
        t.until("the editor to close", |t| !t.sees("bot-modal-card"));
        assert!(difference(&first, &face(t)) > 300);
        let saved = std::fs::read_to_string(t.home.join("config/workspace.json")).unwrap();
        assert!(saved.contains("\"J1\"") && saved.contains("#1f2126"));

        // The next one starts with another animal.
        t.click("sb-new-bot-btn");
        t.type_text("Bea");
        t.keys("enter");
        t.until("the bot", |t| t.app(|app, _| app.workspace.bots.len()) == 2);
        let animals = t.app(|app, _| [0, 1].map(|i| app.workspace.bots[i].mascot.clone()));
        assert_eq!(animals, ["J1", "A1"]);
    });
}

#[test]
fn everything_new_is_made_in_the_same_kind_of_dialog() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        let kinds = [("sb-new-bot-btn", "bot-modal"), ("sb-chats-new-btn", "new-chat")];
        let [bots, chats] = kinds.map(|(open, _)| t.bounds(open));
        assert!(bots.left() == chats.left() && bots.size == chats.size);

        let mut places = Vec::new();
        for (open, dialog) in kinds {
            t.click(open);
            t.run(700);
            let card = t.bounds(&format!("{dialog}-card"));
            let cross = t.bounds(&format!("{dialog}-close"));
            places.push((card.left(), card.size.width, card.right() - cross.right(), cross.top() - card.top()));
            t.shot(dialog);
            // The session stays where it is, under the dialog.
            assert!(t.is_open("t1") && t.sees("composer-input"));
            t.click(&format!("{dialog}-close"));
            t.until("the dialog to go", |t| !t.sees(&format!("{dialog}-card")));
            t.click(open);
            t.bounds(&format!("{dialog}-card"));
            t.keys("escape");
            t.until("the dialog to go", |t| !t.sees(&format!("{dialog}-card")));
        }
        assert!(places.iter().all(|p| *p == places[0]), "{places:?}");

        // The first field has the keyboard, and Enter creates.
        t.click("sb-new-bot-btn");
        t.type_text("Bea");
        t.keys("enter");
        t.until("the bot", |t| !t.app(|app, _| app.workspace.bots.is_empty()));
        t.until("the dialog to go", |t| !t.sees("bot-modal-card"));
    });
}

#[test]
fn new_sessions_start_from_every_entry() {
    e2e(two_sessions, |t| {
        for (runs, open) in ["sb-new-chat-btn", "sb-chats-new-btn"].iter().enumerate() {
            t.click(open);
            t.bounds("new-chat-card");
            t.keys("enter");
            let address = format!("t{}", runs + 3);
            t.until("the new session", |t| t.is_open(&address));
            t.until("the picker to go", |t| !t.sees("new-chat-card"));
            assert_eq!(t.core.calls("terminal.run").len(), runs + 1);
        }
        t.send("Begin.");
        t.until_text("Begin.");
        t.keys("cmd-n");
        t.bounds("new-chat-card");
        t.keys("escape");
        t.until("the picker to go", |t| !t.sees("new-chat-card"));
        assert_eq!(t.core.calls("terminal.run").len(), 2);
    });
}

#[test]
fn a_new_session_shows_its_empty_page_and_never_another_conversation() {
    e2e(two_sessions, |t| {
        // An old conversation in the same folder that never got a title.
        let old = t.home.join(".omp/agent/sessions/-alpha/old.jsonl");
        let message = |role: &str, text: &str| {
            json!({ "type": "message", "message": { "role": role, "content": [{ "type": "text", "text": text }] } })
        };
        let lines = [
            json!({ "type": "title", "title": "" }),
            json!({ "type": "session", "id": "old", "timestamp": "2026-12-20T08:00:00.000Z" }),
            message("user", "Good morning"),
            message("assistant", "What shall we do today?"),
        ];
        std::fs::write(old, lines.map(|line| format!("{line}\n")).concat()).unwrap();
        t.open_session("t1");
        t.until_text("First answer.");
        t.click("sb-new-chat-btn");
        t.bounds("new-chat-card");

        let enter = Keystroke::parse("enter").unwrap();
        t.window(|window, cx| window.dispatch_keystroke(enter, cx));
        let start = Instant::now();
        while !t.is_open("t3") {
            assert!(start.elapsed() < PATIENCE, "no new session");
            step(t, 4);
        }
        let mut place = None;
        let mut watch = |t: &mut E2e, when: &str| {
            for frame in 0..40 {
                let text = t.text();
                let others = ["Good morning", "What shall", "First answer.", "Busy"];
                assert!(!others.iter().any(|other| text.contains(other)), "{when}, frame {frame}: {text}");
                assert!(t.sees("empty-title"), "{when}, frame {frame}: a blank page");
                let card = t.find("composer-card").expect("the composer is never gone");
                assert_eq!(*place.get_or_insert(card), card, "{when}, frame {frame}: the composer moved");
                step(t, 10);
                // What the core tells comes in on the way.
                std::thread::sleep(Duration::from_millis(3));
            }
        };
        watch(t, "at first");
        // As omp calls a conversation without a title.
        t.core.set("t3", "title", json!("π: alpha"));
        watch(t, "with its folder as title");
        // The one beside it is at work.
        t.core.say("t1", "Busy.");
        watch(t, "beside one at work");
        t.core.set("t3", "labels", json!({ "karas.session": "omp:id:own" }));
        watch(t, "with its id");
        t.shot("new");
        t.core.set("t3", "labels", json!({}));
        t.send("Begin.");
        t.core.reply("t3", "With what?");
        t.until_text("With what?");
        assert!(t.text().contains("Begin."));
    });
}

#[test]
fn row_actions_show_under_the_mouse_without_covering_each_other() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.core.set("t2", "title", json!("A title much longer than the sidebar is wide"));
        t.run(1200);
        t.hover("sb-pane-hc:t2");
        t.run(300);
        t.shot("hovered");
        let row = t.bounds("sb-pane-hc:t2");
        let actions = ["pin", "mute", "x"].map(|a| t.bounds(&format!("sb-pane-{a}-hc:t2")));
        for pair in actions.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{actions:?}");
        }
        assert!(actions.iter().all(|a| row.contains(&a.center()) && a.right() <= row.right()));
        // The title ends before them.
        let end_of_title = t.bounds("sb-pane-trailing-hc:t2").left();
        assert!(end_of_title <= actions[0].left(), "{end_of_title:?} {actions:?}");

        t.click("sb-pane-pin-hc:t2");
        t.until("the pinned row on top", |t| {
            let y = |id: &str| t.row(id).and_then(|row| t.find(&row)).map(|b| b.origin.y);
            y("t2") < y("t1")
        });
        // Pinning isn't opening.
        assert!(t.is_open("t1"));
    });
}

#[test]
fn workspaces_filter_the_chats_and_take_sessions_from_outside() {
    e2e(two_sessions, |t| {
        let chips = t.all("sb-ws-chip-");
        assert!(chips.len() >= 3, "{chips:?}");
        let alpha = chips.iter().find(|c| c.ends_with("alpha")).unwrap().clone();
        t.click(&alpha);
        t.until("only its sessions", |t| t.row("t1").is_some() && t.row("t2").is_none());

        // What a bot or a session does with `Karas workspace`.
        let karas = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            karas_core::workspace_cli::run(&args).unwrap();
        };
        karas(&["add", "alpha", "t2"]);
        t.until("the session put in it", |t| t.row("t2").is_some());
        karas(&["create", "Release"]);
        t.until("the new workspace", |t| t.sees("sb-ws-chip-Release"));
        karas(&["add", "Release", "t1"]);
        t.click("sb-ws-chip-Release");
        t.until("only what was put in it", |t| t.row("t1").is_some() && t.row("t2").is_none());
    });
}

#[test]
fn an_empty_session_has_its_composer_in_the_middle_until_something_is_sent() {
    let one = |core: &FakeCore| {
        core.add_session("omp", "alpha");
    };
    e2e(one, |t| {
        t.open_session("t1");
        t.bounds("empty-title");
        t.run(900);
        let window = t.bounds("karas-root-window");
        let card = t.bounds("composer-card");
        assert!((card.center().y - window.center().y).abs() < px(80.0), "{card:?}");
        assert!(card.size.width < px(700.0), "{card:?}");

        // Its menus have room there too.
        t.click("cmp-model-btn");
        let menu = t.bounds("composer-model-popover");
        t.run(400);
        assert!(menu.top() > px(50.0) && menu.bottom() <= card.top(), "{menu:?}");
        t.click("cmp-model-btn");
        t.until("a second press to close it", |t| !t.sees("composer-model-popover"));

        t.click("composer-input");
        t.type_text("Hello");
        t.keys("enter");
        t.until("the composer at the bottom", |t| {
            t.find("composer-card").is_some_and(|card| card.bottom() > window.bottom() - px(60.0))
        });
    });
}

/// Does `act`, and watches the composer go where it belongs then, frame by frame.
#[track_caller]
fn assert_composer_glides(t: &mut E2e, what: &str, act: impl FnOnce(&mut E2e)) {
    let edges = |t: &mut E2e| {
        let card = t.find("composer-card").expect("the composer is never gone");
        (f64::from(card.bottom()), f64::from(card.size.width))
    };
    let mut seen = vec![edges(t)];
    act(t);
    seen.push(edges(t));
    for _ in 0..90 {
        step(t, 10);
        // What the core tells comes in on the way.
        std::thread::sleep(Duration::from_millis(3));
        seen.push(edges(t));
    }
    let (bottoms, widths): (Vec<_>, Vec<_>) = seen.into_iter().unzip();
    assert_glides(&bottoms, &format!("{what}: the bottom"));
    assert_glides(&widths, &format!("{what}: the width"));
}

fn give_file(t: &mut E2e, name: &str) {
    let file = t.home.join(name);
    std::fs::write(&file, "text").unwrap();
    t.app(|app, cx| app.attach_files(vec![file], cx));
    t.until("the file", |t| t.app(|app, _| app.attachments.iter().any(|a| a.name == name)));
}

fn attached(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| app.attachments.iter().map(|a| a.name.clone()).collect())
}

fn waiting(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| app.queue_view().waiting.into_iter().map(|q| q.text).collect())
}

#[test]
fn the_composer_glides_down_with_the_first_message() {
    let two = |core: &FakeCore| {
        core.add_session("omp", "alpha");
        core.add_session("omp", "beta");
    };
    e2e(two, |t| {
        t.open_session("t1");
        t.bounds("empty-title");
        t.run(700);
        t.click("composer-input");
        t.type_text("Hello");
        assert_composer_glides(t, "sent", |t| t.keys("enter"));
        t.until_text("Hello");

        // The same for one with a file, and for what is typed on the way.
        t.open_session("t2");
        t.bounds("empty-title");
        t.run(700);
        give_file(t, "plan.txt");
        t.click("composer-input");
        t.type_text("Read it");
        t.run(300);
        assert_composer_glides(t, "sent with a file", |t| {
            t.keys("enter");
            t.type_text("Next");
        });
        assert_eq!((typed(t).as_str(), attached(t).len()), ("Next", 0));
        t.core.reply("t2", "Read.");
        t.until_text("Read.");
        assert_eq!(typed(t), "Next");
    });
}

#[test]
fn a_first_message_from_a_phone_leaves_what_is_in_the_composer() {
    let one = |core: &FakeCore| {
        core.add_session("omp", "alpha");
    };
    e2e(one, |t| {
        t.open_session("t1");
        t.bounds("empty-title");
        give_file(t, "draft.txt");
        t.click("composer-input");
        t.type_text("a draft");
        t.run(700);
        assert_composer_glides(t, "sent by a phone", |t| {
            t.app(|app, _| {
                for text in ["one", "two"] {
                    app.outbox.post("t1", Queued::new(text.into(), Vec::new())).unwrap();
                }
            });
            t.until("the first to go", |t| t.core.calls("terminal.send").len() == 1);
        });
        t.until("the other to wait", |t| waiting(t) == ["two"]);
        assert_eq!(typed(t), "a draft");
        assert_eq!(attached(t), ["draft.txt"]);
        assert_eq!(t.all("att-chip-").len(), 1);
        t.shot("after");

        t.core.reply("t1", "Did one.");
        t.until("the other to go", |t| waiting(t).is_empty());
        assert_eq!((typed(t).as_str(), attached(t).len()), ("a draft", 1));
    });
}

#[test]
fn the_composer_comes_back_with_a_first_message_that_was_not_sent() {
    let one = |core: &FakeCore| {
        core.add_session("omp", "alpha");
    };
    e2e(one, |t| {
        t.open_session("t1");
        t.bounds("empty-title");
        give_file(t, "plan.txt");
        t.core.fail_next("terminal.send", "it is gone");
        t.click("composer-input");
        t.type_text("Hello");
        t.keys("enter");
        t.until("the message back", |t| typed(t) == "Hello");
        t.run(900);
        assert_eq!(attached(t), ["plan.txt"]);
        let (card, window) = (t.bounds("composer-card"), t.bounds("karas-root-window"));
        assert!((card.center().y - window.center().y).abs() < px(110.0), "{card:?}");
    });
}

#[test]
fn the_composer_glides_down_while_a_bot_starts() {
    e2e(two_sessions, |t| {
        let bot = add_bot(t);
        t.click(&format!("sb-bot-{bot}"));
        t.bounds("empty-title");
        t.run(900);
        t.click("composer-input");
        t.type_text("Hello");
        assert_composer_glides(t, "sent to a bot", |t| t.keys("enter"));
        t.until("its session", |t| t.is_open("t3"));
        t.until_text("Hello");
    });
}

#[test]
fn everything_offered_while_typing_is_in_sight() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        for n in 0..9 {
            std::fs::write(t.home.join(format!("alpha/note{n}.md")), "").unwrap();
        }
        t.click("composer-input");
        for (typed, row, count) in [("/", "slash-cmd-", 9), ("@note", "file-mention-", 8)] {
            t.type_text(typed);
            t.bounds(&format!("{row}0"));
            t.run(500);
            for n in 0..count {
                let height = t.bounds(&format!("{row}{n}")).size.height;
                assert!(height > px(29.0), "{row}{n} is cut off: {height:?}");
            }
            t.keys("cmd-a backspace");
        }
    });
}

#[test]
fn the_menu_of_a_session_far_down_is_whole() {
    let many = |core: &FakeCore| {
        for _ in 0..22 {
            let address = core.add_session("omp", "alpha");
            core.set(&address, "turn", json!(1));
        }
    };
    e2e(many, |t| {
        add_bot(t);
        t.run(600);
        let window = t.bounds("karas-root-window");
        let rows = t.all("sb-pane-hc:").into_iter().filter_map(|id| Some((t.find(&id)?.center(), id)));
        let low = rows.filter(|(at, _)| at.y < window.bottom() - px(70.0));
        let (_, last) = low.max_by(|(a, _), (b, _)| a.y.partial_cmp(&b.y).unwrap()).unwrap();
        t.hover(&last);
        t.press(MouseButton::Right, 1);
        t.release(MouseButton::Right, 1);
        t.bounds("sb-ctx-popover");
        t.run(500);
        let (menu, close) = (t.bounds("sb-ctx-popover"), t.bounds("sb-ctx-close"));
        // What is cut off doesn't count, so the room below the last row would be gone.
        assert!(menu.bottom() - close.bottom() > px(4.0), "{menu:?} {close:?}");
    });
}

#[test]
fn a_press_elsewhere_closes_the_menus_of_the_composer() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.until_text("First answer.");
        for (button, menu) in [
            ("cmp-model-btn", "composer-model-popover"),
            ("cmp-effort-btn", "composer-effort-popover"),
        ] {
            t.click(button);
            t.bounds(menu);
            let words = t.text_bounds("First answer.").center();
            t.click_at(words);
            t.until("the menu to close", |t| !t.sees(menu));
        }
    });
}

#[test]
fn the_palette_keeps_what_the_arrows_pick_in_sight() {
    e2e(two_sessions, |t| {
        t.keys("cmd-shift-p");
        t.until("its entries", |t| !t.all("pal-item-0-").is_empty());
        t.run(400);
        let first = t.all("pal-item-0-").pop().unwrap();
        let last = t.all("pal-item-23-").pop().unwrap();
        assert!(t.sees(&first) && !t.sees(&last));
        t.keys("up");
        t.until("the last one", |t| t.sees(&last) && !t.sees(&first));
        t.keys("down");
        t.until("the first one again", |t| t.sees(&first) && !t.sees(&last));
    });
}

#[test]
fn switching_sessions_keeps_what_is_written_in_each() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("composer-input");
        t.type_text("for one");
        t.open_session("t2");
        assert_eq!(typed(t), "");
        t.type_text("for two");
        t.keys("cmd-alt-down");
        t.until("the other session", |t| t.is_open("t1"));
        assert_eq!(typed(t), "for one");
        t.keys("cmd-[");
        t.until("the session before", |t| t.is_open("t2"));
        assert_eq!(typed(t), "for two");
        // Everything of the last one is gone at once.
        assert!(!t.text().contains("First answer."));

        t.until("the drafts on disk", |t| {
            let saved = std::fs::read_to_string(t.home.join("config/drafts.json"));
            saved.is_ok_and(|s| s.contains("for one") && s.contains("for two"))
        });
    });
}

#[test]
fn a_failed_turn_needs_attention_and_a_working_one_is_shown_working() {
    e2e(two_sessions, |t| {
        t.core.record("t1", json!({
            "role": "assistant", "content": [], "stopReason": "error",
            "errorMessage": "the provider said no",
        }));
        t.until("the failed session among those that need the user", |t| t.sees("sb-need-hc:t1"));
        t.open_session("t1");
        t.until_text("the provider said no");

        t.core.set("t2", "status", json!({ "state": "working" }));
        t.until("the working session", |t| t.sees("sb-work-hc:t2"));
        t.open_session("t2");
        t.click("cmp-stop-btn");
        t.until("the stop", |t| t.core.calls("terminal.interrupt").len() == 1);
    });
}

#[test]
fn what_a_bot_is_doing_shows_at_the_end_of_its_row_as_for_a_session() {
    use karas_core::workspace::{KarasBot, KarasProfileSession};

    const LONG: &str = "A name much longer than the sidebar is wide";
    // The first four are the bots' own. The next two work for the last two bots.
    let seven = |core: &FakeCore| {
        for n in 0..7 {
            let address = core.add_session("omp", "work");
            let state = if (4..6).contains(&n) { "done" } else { "working" };
            core.set(&address, "status", json!({ "state": state }));
        }
    };
    e2e(seven, |t| {
        let bots = [("a", "Ann"), ("b", LONG), ("c", "Cleo"), ("d", LONG)];
        t.app(|app, cx| {
            app.change_workspace(cx, |wf| {
                for (n, (id, name)) in bots.into_iter().enumerate() {
                    wf.bots.push(KarasBot { id: id.into(), name: name.into(), ..Default::default() });
                    wf.sessions.push(KarasProfileSession::of_bot(id, "", true, &format!("t{}", n + 1)));
                    if n >= 2 {
                        let worker = format!("t{}", n + 3);
                        wf.sessions.push(KarasProfileSession::of_bot(id, "", false, &worker));
                    }
                }
            });
        });
        t.until("the bots at work", |t| t.all("sb-bot-status-").len() == 4 && t.sees("sb-work-hc:t7"));
        t.run(1200);
        t.shot("resting");
        let end = t.bounds("sb-pane-trailing-hc:t7").right();
        let near = |a: Pixels, b: Pixels| (a - b).abs() < px(0.6);
        for (bot, _) in bots {
            let status = t.bounds(&format!("sb-bot-status-{bot}"));
            let count = t.find(&format!("sb-bot-exp-{bot}"));
            assert_eq!(count.is_some(), ["c", "d"].contains(&bot));
            match count {
                None => assert!(near(status.right(), end), "{bot}: {status:?} doesn't end at {end:?}"),
                Some(count) => {
                    let gap = count.left() - status.right();
                    assert!(gap >= px(0.0) && gap <= px(4.0), "{bot}: {gap:?} before the number");
                    assert!(near(count.right(), end));
                }
            }
        }

        for (bot, _) in bots {
            let status = t.bounds(&format!("sb-bot-status-{bot}"));
            t.hover(&format!("sb-bot-{bot}"));
            t.run(300);
            t.shot(&format!("hovered-{bot}"));
            let row = t.bounds(&format!("sb-bot-{bot}"));
            let [new, edit] = ["neww", "edit"].map(|a| t.bounds(&format!("sb-bot-{a}-{bot}")));
            assert!(new.right() <= edit.left() && edit.right() <= row.right(), "{new:?} {edit:?}");
            if let Some(count) = t.find(&format!("sb-bot-exp-{bot}")) {
                assert!(edit.right() <= count.left(), "{edit:?} {count:?}");
            }
            // The name ends before them, and nothing jumps.
            assert!(t.bounds(&format!("sb-bot-trailing-{bot}")).left() <= new.left());
            assert_eq!(t.bounds(&format!("sb-bot-status-{bot}")), status);
        }
    });
}

#[test]
fn the_sidebar_folds_away_smoothly_and_comes_back() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        let left = |t: &mut E2e, id: &str| t.find(id).unwrap().left();
        t.bounds("chat-feed-scroll");
        t.run(300);
        let marks = ["chat-feed-scroll", "hdr-nav-back"];
        let open = marks.map(|id| left(t, id));
        let toggle = t.bounds("sb-toggle-btn");
        // What is right of the sidebar only ever moves one way, without a jump, and the button
        // stays under the mouse.
        for way in [-1.0, 1.0] {
            let mut last = marks.map(|id| left(t, id));
            t.click("sb-toggle-btn");
            for _ in 0..45 {
                t.run(16);
                assert_eq!(t.bounds("sb-toggle-btn"), toggle);
                let now = marks.map(|id| left(t, id));
                for ((id, now), last) in marks.iter().zip(now).zip(last) {
                    assert!(f32::from(now - last) * way >= -0.5, "{id}: {now:?} after {last:?}");
                }
                last = now;
            }
            if way < 0.0 {
                assert!(last[0] < px(40.0), "{last:?}");
                assert!(last[1] > toggle.right() && last[1] < open[1] - px(100.0), "{last:?}");
                t.shot("folded");
            }
        }
        let back = marks.map(|id| left(t, id));
        assert!(back.iter().zip(open).all(|(b, o)| (*b - o).abs() < px(1.0)), "{back:?} {open:?}");
    });
}
