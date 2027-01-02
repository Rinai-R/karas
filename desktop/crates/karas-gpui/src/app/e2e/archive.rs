//! Workers that are put away and come back.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;

use karas_core::bots::workspace::{KarasProfileSession, load_workspace, update_workspace};
use karas_core::review::review_drafts::ReviewDraft;
use karas_core::sessions::outbox::Queued;
use serde_json::{Value, json};

use super::sessions::{two_sessions, working_bot, words};
use super::*;

const HOUR: i64 = 3_600_000;

/// Stands for an agent that runs nothing. It ends with the test, whose pipe it reads from.
pub(super) static AT_REST: LazyLock<Child> =
    LazyLock::new(|| Command::new("/bin/cat").stdin(Stdio::piped()).spawn().unwrap());

/// A worker of the bot in `t3` that did something `hours` ago.
pub(super) fn worker(t: &mut E2e, title: &str, hours: i64) -> String {
    let address = t.core.add_child("t3", "omp", "gamma");
    // A bot only unfolds for one it has just started, which it isn't anymore below.
    t.until("its row", |t| t.row(&address).is_some());
    t.core.reply(&address, &format!("{title}: done."));
    t.core.set(&address, "foreground", json!({ "name": "omp", "pid": AT_REST.id() }));
    t.core.set(&address, "title", json!(title));
    was_quiet(t, &address, hours);
    address
}

pub(super) fn was_quiet(t: &mut E2e, address: &str, hours: i64) {
    let at = chrono::Utc::now().timestamp_millis() - hours * HOUR;
    t.core.set(address, "created_ms", json!(at));
    t.core.set(address, "status_ms", json!(at));
    // Tells the window of that, too.
    let title = t.core.terminal(address)["title"].clone();
    t.core.set(address, "cwd", t.core.terminal(address)["cwd"].clone());
    t.core.set(address, "title", title);
    let id = format!("hc:{address}");
    t.until("it to be quiet", |t| {
        t.app(|app, _| app.sessions.snapshot().panes.iter().any(|p| p.id == id && p.last_active_ms == at))
    });
}

/// Looks for quiet ones as if the app had been open for long.
pub(super) fn look(t: &mut E2e) {
    t.app(|app, cx| {
        let long = Duration::from_secs(700);
        let wall = chrono::Utc::now().timestamp_millis() - long.as_millis() as i64;
        app.archive.steady = Default::default();
        app.archive.steady.is_steady(Instant::now() - long, wall);
        app.look_for_quiet(cx);
    });
}

/// Stands for an omp that has its Python kernel, which ran `started` and is done with it or not.
/// All of it ends with the test, whose pipe it reads from.
struct WithKernel(Child);

impl WithKernel {
    fn start(t: &mut E2e, name: &str, started: &str) -> Self {
        let dir = t.home.join(name);
        let kernel = dir.join("omp-python-runner-501/runner-k5.py");
        std::fs::create_dir_all(kernel.parent().unwrap()).unwrap();
        std::fs::write(&kernel, format!("{started}\nread line\n")).unwrap();
        std::fs::write(dir.join("dev-server"), "read line\n").unwrap();
        // What comes with the agent isn't its work, so the kernel is later than that.
        let agent = "sleep 5\nsh \"$1\" <&0 &\nsleep 1\necho up\nread line\n";
        let mut run = Command::new("/bin/sh");
        run.args(["-c", agent, "omp"]).arg(&kernel).current_dir(&dir);
        let mut agent = run.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut said = String::new();
        BufReader::new(agent.stdout.take().unwrap()).read_line(&mut said).unwrap();
        assert_eq!(said, "up\n");
        Self(agent)
    }

    fn is_in(&self, t: &E2e, address: &str) {
        t.core.set(address, "foreground", json!({ "name": "omp", "pid": self.0.id() }));
    }
}

