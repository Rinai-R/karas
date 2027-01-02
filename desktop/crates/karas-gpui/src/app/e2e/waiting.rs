//! Sessions that wait for the user, or failed, below a bot and among the chats.

use karas_core::bots::workspace::{KarasBot, KarasProfileSession, update_workspace};
use serde_json::json;

use super::*;

/// Long enough for rows to come, go and glide to their places.
const SETTLES: u64 = 900;

/// A bot with its own session `t1` and the workers `t2` and `t3`, beside the chats `t4` and `t5`.
/// Of the chats, `t5` waits.
fn a_bot_and_chats(core: &FakeCore) {
    core.add_session("omp", "");
    core.add_child("t1", "omp", "shop");
    core.add_child("t1", "omp", "shop");
    core.add_session("omp", "blog");
    core.add_session("omp", "blog");
    for (n, title) in ["Plans", "Checkout", "Invoices", "Posts", "Pictures"].iter().enumerate() {
        let address = format!("t{}", n + 1);
        core.reply(&address, "Done.");
        core.set(&address, "title", json!(title));
    }
    core.set("t5", "status", json!({ "state": "blocked", "kind": "approval" }));
    update_workspace(|file| {
        file.bots.push(KarasBot { id: "ann".into(), name: "Ann".into(), ..Default::default() });
        file.sessions.push(KarasProfileSession::of_bot("ann", "", true, "t1"));
        Ok(())
    })
    .unwrap();
}

/// The sessions with a row among the chats, from top to bottom. One that is listed twice was
/// painted last there.
fn chats(t: &mut E2e) -> Vec<String> {
    let head = t.bounds("sb-chats-head").bottom();
    let mut rows: Vec<(f32, String)> = Vec::new();
    for address in ["t1", "t2", "t3", "t4", "t5"] {
        let at = t.row(address).map(|row| t.bounds(&row));
        if let Some(at) = at.filter(|at| at.top() >= head) {
            rows.push((f32::from(at.top()), address.to_string()));
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, address)| address).collect()
}

/// `t2` is at `mark`: that shows below the bot, or on what it is folded into, and nowhere else.
#[track_caller]
fn shows_below_its_bot(t: &mut E2e, mark: &str) {
    let on_bot = format!("sb-bot-at-ann-{mark}");
    let on_heading = format!("sb-bots-at-{mark}");
    t.until("the mark on the folded bot", |t| t.sees(&on_bot));
    t.run(SETTLES);
    assert_eq!(chats(t), ["t5", "t4"]);
    assert!(t.row("t2").is_none() && !t.sees(&on_heading));
    let heading = t.bounds("sb-bots-toggle").size.height;
    t.shot(&format!("bot-folded-{mark}"));

    t.click("sb-bots-toggle");
    t.run(SETTLES);
    assert!(t.sees(&on_heading) && !t.sees("sb-bot-ann"));
    assert_eq!((chats(t), t.bounds("sb-bots-toggle").size.height), (vec!["t5".into(), "t4".into()], heading));
    t.shot(&format!("all-folded-{mark}"));

    t.click("sb-bots-toggle");
    t.click("sb-bot-exp-ann");
    t.run(SETTLES);
    assert!(t.sees("sb-need-hc:t2") && !t.sees(&on_bot) && !t.sees(&on_heading));
    assert_eq!(chats(t), ["t5", "t4"]);
    t.shot(&format!("unfolded-{mark}"));

    // The numbers go by the rows, and there is none for what isn't a chat.
    let rows = chats(t);
    let numbered = t.app(|app, _| app.sessions_in_view().iter().map(|p| p.address.clone()).collect::<Vec<_>>());
    assert_eq!(numbered, rows);
    t.keys("cmd-2");
    t.until("the second chat", |t| t.is_open("t4"));
    t.keys("cmd-1");
    t.until("the first chat", |t| t.is_open("t5"));
    t.keys("cmd-3");
    t.run(300);
    assert!(t.is_open("t5"));

    // What leads to whatever waits still gets there, and its workspace tells of it.
    assert!(t.sees("sb-ws-waits-shop"));
    t.keys("cmd-shift-p");
    t.type_text("Jump to Next");
    t.keys("enter");
    t.until("the worker that waits", |t| t.is_open("t2"));
}

#[test]
fn a_worker_that_asks_is_listed_only_below_its_bot() {
    e2e(a_bot_and_chats, |t| {
        t.core.set("t2", "status", json!({ "state": "blocked", "kind": "question" }));
        shows_below_its_bot(t, "Ask");
    });
}

#[test]
fn a_worker_that_failed_is_listed_only_below_its_bot() {
    e2e(a_bot_and_chats, |t| {
        t.core.record("t2", json!({
            "role": "assistant", "content": [], "stopReason": "error",
            "errorMessage": "the provider said no",
        }));
        shows_below_its_bot(t, "Failed");
    });
}

#[test]
fn a_search_finds_a_worker_that_failed_wherever_it_is_folded_away() {
    e2e(a_bot_and_chats, |t| {
        t.core.record("t2", json!({
            "role": "assistant", "content": [], "stopReason": "error",
            "errorMessage": "the provider said no",
        }));
        t.until("the mark on the folded bot", |t| t.sees("sb-bot-at-ann-Failed"));
        let finds_it = |t: &mut E2e| {
            t.click("sb-search-btn");
            t.run(SETTLES);
            t.click("sb-search-bar");
            t.type_text("checkout");
            t.run(SETTLES);
            assert!(t.sees("sb-need-hc:t2") && t.sees("sb-bot-ann"));
            assert!(chats(t).is_empty() && t.row("t3").is_none());
            t.type_text(" and more");
            t.run(SETTLES);
            assert!(t.row("t2").is_none() && !t.sees("sb-bot-ann"));
            t.click("sb-search-btn");
            t.run(SETTLES);
            assert!(t.row("t2").is_none());
        };
        finds_it(t);
        assert!(t.sees("sb-bot-ann"));
        t.click("sb-bots-toggle");
        t.run(SETTLES);
        finds_it(t);
        assert!(!t.sees("sb-bot-ann"));
    });
}
