use serde_json::json;

use super::*;
use crate::app::ActiveModal;

fn two_sessions(core: &FakeCore) {
    for text in ["The first.", "The second."] {
        let address = core.add_session("omp", "work");
        core.reply(&address, text);
    }
}

fn is_unread(t: &mut E2e, address: &str) -> bool {
    let id = format!("hc:{address}");
    t.app(|app, _| app.activity.is_unread(&id))
}

fn notices(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| app.notices.iter().cloned().collect())
}

fn seen(t: &E2e, address: &str) -> serde_json::Value {
    t.core.terminal(address)["labels"]["herdr.seen"].clone()
}

fn work(t: &mut E2e, address: &str) {
    t.core.set(address, "status", json!({ "state": "working" }));
    let row = format!("sb-work-hc:{address}");
    t.until("it to work", |t| t.sees(&row));
}

#[test]
fn a_notification_leads_to_its_session_and_none_is_shown_for_the_one_in_view() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        for address in ["t1", "t2"] {
            work(t, address);
        }
        for address in ["t1", "t2"] {
            t.core.reply(address, "Done.");
        }
        t.until("the notification", |t| notices(t) == ["session:hc:t2"]);
        assert!(is_unread(t, "t2") && !is_unread(t, "t1"));
        t.shot("unread");

        t.keys("cmd-,");
        t.run(300);
        t.window(|window, cx| {
            let app = window.root::<KarasApp>().unwrap().unwrap();
            app.update(cx, |app, cx| app.open_notice("session:hc:t2", window, cx));
        });
        t.run(1200);
        assert!(t.is_open("t2") && notices(t).is_empty() && !is_unread(t, "t2"));
        assert!(t.app(|app, _| app.active_modal == ActiveModal::None));
        assert_eq!(seen(t, "t2"), "1");
    });
}

#[test]
fn a_session_is_marked_unread_and_one_that_finished_meanwhile_is_unread_at_the_start() {
    let before = |core: &FakeCore| {
        two_sessions(core);
        core.set("t2", "turn", json!(3));
        core.set("t2", "labels", json!({ "herdr.seen": "2" }));
        core.set("t1", "turn", json!(1));
        core.set("t1", "labels", json!({ "herdr.seen": "1" }));
    };
    e2e(before, |t| {
        t.open_session("t1");
        t.until("what finished meanwhile", |t| is_unread(t, "t2"));
        assert!(!is_unread(t, "t1"));

        let row = t.row("t1").unwrap();
        t.hover(&row);
        t.press(MouseButton::Right, 1);
        t.release(MouseButton::Right, 1);
        t.bounds("sb-ctx-unread");
        t.run(300);
        t.shot("menu");
        t.click("sb-ctx-unread");
        t.until("the core to know", |t| seen(t, "t1") == "0");
        // It stays so while it is still open, and until it is opened again.
        t.run(1500);
        assert!(is_unread(t, "t1"));
        t.open_session("t2");
        t.until("the core to know", |t| seen(t, "t2") == "3");
        assert!(is_unread(t, "t1"));
        t.open_session("t1");
        t.until("the core to know", |t| seen(t, "t1") == "1");
        assert!(!is_unread(t, "t1"));
    });
}

#[test]
fn a_session_that_ended_by_itself_says_why_and_stays_until_it_is_closed() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.core.set("t1", "screen", json!("Starting\n\nerror: out of memory\n\n"));
        t.core.exit("t1", 7);
        t.until("the reason", |t| t.sees("ended-close"));
        t.run(300);
        t.shot("ended");
        let text = t.text();
        assert!(text.contains("The first.") && text.contains("error: out of memory"), "{text}");
        assert!(t.sees("sb-need-hc:t1") && !t.sees("composer-input"));
        t.run(1200);
        assert!(t.is_open("t1"));
        t.click("ended-close");
        t.until("it to go", |t| t.row("t1").is_none());
        assert!(t.is_open("t2") && t.core.calls("terminal.kill").is_empty());
    });
}

#[test]
fn a_session_waits_for_what_it_left_running_and_is_done_after_it() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        work(t, "t2");
        t.core.record("t2", json!({
            "role": "toolResult",
            "toolCallId": "c",
            "content": [],
            "details": {
                "async": { "state": "running", "jobId": "bg_1", "type": "bash" },
                "timeoutSeconds": 300,
            },
        }));
        t.core.reply("t2", "I'll wait for the tests.");
        t.run(1500);
        assert!(t.sees("sb-work-hc:t2") && notices(t).is_empty() && !is_unread(t, "t2"));
        t.open_session("t2");
        t.bounds("chat-working-line");
        assert!(!t.sees("cmp-stop-btn"));
        t.shot("waits");
        t.open_session("t1");

        let done = json!([{ "jobId": "bg_1", "type": "bash", "status": "completed" }]);
        t.core.append("t2", json!({
            "type": "custom_message",
            "customType": "async-result",
            "content": "",
            "details": { "jobs": done },
        }));
        work(t, "t2");
        t.core.reply("t2", "The tests pass.");
        t.until("it to be done", |t| notices(t) == ["session:hc:t2"]);
        assert!(t.sees("sb-pane-hc:t2") && is_unread(t, "t2"));
    });
}
