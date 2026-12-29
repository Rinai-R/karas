use karas_core::herdr::HerdrClient;
use karas_core::topic::{Draft, Topic, Topics};
use serde_json::{Value, json};

use super::*;

fn one_session(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.reply(&address, "Hello.");
}

fn topics(t: &E2e) -> Topics<HerdrClient> {
    Topics::new(HerdrClient::new(t.home.join("s")))
}

fn topic(t: &E2e) -> Topic {
    topics(t).list().unwrap().remove(0)
}

/// Starts a topic with these members, the first of which leads.
fn start_topic(t: &mut E2e, title: &str, members: &[&str]) {
    t.click("sb-new-topic-btn");
    t.click("topic-title");
    t.type_text(title);
    for member in members {
        t.click(&format!("topic-pick-{member}"));
    }
    t.click("topic-new-create");
    t.bounds("topic-input");
    t.run(300);
}

fn say(t: &mut E2e, text: &str) {
    t.click("topic-input");
    t.type_text(text);
    t.keys("enter");
}

/// What a member does with `Karas topic post`.
fn member_says(t: &E2e, name: &str, text: &str, question: bool) {
    let topic = topic(t);
    let member = topic.members.iter().find(|m| m.name == name).unwrap();
    let draft = Draft { text: text.to_string(), question, ..Default::default() };
    topics(t).post(&topic.id, &member.id, &draft).unwrap();
}

#[test]
fn a_topic_calls_its_lead_and_shows_what_members_post() {
    e2e(one_session, |t| {
        start_topic(t, "Release plan", &["Omp", "Claude"]);
        say(t, "What is left to do?");
        t.until("the lead's session", |t| t.core.calls("terminal.run").len() == 1);
        t.until_text("What is left to do?");
        let run = t.core.calls("terminal.run").remove(0);
        assert_eq!(run["argv"][0], "omp");
        assert_eq!(run["labels"]["karas.topic"], topic(t).id);
        assert!(run["argv"].as_array().unwrap().last().unwrap().as_str().unwrap().contains("What is left"));

        // It works in the topic, not among the chats.
        t.until("the member at work", |t| !t.all("topic-activity-").is_empty());
        assert!(t.row("t2").is_none() && t.row("t1").is_some());
        member_says(t, "Omp", "Only the **notes**.", false);
        t.until_text("Only the notes.");
        t.core.reply("t2", "Posted.");
        t.until("nobody at work", |t| t.all("topic-activity-").is_empty());

        // Naming someone calls that one.
        say(t, "@Claude please write them.");
        t.until("the other session", |t| t.core.calls("terminal.run").len() == 2);
        assert_eq!(t.core.calls("terminal.run")[1]["argv"][0], "claude");
    });
}

#[test]
fn a_member_whose_session_became_a_shell_gets_a_new_one() {
    e2e(one_session, |t| {
        start_topic(t, "Release plan", &["Omp"]);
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
        start_topic(t, "Colours", &["Omp"]);
        say(t, "Pick one.");
        t.until("the session", |t| !topic(t).members[0].address.is_empty());
        t.core.reply("t2", "Asked.");
        member_says(t, "Omp", "Red or blue?", true);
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
        start_topic(t, "Names", &["Omp", "Claude"]);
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
        start_topic(t, "Old things", &["Omp"]);
        say(t, "Look.");
        t.until("the session", |t| !topic(t).members[0].address.is_empty());
        if !t.sees("topic-archive") {
            t.click("topic-panel");
        }
        t.click("topic-archive");
        t.until("its session to end", |t| t.core.calls("terminal.kill").len() == 1);
        assert_eq!(t.core.calls("terminal.kill")[0]["terminal"], "t2");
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
