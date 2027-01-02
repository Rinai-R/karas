//! What a bot keeps between its sessions.

use karas_core::bots::briefing::{MISSING, STALE};
use karas_core::transcript::ChatItemKind;
use serde_json::json;

use super::sessions::{two_sessions, words, working_bot};
use super::*;

/// Runs a command as the session at `terminal` would.
pub(super) fn memory_as(terminal: &str, args: &[&str]) -> Result<String, String> {
    // This process is the test's own.
    unsafe { std::env::set_var("HC_TERMINAL_ID", terminal) };
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let done = match args[0].as_str() {
        "run" => karas_core::cli::workspace_cli::run(&args),
        _ => karas_core::cli::memory_cli::run(&args),
    };
    done.map_err(|err| format!("{err:#}"))
}

#[test]
fn a_bot_keeps_its_memory_when_it_is_renamed_or_deleted() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        // The session itself asks for what doesn't come with the messages from Karas.
        let run = words(&t.core.calls("terminal.run")[0]);
        let hook = run.iter().find(|word| word.contains("omp-memory-")).expect("no hook");
        assert!(std::fs::read_to_string(hook).unwrap().contains(&format!("\"{bot}\"")));
        assert!(core::note_of(&t.core.calls("terminal.run")[0]).contains("memory outlives this session"));

        let brief = || memory_as("t3", &["news", "--bot", &bot]).unwrap();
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
        assert!(!task.contains("The blog's feed.") && task.contains("workspace tell t3 "));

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

/// What the open conversation has as the user's words, and what it notes.
fn shown(t: &mut E2e) -> (Vec<String>, Vec<String>) {
    t.app(|app, _| {
        let (mut words, mut notes) = (Vec::new(), Vec::new());
        for item in &app.feed.snapshot.items {
            match &item.kind {
                ChatItemKind::User { text, .. } => words.push(text.clone()),
                ChatItemKind::Notice { text } => notes.push(text.clone()),
                _ => {}
            }
        }
        (words, notes)
    })
}

