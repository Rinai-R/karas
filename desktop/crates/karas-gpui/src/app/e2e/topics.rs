use karas_core::bots::topic::{Draft, Member, Topic, Topics};
use karas_core::cli::topic_cli::find_member;
use karas_core::herdr::HerdrClient;
use serde_json::{Value, json};

use super::*;

pub(super) fn one_session(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.reply(&address, "Hello.");
}

fn topics(t: &E2e) -> Topics<HerdrClient> {
    Topics::new(HerdrClient::new(t.home.join("s")))
}

fn topic(t: &E2e) -> Topic {
    topics(t).list().unwrap().remove(0)
}

/// The bot Bea starts a topic, with these members besides her, and it is opened. Returns Bea's id.
pub(super) fn start_topic(t: &mut E2e, title: &str, members: &[&str]) -> String {
    t.click("sb-new-bot-btn");
    t.type_text("Bea");
    t.keys("enter");
    t.until("the bot", |t| {
        !t.app(|app, _| app.workspace.bots.is_empty()) && !t.sees("bot-modal-card")
    });
    let bot = t.app(|app, _| app.workspace.bots[0].id.clone());
    let others = members.iter().map(|name| find_member(name, &[]).unwrap());
    let members = std::iter::once(Member::new("Bea", &bot, "omp")).chain(others).collect();
    let folder = t.home.join("work");
    let topic = topics(t).create(title, &folder.to_string_lossy(), members).unwrap();
    // It shows by itself, though the bot was folded.
    t.click(&format!("sb-topic-{}", topic.id));
    t.bounds("topic-input");
    t.run(300);
    bot
}

fn say(t: &mut E2e, text: &str) {
    t.click("topic-input");
    t.type_text(text);
    t.keys("enter");
}

/// What a member does with `Karas topic post`.
pub(super) fn member_says(t: &E2e, name: &str, text: &str, question: bool) {
    let topic = topic(t);
    let member = topic.members.iter().find(|m| m.name == name).unwrap();
    let draft = Draft { text: text.to_string(), question, ..Default::default() };
    topics(t).post(&topic.id, &member.id, &draft).unwrap();
}

#[test]
fn a_topic_calls_its_lead_and_shows_what_members_post() {
    e2e(one_session, |t| {
        start_topic(t, "Release plan", &["Claude"]);
        say(t, "What is left to do?");
        t.until("the lead's session", |t| t.core.calls("terminal.run").len() == 1);
        t.until_text("What is left to do?");
        let run = t.core.calls("terminal.run").remove(0);
        assert_eq!(run["argv"][0], "omp");
        // It is the bot's one session, not one apart for the topic.
        assert!(run["labels"]["karas.topic"].is_null());
        assert!(run["argv"].as_array().unwrap().last().unwrap().as_str().unwrap().contains("What is left"));

        t.until("the member at work", |t| !t.all("topic-activity-").is_empty());
        // It is listed as the bot, not among the chats. That is read from another file, so it may
        // come a moment later.
        t.until("only the other session among the chats", |t| {
            t.row("t2").is_none() && t.row("t1").is_some()
        });
        member_says(t, "Bea", "Only the **notes**.", false);
        t.until_text("Only the notes.");
        t.core.reply("t2", "Posted.");
        t.until("nobody at work", |t| t.all("topic-activity-").is_empty());
        let bot = t.app(|app, _| app.workspace.bots[0].id.clone());
        t.click(&format!("sb-bot-{bot}"));
        t.until("the bot's own conversation", |t| t.is_open("t2"));
        t.click(&format!("sb-topic-{}", topic(t).id));

        // Naming someone calls that one.
        say(t, "@Claude please write them.");
        t.until("the other session", |t| t.core.calls("terminal.run").len() == 2);
        let runs = t.core.calls("terminal.run");
        assert_eq!(runs[1]["argv"][0], "claude");
        assert_eq!(runs[1]["labels"]["karas.topic"], topic(t).id);
        assert!(t.row("t3").is_none());

        // The bot is called where it already is.
        say(t, "@Bea are they good?");
        t.until("the bot to be told", |t| t.core.calls("terminal.send").len() == 1);
        assert_eq!(t.core.calls("terminal.send")[0]["terminal"], "t2");

        // Both get a hook that tells them what else is said there; an ordinary session doesn't.
        let has = |run: &Value, text: &str| {
            run["argv"].to_string().contains(text) || core::note_of(run).contains(text)
        };
        assert!(has(&runs[0], "omp-topics.js") && has(&runs[1], "topic news --claude"));
        let hook = std::fs::read_to_string(t.home.join("config/hooks/omp-topics.js")).unwrap();
        assert!(!hook.contains("\"KARAS\""), "the hook doesn't know the program");
        t.click("sb-chats-new-btn");
        t.bounds("new-chat-card");
        t.keys("enter");
        t.until("an ordinary session", |t| t.core.calls("terminal.run").len() == 3);
        let ordinary = &t.core.calls("terminal.run")[2];
        assert!(!has(ordinary, "topic"));

        // They also have to be told which other machines there are.
        let machines = "connected to this computer: win, linux.";
        assert!(has(&runs[0], machines) && has(&runs[1], machines) && !has(ordinary, machines));
    });
}

