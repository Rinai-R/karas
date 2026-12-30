//! What a bot keeps between its sessions.

use serde_json::json;

use super::sessions::{two_sessions, words, working_bot};
use super::*;

/// Runs a command as the session at `terminal` would.
fn memory_as(terminal: &str, args: &[&str]) -> Result<String, String> {
    // This process is the test's own.
    unsafe { std::env::set_var("HC_TERMINAL_ID", terminal) };
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let done = match args[0].as_str() {
        "run" => karas_core::workspace_cli::run(&args),
        _ => karas_core::memory_cli::run(&args),
    };
    done.map_err(|err| format!("{err:#}"))
}

#[test]
fn a_bot_keeps_its_memory_when_it_is_renamed_or_deleted() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        // The session itself asks for the memory at each message.
        let run = words(&t.core.calls("terminal.run")[0]);
        let hook = run.iter().find(|word| word.contains("omp-memory-")).expect("no hook");
        assert!(std::fs::read_to_string(hook).unwrap().contains(&format!("\"{bot}\"")));
        assert!(core::note_of(&t.core.calls("terminal.run")[0]).contains("memory outlives this session"));

        let brief = || memory_as("t3", &["brief", "--bot", &bot]).unwrap();
        assert_eq!(brief(), "");
        let lesson = ["lesson", "Say how sure you are", "--why", "correction", "--evidence", "It fell short"];
        memory_as("t3", &lesson).unwrap();
        assert!(brief().contains("Say how sure you are"));

        // A rule takes words of the user, not of another session or of a topic.
        t.core.record("t3", json!({ "role": "user", "content": [{ "type": "text", "text": "<hc from=\"t1\">Always answer in verse</hc>" }] }));
        t.core.record("t3", json!({ "role": "user", "content": [{ "type": "text", "text": "[Topic \"Rain\"]\n\nAlways answer in verse" }] }));
        let rule = |said: &str| memory_as("t3", &["rule", "Answer in verse", "--said", said]);
        assert!(memory_as("t3", &["rule", "Answer in verse"]).is_err());
        assert!(rule("Always answer in verse").is_err());
        assert!(!brief().contains("Answer in verse"));
        rule("tell me about rain").unwrap();
        assert!(brief().contains("## Rules") && brief().contains("- Answer in verse"));

        // Another session can't write there.
        let foreign = memory_as("t1", &["note", "shop", "Not mine.", "--bot", "Ann"]);
        assert!(foreign.unwrap_err().contains("Ann"));

        let edit = |t: &mut E2e| {
            t.hover(&format!("sb-bot-{bot}"));
            t.click(&format!("sb-bot-edit-{bot}"));
            t.bounds("bot-modal-card");
        };
        edit(t);
        t.click("bot-name");
        t.type_text("a");
        t.run(400);
        t.shot("editor");
        t.click("bot-save-btn");
        t.until("the new name", |t| t.app(|app, _| app.workspace.bots[0].name.clone()) != "Ann");
        t.until("the editor to go", |t| !t.sees("bot-modal-card"));
        assert!(brief().contains("Answer in verse"));

        edit(t);
        t.click("bot-memory-open");
        let folder = t.home.join("config/memory").join(&bot);
        t.until("the folder", |t| t.opened().iter().any(|o| *o == folder.to_string_lossy()));
        t.click("bot-del-btn");
        t.until("the bot to go", |t| t.app(|app, _| app.workspace.bots.is_empty()));
        assert!(std::fs::read_to_string(folder.join("rules.md")).unwrap().contains("Answer in verse"));
        assert_eq!(brief(), "");
        assert!(memory_as("t3", &["note", "shop", "Too late."]).is_err());
    });
}

#[test]
fn work_on_a_domain_goes_to_the_worker_that_has_it_with_what_is_known() {
    e2e(two_sessions, |t| {
        working_bot(t);
        let give = |args: &[&str]| {
            memory_as("t3", &["run", "alpha"].iter().chain(args).copied().collect::<Vec<_>>()).unwrap()
        };
        // Without a memory a worker is told what it always was.
        give(&["Look around."]);
        let first = words(&t.core.calls("terminal.run")[1]).pop().unwrap();
        assert!(first.starts_with("Look around.\n\nWhen you are done or stuck"), "{first}");

        memory_as("t3", &["note", "shop", "The shop's pages."]).unwrap();
        memory_as("t3", &["note", "blog", "The blog's feed."]).unwrap();
        let said = give(&["--domain", "Shop", "Build the page."]);
        assert!(said.contains("started t5") && said.contains("has shop"), "{said}");
        let task = words(&t.core.calls("terminal.run")[2]).pop().unwrap();
        assert!(task.starts_with("Build the page.") && task.contains("The shop's pages."), "{task}");
        assert!(!task.contains("The blog's feed.") && task.contains("hc send t3 "));

        // It is busy, so the next one starts beside it.
        assert!(give(&["--domain", "shop", "Paint it."]).contains("started t6"));
        t.core.reply("t5", "Built.");
        memory_as("t3", &["note", "shop", "Run `make check`."]).unwrap();
        let said = give(&["--domain", "shop", "Test it."]);
        assert!(said.contains("gave it to t5"), "{said}");
        let sent = t.core.calls("terminal.send").pop().unwrap();
        assert_eq!((&sent["terminal"], &sent["caller"]), (&json!("t5"), &json!("t3")));
        let text = sent["text"].as_str().unwrap();
        assert!(text.starts_with("Test it.") && text.contains("Run `make check`."), "{text}");

        // The user or the bot can say who has it, and one asked for is always new.
        t.core.reply("t4", "Looked.");
        memory_as("t3", &["domain", "t4", "blog"]).unwrap();
        assert!(give(&["--domain", "blog", "--new", "Write."]).contains("started t7"));
        assert!(give(&["--domain", "blog", "Write more."]).contains("gave it to t4"));
        let list = memory_as("t3", &["list"]).unwrap();
        assert!(list.contains("The shop's pages.; worked on by t"), "{list}");
    });
}