fn written(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

/// Sends `text` to the bot and has it answer. Gives what came with it.
fn say(t: &mut E2e, text: &str) -> String {
    let before = t.core.calls("terminal.send").len();
    t.send(text);
    t.until("the message", |t| t.core.calls("terminal.send").len() > before);
    t.until("its words", |t| shown(t).0.last().is_some_and(|last| last == text));
    t.core.reply("t3", &format!("Yes: {text}"));
    t.until_text(&format!("Yes: {text}"));
    // Until it is seen to be done.
    t.run(300);
    carried(t, text)
}

/// What came with the last message sent, which starts with `text`.
fn carried(t: &E2e, text: &str) -> String {
    let sent = t.core.calls("terminal.send").pop().unwrap();
    let sent = sent["text"].as_str().unwrap().to_string();
    sent.strip_prefix(text).unwrap_or_else(|| panic!("{sent}")).to_string()
}

#[test]
fn a_bot_gets_its_memory_with_a_message_once_and_then_what_changed() {
    // The fake omp has no extensions, as one that was started by an earlier Karas.
    e2e(two_sessions, |t| {
        working_bot(t);
        assert_eq!(say(t, "Any news?"), "");

        let words = ["rule", "Answer in verse", "--said", "Tell me about rain"];
        memory_as("t3", &words).unwrap();
        memory_as("t3", &["rule", "Prices are in cents", "--domain", "shop", "--said", "any news"]).unwrap();
        let first = say(t, "And snow?");
        assert!(first.starts_with("\n\n<system-reminder>\n<karas-memory version="), "{first}");
        assert!(first.contains("- Answer in verse") && first.contains("- shop: (1 rule)"), "{first}");
        assert!(!first.contains("Prices are in cents"));
        assert!(!t.text().contains("karas-memory") && !t.text().contains("Answer in verse"));
        let domain = memory_as("t3", &["read", "shop"]).unwrap();
        assert!(domain.contains("Prices are in cents") && domain.contains("no note"), "{domain}");
        assert_eq!(say(t, "And hail?"), "");

        // Only what is new.
        memory_as("t3", &["rule", "Name the city", "--said", "and hail"]).unwrap();
        let change = say(t, "And fog?");
        assert!(change.contains("New rules:\n- Name the city") && !change.contains("Answer in verse"), "{change}");
        assert_eq!(say(t, "And wind?"), "");
    });
}

#[test]
fn a_bot_is_told_its_memory_again_when_that_got_lost_or_could_not_be_read() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        let rules = t.home.join("config/memory").join(&bot).join("rules.md");
        std::fs::create_dir_all(rules.parent().unwrap()).unwrap();
        std::fs::write(&rules, "### Answer in verse\n### Name the city\n").unwrap();
        assert!(say(t, "And snow?").contains("- Answer in verse"));

        // Commands aren't messages, and what they compact is gone.
        t.send("/compact");
        t.until("the command", |t| carried_all(t).last().is_some_and(|last| last == "/compact"));
        t.core.append("t3", json!({ "type": "compaction", "summary": "Weather." }));
        t.until("the note", |t| shown(t).1 == ["Context compacted"]);
        t.run(300);

        // One that doesn't arrive hasn't told anything, and comes back as it was written.
        t.core.fail_next("terminal.send", "no room");
        t.send("Still there?");
        t.until("it to come back", |t| written(t) == "Still there?");
        assert!(carried(t, "Still there?").contains("- Answer in verse"));
        t.keys("enter");
        t.until("it to arrive", |t| shown(t).0.last().is_some_and(|last| last == "Still there?"));
        let again = carried(t, "Still there?");
        assert!(again.contains("- Answer in verse") && again.contains("- Name the city"), "{again}");

        // One that waits for its turn gets what holds once it goes.
        t.send("One more.");
        t.until("it to wait", |t| t.all("queued-prompt-").len() == 1);
        std::fs::write(&rules, "### Whisper\n").unwrap();
        t.click("queued-edit-0");
        assert_eq!(written(t), "One more.");
        t.type_text(" Please.");
        t.keys("enter");
        t.core.reply("t3", "I am.");
        t.until("it to go", |t| shown(t).0.last().is_some_and(|last| last == "One more. Please."));
        let changed = carried(t, "One more. Please.");
        assert!(changed.contains("- Whisper") && changed.contains("No rules anymore"), "{changed}");
        assert_eq!(changed.matches("<karas-memory").count(), 1);
        assert_eq!(written(t), "");
        t.core.reply("t3", "And one.");
        t.until_text("And one.");
        t.run(300);

        // The user learns when it couldn't be read, and the bot keeps what it had.
        std::fs::write(&rules, [0xff, 0xfe, 0x00]).unwrap();
        let stale = say(t, "Loud?");
        assert!(stale.contains("couldn't be read") && stale.contains("stands"), "{stale}");
        assert_eq!(shown(t).1, ["Context compacted", STALE]);
        t.shot("stale");
        std::fs::write(&rules, "### Whisper\n").unwrap();
        assert_eq!(say(t, "Quiet?"), "");
    });
}

fn carried_all(t: &E2e) -> Vec<String> {
    let calls = t.core.calls("terminal.send");
    calls.iter().map(|call| call["text"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_memory_that_was_never_read_is_said_to_be_missing_and_pictures_go_with_one() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        let rules = t.home.join("config/memory").join(&bot).join("rules.md");
        std::fs::create_dir_all(rules.parent().unwrap()).unwrap();
        std::fs::write(&rules, [0xff, 0xfe, 0x00]).unwrap();
        let missing = say(t, "Any news?");
        assert!(missing.contains("you are without it"), "{missing}");
        assert_eq!(shown(t).1, [MISSING]);
        t.shot("missing");

        std::fs::write(&rules, "### Whisper to @notes.txt\n").unwrap();
        let file = t.home.join("shot.png");
        std::fs::write(&file, "picture").unwrap();
        t.app(|app, cx| app.attach_files(vec![file.clone()], cx));
        t.until("the file", |t| t.all("att-chip-").len() == 1);
        t.click("composer-input");
        t.keys("enter");
        t.until("it to go", |t| t.core.calls("terminal.send").len() == 2);
        let sent = carried(t, " ");
        // omp would read the file otherwise.
        assert!(sent.starts_with("\n\n<system-reminder>") && sent.contains("@\u{2060}notes.txt"), "{sent}");
        assert!(t.core.pasted("t3").contains("shot.png"));
        t.core.reply("t3", "Nice.");
        t.until_text("Nice.");
        t.run(300);

        // It isn't typed into a question either.
        std::fs::write(&rules, "### Shout\n").unwrap();
        t.core.never_reports("t3");
        t.core.set("t3", "screen", json!("Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel"));
        t.send("hello");
        t.until("it to come back", |t| written(t) == "hello");
        assert_eq!(t.core.calls("terminal.send").len(), 2);
        assert!(t.core.calls("terminal.keys").is_empty());
    });
}