impl Drop for WithKernel {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

fn record(address: &str) -> Option<KarasProfileSession> {
    let sessions = load_workspace().unwrap().0.sessions;
    sessions.into_iter().find(|s| s.address == address)
}

pub(super) fn is_archived(address: &str) -> bool {
    record(address).is_some_and(|s| s.kept().is_some())
}

/// The terminals something was typed into to have the agent leave, or that were ended.
pub(super) fn told_to_leave(t: &E2e) -> Vec<Value> {
    let calls = t.core.calls("terminal.keys").into_iter().chain(t.core.calls("terminal.kill"));
    let mut all: Vec<Value> = calls.map(|call| call["terminal"].clone()).collect();
    all.dedup();
    all
}

pub(super) fn menu(t: &mut E2e, address: &str, item: &str) {
    t.until("its row", |t| t.row(address).is_some());
    // The rows glide to their places.
    t.run(600);
    let row = t.row(address).unwrap();
    t.hover(&row);
    t.press(MouseButton::Right, 1);
    t.release(MouseButton::Right, 1);
    t.click(item);
}

/// Archives it by hand and opens it again to read. Returns the id of its record.
pub(super) fn archived_and_open(t: &mut E2e, bot: &str, address: &str) -> String {
    menu(t, address, "sb-ctx-archive");
    let line = format!("sb-archived-{bot}");
    t.until("it in the archive", |t| t.sees(&line) && t.row(address).is_none());
    t.click(&line);
    t.keys("enter");
    t.until("its conversation", |t| t.sees("archived-note"));
    record(address).unwrap().id
}

#[test]
fn only_quiet_workers_that_nothing_waits_for_are_archived() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        was_quiet(t, "t3", 90);
        was_quiet(t, "t1", 90);
        let quiet = worker(t, "Fix the roof", 30);
        let also = worker(t, "Paint the door", 25);
        let recent = worker(t, "Recent", 23);
        let pinned = worker(t, "Pinned", 30);
        let drafted = worker(t, "Drafted", 30);
        let open = worker(t, "Open", 30);
        t.app(|app, _| app.activity.toggle_pin(&format!("hc:{pinned}")));
        let queued = worker(t, "Queued", 30);
        let reviewed = worker(t, "Reviewed", 30);
        t.app(|app, _| {
            // As after a restart, when what waits isn't sent by itself.
            app.outbox.hold(&queued);
            let message = Queued { id: "q".into(), text: "Later".into(), ..Default::default() };
            app.outbox.post(&queued, message).unwrap();
            let draft = ReviewDraft { opinion: "Too steep".into(), ..Default::default() };
            app.reviews.drafts.insert(format!("hc:{reviewed}"), draft);
        });
        t.open_session(&drafted);
        t.click("composer-input");
        t.type_text("Not yet");
        t.open_session(&open);
        look(t);
        t.until("the quiet ones to go", |t| t.row(&quiet).is_none() && t.row(&also).is_none());
        t.run(1500);
        assert_eq!(told_to_leave(t), [json!(quiet), json!(also)]);
        let stay = [&recent, &pinned, &queued, &reviewed, &drafted, &open];
        assert!(stay.iter().all(|w| t.row(w).is_some() && !is_archived(w)));
        // The first time it says where they are.
        assert!(t.app(|app, _| app.said()).unwrap().contains("Archived 2 sessions"));
        let kept = record(&quiet).unwrap();
        assert_eq!((kept.owner.as_str(), kept.title.as_str(), kept.model.as_str()), (bot.as_str(), "Fix the roof", "fake/large"));
        t.hover(&format!("sb-archived-{bot}"));
        t.shot("archived-line");

        // Off is off.
        t.app(|app, _| app.cfg.archive.enabled = false);
        was_quiet(t, &recent, 40);
        look(t);
        t.run(1000);
        assert!(!is_archived(&recent));
    });
}

#[test]
fn nothing_is_closed_that_could_not_be_written_down_or_goes_on() {
    e2e(two_sessions, |t| {
        working_bot(t);
        let quiet = worker(t, "Fix the roof", 30);
        let config = t.home.join("config");
        // Karas gives itself the right to write there, so that has to be locked in another way.
        let lock = |flag: &str| {
            assert!(std::process::Command::new("chflags").arg(flag).arg(&config).status().unwrap().success());
        };
        lock("uchg");
        menu(t, &quiet, "sb-ctx-archive");
        t.until("why not", |t| t.app(|app, _| app.said().is_some_and(|b| b.contains("written"))));
        lock("nouchg");
        assert!(told_to_leave(t).is_empty() && !is_archived(&quiet));

        // The core can't say what runs in it.
        let front = t.core.terminal(&quiet)["foreground"].clone();
        t.core.set(&quiet, "foreground", json!({ "name": "omp" }));
        menu(t, &quiet, "sb-ctx-archive");
        t.until("why not", |t| t.app(|app, _| app.said().is_some_and(|b| b.contains("can't be told"))));
        assert!(told_to_leave(t).is_empty() && !is_archived(&quiet));
        t.core.set(&quiet, "foreground", front);

        // The core refuses: it is still there, and still a worker.
        t.core.fail_next("terminal.keys", "not now");
        menu(t, &quiet, "sb-ctx-archive");
        t.until("why not", |t| t.app(|app, _| app.said().is_some_and(|b| b.contains("not now"))));
        assert!(!is_archived(&quiet) && t.row(&quiet).is_some());

        t.core.set(&quiet, "status", json!({ "state": "working" }));
        t.until("it to work", |t| t.sees(&format!("sb-work-hc:{quiet}")));
        menu(t, &quiet, "sb-ctx-archive");
        t.until("why not", |t| t.app(|app, _| app.said().is_some_and(|b| b.contains("working") || b.contains("waiting"))));
        assert!(!is_archived(&quiet) && t.core.terminal(&quiet)["state"] == "live");
    });
}

