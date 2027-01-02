//! Sessions on another computer: starting them, hearing of them, and what is left while it is cut off.

use serde_json::{Value, json};

use super::sessions::{two_sessions, words, working_bot};
use super::*;
use crate::chat::cut_off::cut_off_text;

/// What the bot in `t3` or a worker does in its terminal.
pub(super) fn karas(args: &[&str]) -> anyhow::Result<String> {
    // This process is the test's own.
    unsafe { std::env::set_var("HC_TERMINAL_ID", "t3") };
    karas_core::cli::workspace_cli::run(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
}

fn with_box(core: &FakeCore) {
    two_sessions(core);
    core.add_box();
}

/// A bot has a worker at work in `box/t4`.
fn at_work(t: &mut E2e) {
    working_bot(t);
    std::fs::create_dir_all(t.home.join("box/alpha")).unwrap();
    karas(&["run", "alpha", "--on", "box", "--folder", "~/alpha", "Fix the roof."]).unwrap();
    t.until("its row", |t| t.row("box/t4").is_some());
}

/// What the bot was told, by whom.
pub(super) fn told(t: &E2e) -> Vec<(String, String)> {
    let sent = t.core.calls("terminal.send").into_iter().filter(|sent| sent["terminal"] == "t3");
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    sent.filter(|sent| !sent["caller"].is_null()).map(|sent| (text(&sent["caller"]), text(&sent["text"]))).collect()
}

#[test]
fn a_bots_worker_on_another_computer_is_listed_below_it_and_its_report_gets_there() {
    e2e(with_box, |t| {
        working_bot(t);
        let run = |args: &[&str]| karas(&[&["run", "alpha", "--on", "box"], args].concat());
        let why = |args: &[&str]| format!("{:#}", run(args).unwrap_err());
        assert!(why(&["--folder", "~/alpha", "Fix."]).contains("no folder ~/alpha on box"));
        std::fs::create_dir_all(t.home.join("box/alpha")).unwrap();
        assert!(why(&["--folder", "~/alpha", "--agent", "codex", "Fix."]).contains("codex isn't installed on box"));
        assert!(why(&["--folder", "~/alpha"]).contains("needs a task"));
        let other = karas(&["run", "alpha", "--on", "moon", "Fix."]).unwrap_err().to_string();
        assert!(other.contains("win, linux, box"), "{other}");
        assert_eq!(t.core.calls("terminal.run").len(), 1, "only the bot itself");

        // The folder at the same place in the home, which the shell has made a whole path.
        let folder = t.home.join("alpha");
        let said = run(&["--folder", folder.to_str().unwrap(), "Fix the roof."]).unwrap();
        assert!(said.contains("started box/t4") && said.contains("omp on box"), "{said}");
        let run_ = &t.core.calls("terminal.run")[1];
        assert_eq!((&run_["on"], &run_["caller"], &run_["parent"]), (&json!("box"), &json!("t3"), &Value::Null));
        assert_eq!(run_["cwd"], json!(t.home.join("box/alpha")));
        let argv = words(run_);
        // Nothing of this computer, and no order to send the report to a session of that one.
        assert_eq!(argv.len(), 2, "{argv:?}");
        assert!(argv[1].starts_with("Fix the roof.") && argv[1].contains("end your turn with a report"));
        assert!(!argv[1].contains("hc send") && !argv[1].contains("workspace tell"), "{}", argv[1]);

        // Its name alone doesn't tell where it is.
        t.core.set("box/t4", "title", json!("Roof"));
        t.until("its row", |t| t.row("box/t4").is_some() && t.sees("sb-machine-hc:box/t4"));
        t.app(|app, _| {
            let bot = &app.workspace.bots[0].id;
            assert_eq!(app.partition.worker_panes_by_bot[bot], ["hc:box/t4"]);
        });
        t.core.reply("box/t4", "The roof is fixed.");
        t.until("the report", |t| !told(t).is_empty());
        t.run(4500);
        assert_eq!(told(t), [("box/t4".to_string(), "The roof is fixed.".to_string())]);

        // It has the domain now, so it gets what follows, and answers that too.
        let said = run(&["--folder", "~/alpha", "Paint it."]).unwrap();
        assert!(said.contains("gave it to box/t4"), "{said}");
        t.core.reply("box/t4", "Painted.");
        t.until("the next report", |t| told(t).len() == 2);
        assert_eq!(karas(&["read", "box/t4"]).unwrap(), "Painted.");
        t.open_session("box/t4");
        t.until("its computer in the header", |t| t.sees("hdr-machine"));
    });
}

#[test]
fn a_session_that_is_cut_off_says_so_instead_of_working_on() {
    e2e(with_box, |t| {
        at_work(t);
        t.open_session("box/t4");
        t.core.say("box/t4", "I look at the roof.");
        t.until_text("I look at the roof.");
        t.until("it to be at work", |t| t.sees("sb-work-hc:box/t4"));
        t.core.cut_box(3, "unreachable");
        t.until("it to be cut off", |t| t.sees("sb-cut-off-hc:box/t4") && t.sees("cut-off"));
        assert!(!t.sees("sb-work-hc:box/t4") && t.is_open("box/t4"));
        t.until_text("I look at the roof.");
        let list: Value = serde_json::from_str(&karas(&["list"]).unwrap()).unwrap();
        let sessions = list.as_array().unwrap().iter().flat_map(|w| w["sessions"].as_array().unwrap());
        let far = sessions.into_iter().find(|s| s["terminal"] == "box/t4").expect("it is still listed");
        assert_eq!(far["status"], "cut off");
        assert!(far["cutOffSince"].is_string());
        let computers: Value = serde_json::from_str(&karas(&["computers"]).unwrap()).unwrap();
        let of = |name: &str| computers.as_array().unwrap().iter().find(|c| c["name"] == name).unwrap().clone();
        assert_eq!((&of("box")["line"], &of("win")["line"]), (&json!("cut off"), &json!("connected")));
        assert_eq!(of("box")["why"], "connect to host box port 22: Connection refused");
        let err = karas(&["run", "alpha", "--on", "box", "--folder", "~/alpha", "More."]).unwrap_err();
        assert!(err.to_string().contains("3 minutes ago"), "{err:#}");

        let said = |t: &mut E2e| {
            t.app(|app, _| {
                let off = app.active_pane().unwrap().cut_off.clone().unwrap();
                cut_off_text("box", &off, false, off.since_ms + 3 * 60_000, app.lang)
            })
        };
        let whole = "connect to host box port 22: Connection refused";
        assert_eq!(said(t), ("box disconnected 3 min ago · SSH refused: box:22".into(), whole.into()));

        // A message waits for the computer.
        let hint = t.app(|app, cx| app.composer_input.read(cx).placeholder.clone());
        assert!(hint.contains("once reconnected"), "{hint}");
        let sent = |t: &E2e| t.core.calls("terminal.send").iter().filter(|s| s["terminal"] == "box/t4").count();
        t.send("And the gutter?");
        t.run(1500);
        assert_eq!(sent(t), 0);
        t.click("cut-off-act");
        t.until("it to dial", |t| !t.core.calls("machine.connect").is_empty());
        // The line says why, and nothing that would be left when it is back.
        t.run(1500);
        assert!(t.sees("cut-off") && !t.sees("chat-notice"));
        // It is done meanwhile, and the message goes to it at once.
        t.core.reply("box/t4", "The roof is fixed.");
        t.core.box_is_back();
        t.until("it to be back", |t| !t.sees("sb-cut-off-hc:box/t4") && !t.sees("cut-off"));
        t.until("the message to go", |t| sent(t) == 1);
        t.until("the report from meanwhile", |t| told(t).iter().any(|(_, text)| text.contains("fixed")));
    });
}

#[test]
fn what_has_to_be_done_to_get_a_computer_back_is_said() {
    e2e(with_box, |t| {
        at_work(t);
        t.open_session("box/t4");
        t.core.cut_box(3, "needs_login");
        t.until("it to be cut off", |t| t.sees("cut-off"));
        let asks = |t: &mut E2e| t.app(|app, _| {
            let pane = app.active_pane().unwrap();
            crate::sidebar::panes::cut_off_label(pane.cut_off.as_ref().unwrap(), pane.far, 0, app.lang)
        });
        assert_eq!(asks(t), "Needs login");
        t.core.cut_box(3, "needs_update");
        t.until("the other reason", |t| asks(t) == "Needs an update");
    });
}

#[test]
fn a_start_nobody_answered_is_found_again_and_never_made_twice() {
    e2e(with_box, |t| {
        working_bot(t);
        std::fs::create_dir_all(t.home.join("box/alpha")).unwrap();
        t.core.lose_answer_of("terminal.run");
        let said = karas(&["run", "alpha", "--on", "box", "--folder", "~/alpha", "Fix the roof."]).unwrap();
        assert!(said.contains("started box/t4"), "{said}");
        assert_eq!(t.core.calls("terminal.run").len(), 2, "the bot and its worker");
        t.core.reply("box/t4", "The roof is fixed.");
        t.until("its report", |t| told(t) == [("box/t4".to_string(), "The roof is fixed.".to_string())]);
    });
}

#[test]
fn a_report_from_while_karas_was_closed_is_passed_on_once() {
    e2e_and_again(
        with_box,
        |t| {
            at_work(t);
            // It is heard of only after Karas was opened again.
            t.app(|app, _| app._work = super::super::elsewhere::follow_nothing());
            t.run(2500);
            t.core.reply("box/t4", "The roof is fixed.");
        },
        |t| {
            t.until("the report", |t| !told(t).is_empty());
            t.run(4500);
            assert_eq!(told(t), [("box/t4".to_string(), "The roof is fixed.".to_string())]);
        },
    );
}

#[test]
fn the_name_of_a_session_goes_before_that_of_its_computer() {
    const MAC: &str = "Studio Mac mini in the back room";
    let rows = |core: &FakeCore| {
        core.add_session("omp", "alpha");
        for title in ["omp", "Fix the roof", "Move the shop to the new address and tell everyone"] {
            let address = core.add_session_on(MAC, "omp", "alpha");
            core.set(&address, "title", json!(title));
        }
    };
    e2e(rows, |t| {
        t.until("the rows", |t| t.row(&format!("{MAC}/t4")).is_some());
        t.run(300);
        let wide = |t: &mut E2e, id: String| t.find(&id).map_or(0.0, |at| f32::from(at.size.width));
        let here = wide(t, "sb-title-hc:t1".into());
        // Two are called omp, so their addresses are shown.
        assert_eq!(wide(t, format!("sb-title-hc:{MAC}/t2")), here);
        assert!(t.sees(&format!("sb-machine-hc:{MAC}/t2")) && t.sees(&format!("sb-machine-hc:{MAC}/t3")));
        // There is no room for both, and its tooltip has it.
        assert!(!t.sees(&format!("sb-machine-hc:{MAC}/t4")));
        // The actions take some of the room.
        let row = t.row(&format!("{MAC}/t2")).unwrap();
        t.hover(&row);
        t.run(300);
        assert_eq!(wide(t, format!("sb-title-hc:{MAC}/t2")), here);
    });
}