#[test]
fn topics_are_listed_under_the_bot_that_leads_them() {
    e2e(one_session, |t| {
        let bot = start_topic(t, "Release plan", &["Claude"]);
        let (bot_row, fold) = (format!("sb-bot-{bot}"), format!("sb-bot-exp-{bot}"));
        let row = format!("sb-topic-{}", topic(t).id);
        assert!(t.bounds(&row).left() > t.bounds(&bot_row).left());
        assert!(t.bounds(&row).top() >= t.bounds(&bot_row).bottom());
        t.shot("open");

        // A bot has to stay: the one that leads can't be removed, nor can Claude lead instead.
        let lead = topic(t).lead;
        let claude = topic(t).members[1].id.clone();
        let button = |member: &str, icon: &str| format!("topic-member-{member}-icons/{icon}.svg");
        t.hover(&format!("topic-member-{claude}"));
        assert!(t.sees(&button(&claude, "x")) && !t.sees(&button(&claude, "sparkles")));
        assert!(!t.sees(&button(&lead, "x")));

        // Folded away, what is new in it shows on the bot.
        t.open_session("t1");
        t.click(&fold);
        t.until("the topic to fold away", |t| !t.sees(&row));
        assert!(!t.sees(&format!("sb-bot-status-{bot}")));
        member_says(t, "Claude", "Found it.", false);
        t.until("the news on the bot", |t| t.sees(&format!("sb-bot-status-{bot}")));
        t.shot("folded");
        t.click(&fold);
        t.click(&row);
        t.until_text("Found it.");

        // One whose bot is gone can still be read.
        t.app(|app, cx| app.change_workspace(cx, |wf| wf.bots.clear()));
        t.until("the topic by itself", |t| !t.sees(&bot_row) && t.sees(&row));
    });
}

#[test]
fn a_member_whose_session_became_a_shell_gets_a_new_one() {
    e2e(one_session, |t| {
        start_topic(t, "Release plan", &[]);
        say(t, "What is left to do?");
        t.until("the lead's session", |t| t.core.calls("terminal.run").len() == 1);
        t.core.reply("t2", "Posted.");
        // What herdr-core makes of a kept terminal when the computer starts again.
        for (key, value) in [("argv", json!(["/bin/zsh"])), ("agent", json!("zsh"))] {
            t.core.set("t2", key, value);
        }
        t.core.set("t2", "status", Value::Null);
        t.run(1200);
        say(t, "rm the old notes");
        t.until("another session", |t| t.core.calls("terminal.run").len() == 2);
        assert!(t.core.calls("terminal.send").is_empty(), "the shell was told");
    });
}

#[test]
fn a_question_in_a_topic_is_answered_there() {
    e2e(one_session, |t| {
        start_topic(t, "Colours", &[]);
        say(t, "Pick one.");
        t.until("the session", |t| !topic(t).members[0].address.is_empty());
        t.core.reply("t2", "Asked.");
        member_says(t, "Bea", "Red or blue?", true);
        t.click("topic-answer-2");
        say(t, "Blue.");
        t.until("the answer to be told", |t| t.core.calls("terminal.send").len() == 1);
        let told = t.core.calls("terminal.send")[0].clone();
        assert!(told["terminal"] == "t2" && told["text"].as_str().unwrap().contains("Blue."));
        t.until("it to be settled", |t| !t.sees("topic-answer-2"));
        // All of it fits, so nothing is scrolled away.
        assert_eq!(t.app(|app, _| app.topics.scroll.max_offset().y), px(0.0));
    });
}

#[test]
fn an_offered_name_is_taken_with_enter_and_what_is_written_is_kept() {
    e2e(one_session, |t| {
        start_topic(t, "Names", &["Claude"]);
        t.click("topic-input");
        t.type_text("@cl");
        t.until("the offer", |t| t.all("topic-mention-").len() == 1);
        t.keys("enter");
        let written = |t: &mut E2e| t.app(|app, cx| app.topics.input.read(cx).text().to_string());
        assert_eq!(written(t), "@Claude ");
        assert!(t.core.calls("terminal.run").is_empty());

        t.open_session("t1");
        t.until_text("Hello.");
        let row = t.all("sb-topic-").into_iter().find(|id| id.ends_with(&topic(t).id)).unwrap();
        t.click(&row);
        t.bounds("topic-input");
        assert_eq!(written(t), "@Claude ");
    });
}

#[test]
fn archiving_a_topic_ends_its_sessions_and_deleting_asks_once_more() {
    e2e(one_session, |t| {
        start_topic(t, "Old things", &["Claude"]);
        say(t, "@all Look.");
        t.until("the sessions", |t| topic(t).members.iter().all(|m| !m.address.is_empty()));
        let claude = topic(t).members[1].address.clone();
        if !t.sees("topic-archive") {
            t.click("topic-panel");
        }
        t.click("topic-archive");
        t.until("its session to end", |t| t.core.calls("terminal.kill").len() == 1);
        // The bot goes on, the session that was only there for the topic doesn't.
        assert_eq!(t.core.calls("terminal.kill")[0]["terminal"], claude);
        assert!(topic(t).archived);
        t.click("topic-delete");
        t.run(200);
        assert_eq!(topics(t).list().unwrap().len(), 1);
        t.click("topic-delete");
        t.until("it to be gone", |t| topics(t).list().unwrap().is_empty());
        t.until("its page to go", |t| !t.sees("topic-input") && !t.sees("topic-delete"));
        assert!(t.row("t1").is_some());
    });
}