#[test]
fn an_archived_session_is_read_without_starting_it_and_goes_on_with_a_message() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        let old = worker(t, "Fix the roof", 30);
        t.core.set(&old, "labels", json!({ "karas.title": "The roof", "karas.domain": "house" }));
        let title = |t: &mut E2e| t.app(|app, _| app.active_pane().map(|p| p.conversation_title()).unwrap_or_default());
        let runs = t.core.calls("terminal.run").len();
        let session = t.core.terminal(&old)["session_id"].clone();
        let id = archived_and_open(t, &bot, &old);
        t.until_text("Fix the roof: done.");
        assert_eq!(title(t), "The roof");
        t.shot("read");
        assert_eq!(t.core.calls("terminal.run").len(), runs);

        // It doesn't start: what was written is back, and so is the session in the archive.
        t.core.fail_next("terminal.run", "no room");
        t.send("And the chimney?");
        t.until("why not", |t| t.app(|app, _| app.said().is_some_and(|b| b.contains("no room"))));
        let written = t.app(|app, cx| app.composer_input.read(cx).text().to_string());
        assert_eq!(written, "And the chimney?");
        assert!(is_archived(&old) && t.core.calls("terminal.send").iter().all(|c| c["text"] != "And the chimney?"));

        t.click("composer-input");
        t.keys("enter");
        t.until("it in a new terminal", |t| {
            let new = load_workspace().unwrap().0.sessions.into_iter().find(|s| s.id == id).unwrap();
            new.kept().is_none() && t.is_open(&new.address)
        });
        let new = load_workspace().unwrap().0.sessions.into_iter().find(|s| s.id == id).unwrap();
        assert_eq!(new.was, [old.clone()]);
        let run = t.core.calls("terminal.run").pop().unwrap();
        assert_eq!(words(&run)[..3], ["omp", "--resume", session.as_str().unwrap()]);
        assert_eq!((&run["labels"]["karas.title"], &run["labels"]["karas.domain"]), (&json!("The roof"), &json!("house")));
        t.until("the message", |t| {
            let sent = t.core.calls("terminal.send");
            sent.iter().any(|c| c["terminal"] == new.address && c["text"] == "And the chimney?")
        });
        t.core.reply(&new.address, "It stands.");
        t.until_text("It stands.");
        assert!(t.text().contains("Fix the roof: done."));
        let sent = t.core.calls("terminal.send");
        assert_eq!(sent.iter().filter(|c| c["text"] == "And the chimney?").count(), 1);
        assert!(!t.sees(&format!("sb-archived-{bot}")) && t.row(&new.address).is_some());
    });
}

