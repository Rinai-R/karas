//! The mark of a state, in the sidebar and at the end of the conversation.

use serde_json::json;

use super::*;

/// Waits until `place` shows this mark and no other.
#[track_caller]
fn shows(t: &mut E2e, place: &str, status: &str) -> Bounds<Pixels> {
    let mark = format!("{place}-{status}");
    t.until(&mark, |t| t.all(&format!("{place}-")) == [mark.clone()]);
    t.bounds(&mark)
}

#[test]
fn a_session_in_the_sidebar_shows_what_it_is_at() {
    let two = |core: &FakeCore| {
        for text in ["First answer.", "Second answer."] {
            let address = core.add_session("omp", "work");
            core.reply(&address, text);
        }
    };
    e2e(two, |t| {
        const PLACE: &str = "sb-at-hc:t1";
        t.open_session("t2");
        t.run(600);
        t.core.set("t1", "status", json!({ "state": "working" }));
        let at = shows(t, PLACE, "Work");

        // The next one lands in the same place.
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
        t.until("the next mark", |t| t.sees(&format!("{PLACE}-Ask")));
        let landing = t.bounds(&format!("{PLACE}-Ask"));
        let landing = t.picture_of(landing);
        t.run(900);
        let asks = shows(t, PLACE, "Ask");
        assert_eq!((asks.left(), asks.size), (at.left(), at.size));
        assert!(difference(&landing, &t.picture_of(asks)) > 0, "it is simply there");
        t.shot("asks");

        t.core.set("t1", "status", json!({ "state": "working" }));
        shows(t, PLACE, "Work");
        t.core.reply("t1", "Done.");
        t.run(900);
        assert_eq!(shows(t, PLACE, "Done").left(), at.left());
        t.shot("done");

        t.core.record("t1", json!({
            "role": "assistant", "content": [], "stopReason": "error",
            "errorMessage": "the provider said no",
        }));
        t.run(900);
        assert_eq!(shows(t, PLACE, "Failed").left(), at.left());
    });
}

#[test]
fn the_end_of_the_conversation_shows_what_the_agent_is_at() {
    let one = |core: &FakeCore| {
        core.add_session("omp", "work");
        core.reply("t1", "An answer from before.");
    };
    e2e(one, |t| {
        const PLACE: &str = "chat-live";
        t.open_session("t1");
        t.until_text("An answer from before.");
        t.run(1100);
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.core.set("t1", "turn", json!(1));
        // What it said before isn't what it writes now.
        shows(t, PLACE, "Work");

        let does = |t: &E2e, what: serde_json::Value| {
            t.core.record("t1", json!({ "role": "assistant", "content": [what] }));
        };
        does(t, json!({ "type": "thinking", "thinking": "Which tests are there?" }));
        shows(t, PLACE, "Think");

        let input = json!({ "command": "sleep 60" });
        does(t, json!({ "type": "toolCall", "id": "c1", "name": "bash", "arguments": input }));
        shows(t, "step-at-c1", "Run");
        assert!(t.all("chat-live-").is_empty());
        let printed = json!([{ "type": "text", "text": "ok" }]);
        t.core.record("t1", json!({ "role": "toolResult", "toolCallId": "c1", "content": printed, "isError": false }));
        shows(t, PLACE, "Think");

        t.core.say("t1", "All of them pass.");
        shows(t, PLACE, "Write");
        t.shot("writes");

        // What it asks can't be read from its screen.
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
        shows(t, PLACE, "Ask");
        t.shot("asks");
        t.core.set("t1", "screen", json!("Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel"));
        t.core.set("t1", "status", json!({ "state": "working" }));
        shows(t, PLACE, "Work");
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
        shows(t, "prompt-asks", "Ask");
        t.until("only the question", |t| t.all("chat-live-").is_empty());
    });
}