#[test]
fn a_bot_finds_archives_and_wakes_its_workers() {
    e2e(two_sessions, |t| {
        working_bot(t);
        let old = worker(t, "Fix the roof", 30);
        t.core.set(&old, "labels", json!({ "karas.domain": "house" }));
        // This process is the test's own.
        unsafe { std::env::set_var("HC_TERMINAL_ID", "t3") };
        let karas = |t: &mut E2e, args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            let run = std::thread::spawn(move || karas_core::cli::workspace_cli::run(&args));
            // It gives up after a minute, and says why.
            t.until_within(Duration::from_secs(65), "the command", |_| run.is_finished());
            run.join().unwrap()
        };
        let no = karas(t, &["archive", "t3"]).unwrap_err().to_string();
        assert!(no.contains("only a session below a bot"), "{no}");
        assert!(karas(t, &["archive", &old]).unwrap().contains("workspace wake"));
        t.until("it to go", |t| t.row(&old).is_none());
        let list: Value = serde_json::from_str(&karas(t, &["archived"]).unwrap()).unwrap();
        let of = &list[0];
        assert_eq!((&of["title"], &of["domain"], &of["wasIn"]), (&json!("Fix the roof"), &json!("house"), &json!(old)));
        assert_eq!(of["said"], "Fix the roof: done.");
        let id = of["id"].as_str().unwrap().to_string();

        // A new one is started for its domain, and it says that there was one.
        let said = karas(t, &["run", "alpha", "--domain", "house", "Paint it."]).unwrap();
        assert!(said.contains("is archived") && said.contains(&id), "{said}");
        assert!(is_archived(&old));

        let said = karas(t, &["wake", &id, "And the chimney?"]).unwrap();
        assert!(said.contains("has the task"), "{said}");
        let new = load_workspace().unwrap().0.sessions.into_iter().find(|s| s.id == id).unwrap().address;
        t.until("it under the bot", |t| t.row(&new).is_some());
        let run = t.core.calls("terminal.run").pop().unwrap();
        assert_eq!((&run["parent"], &run["outlive_parent"]), (&json!("t3"), &json!(true)));
        let sent = t.core.calls("terminal.send").pop().unwrap();
        assert!(sent["terminal"] == new && sent["text"].as_str().unwrap().starts_with("And the chimney?"));
        assert!(sent["text"].as_str().unwrap().contains("hc send t3"));
        assert!(karas(t, &["wake", &id]).is_err());
    });
}

#[test]
fn a_kernel_at_rest_keeps_no_session_from_the_archive_but_what_it_runs_does() {
    e2e(two_sessions, |t| {
        working_bot(t);
        let (rests, serves) = (worker(t, "Fix the roof", 30), worker(t, "Paint the door", 30));
        let idle = WithKernel::start(t, "idle", "");
        let busy = WithKernel::start(t, "busy", "sh \"$PWD/dev-server\" --port 5173 <&0 &");
        idle.is_in(t, &rests);
        busy.is_in(t, &serves);
        look(t);
        t.until("the one that is done to go", |t| t.row(&rests).is_none() && is_archived(&rests));
        t.run(1500);
        assert!(!is_archived(&serves) && t.row(&serves).is_some());
        assert_eq!(told_to_leave(t), [json!(rests)]);

        // The log isn't the only one to know why.
        let row = t.row(&serves).unwrap();
        t.hover(&row);
        t.run(1500);
        t.shot("why-it-stays");
        menu(t, &serves, "sb-ctx-archive");
        t.until("what runs", |t| {
            t.app(|app, _| app.said().is_some_and(|said| said.contains("sh dev-server --port 5173")))
        });
        t.shot("what-runs");
        assert!(!is_archived(&serves));
    });
}

#[test]
fn a_session_a_trigger_woke_is_archived_too_and_is_the_bot_again_once_it_goes_on() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        let old = worker(t, "Morning brief", 30);
        update_workspace(|file| {
            let record = KarasProfileSession::of_bot(&bot, "I am Ann.", false, &old);
            Ok(file.sessions.push(KarasProfileSession { woken: true, ..record }))
        })
        .unwrap();
        was_quiet(t, "t3", 90);
        t.until("its record", |t| t.app(|app, _| app.workspace.bot_itself_at(&old).is_some()));
        look(t);
        t.until("it to go", |t| t.row(&old).is_none() && is_archived(&old));
        t.run(1000);
        // The bot's main session stays, however long it was quiet.
        assert_eq!(told_to_leave(t), [json!(old)]);

        let id = record(&old).unwrap().id;
        t.click(&format!("sb-archived-{bot}"));
        t.keys("enter");
        t.until("its conversation", |t| t.sees("archived-note"));
        t.send("And tomorrow?");
        let now = |id: &str| load_workspace().unwrap().0.sessions.into_iter().find(|s| s.id == id).unwrap();
        t.until("it to run again", |_| now(&id).kept().is_none());
        let run = words(&t.core.calls("terminal.run").pop().unwrap());
        assert!(run.iter().any(|word| word.contains(&format!("omp-memory-{bot}"))), "{run:?}");
        assert!(now(&id).woken);
    });
}
