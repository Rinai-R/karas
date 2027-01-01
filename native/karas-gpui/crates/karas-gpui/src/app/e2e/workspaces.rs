//! The sidebar shows everything, or what is in one workspace.

use karas_core::archive::Kept;
use karas_core::herdr::HerdrClient;
use karas_core::topic::{Member, Topics};
use karas_core::workspace::{KarasBot, KarasProfileSession, update_workspace};
use serde_json::json;

use super::*;

const MINUTE: i64 = 60_000;
/// Long enough for rows to come, go and glide to their places.
const SETTLES: u64 = 900;

/// A bot at work in two workspaces, beside chats, a topic and archived sessions in both. Its main
/// session `t1` is in neither: `t2` and `t4` are in the shop, `t3` and `t5` in the blog.
fn two_workspaces(core: &FakeCore) {
    let home = dirs::home_dir().unwrap();
    let folder = |name: &str| home.join(name).to_string_lossy().into_owned();
    core.add_session("omp", "");
    core.add_child("t1", "omp", "商城");
    core.add_child("t1", "omp", "博客");
    for folder in ["商城", "博客"] {
        core.add_session("omp", folder);
    }
    let now = chrono::Utc::now().timestamp_millis();
    let titles = ["发布助手", "修复结算页的金额", "把首页换成新版式", "给订单列表加筛选", "文章页的图片太大"];
    for (n, title) in titles.iter().enumerate() {
        let address = format!("t{}", n + 1);
        core.reply(&address, "好了。");
        core.set(&address, "status_ms", json!(now - (n as i64 + 2) * MINUTE));
        core.set(&address, "title", json!(title));
    }
    update_workspace(|file| {
        file.bots.push(KarasBot { id: "ann".into(), name: "发布助手".into(), mascot: "H1".into(), ..Default::default() });
        file.sessions.push(KarasProfileSession::of_bot("ann", "", true, "t1"));
        for (id, at, title) in [("old-shop", "商城", "旧的促销页"), ("old-blog", "博客", "旧的归档页"), ("older-blog", "博客", "旧的标签页")] {
            file.sessions.push(KarasProfileSession {
                id: id.into(),
                title: title.into(),
                owner: "ann".into(),
                agent: "omp".into(),
                archived: true,
                kept: Some(Kept { at: now, session: id.into(), folder: folder(at), last_active: now, ..Default::default() }),
                ..Default::default()
            });
        }
        Ok(())
    })
    .unwrap();
    let topics = Topics::new(HerdrClient::new(home.join("s")));
    topics.create("换域名", &folder("博客"), vec![Member::new("发布助手", "ann", "omp")]).unwrap();
}

fn unfold(t: &mut E2e) {
    t.click("sb-bot-ann");
    t.until("the bot", |t| t.is_open("t1"));
    t.click("sb-bot-exp-ann");
    t.until("what is under the bot", |t| t.row("t2").is_some());
    t.run(SETTLES);
}

fn pick(t: &mut E2e, workspace: &str) {
    t.click(&format!("sb-ws-chip-{workspace}"));
    t.run(SETTLES);
}

fn picked(t: &mut E2e) -> Option<String> {
    t.app(|app, _| app.selected_workspace().map(str::to_string))
}

/// Which of `t2` to `t5` have a row.
fn rows(t: &E2e) -> Vec<&'static str> {
    ["t2", "t3", "t4", "t5"].into_iter().filter(|address| t.row(address).is_some()).collect()
}

fn topic_rows(t: &E2e) -> usize {
    t.all("sb-topic-").iter().filter(|id| !id.contains("-status-")).count()
}

fn blocks(t: &mut E2e, address: &str) {
    t.core.set(address, "status", json!({ "state": "blocked", "kind": "approval" }));
    let id = format!("hc:{address}");
    t.until("it to wait", |t| {
        t.app(|app, _| app.sessions.snapshot().panes.iter().any(|p| p.id == id && p.needs_attention()))
    });
    t.run(SETTLES);
}

#[test]
fn a_workspace_keeps_what_is_in_others_out_of_sight() {
    e2e(two_workspaces, |t| {
        unfold(t);
        assert_eq!(rows(t), ["t2", "t3", "t4", "t5"]);
        // The folder of the bot's main session is no workspace.
        let mut chips = t.all("sb-ws-chip-");
        chips.sort();
        assert_eq!(chips, ["sb-ws-chip-", "sb-ws-chip-博客", "sb-ws-chip-商城"]);
        assert!(t.bounds("sb-ws-chip-").bottom() <= t.bounds("sb-bots-toggle").top());
        // Chats stand by when they were last at work, one right below the other.
        let (newer, older) = (t.row("t4").unwrap(), t.row("t5").unwrap());
        let (newer, older) = (t.bounds(&newer), t.bounds(&older));
        assert!(older.top() >= newer.bottom() && older.top() - newer.bottom() < px(4.0), "{newer:?} {older:?}");
        let archived = |t: &mut E2e, bot: &str| t.app(|app, _| app.archived_counts(app.selected_workspace()).get(bot).copied());
        assert_eq!(archived(t, "ann"), Some(3));

        pick(t, "商城");
        assert_eq!(rows(t), ["t2", "t4"]);
        assert!(t.sees("sb-bot-ann") && t.is_open("t1"));
        assert_eq!((topic_rows(t), archived(t, "ann")), (0, Some(1)));
        t.click("sb-archived-ann");
        t.until("the list", |t| t.app(|app, _| app.build_palette_items().len() == 1));
        t.keys("escape");
        t.run(SETTLES);

        // Who waits elsewhere is told of by the workspace, and not by the folded bot.
        assert!(t.all("sb-ws-waits-").is_empty());
        t.click("sb-bot-exp-ann");
        t.run(SETTLES);
        blocks(t, "t3");
        assert_eq!(t.all("sb-ws-waits-"), ["sb-ws-waits-博客"]);
        assert!(t.row("t3").is_none() && !t.sees("sb-bot-status-ann"));
        pick(t, "博客");
        assert_eq!(rows(t), ["t3", "t5"]);
        assert!(t.sees("sb-bot-status-ann"));
        t.click("sb-bot-exp-ann");
        t.run(SETTLES);
        assert_eq!((topic_rows(t), archived(t, "ann")), (1, Some(2)));

        // The numbers go by what is there to see.
        pick(t, "商城");
        t.keys("cmd-1");
        t.until("its only chat", |t| t.is_open("t4"));
        t.keys("cmd-2");
        t.run(300);
        assert!(t.is_open("t4") && picked(t).as_deref() == Some("商城"));
        t.keys("cmd-alt-down");
        t.run(300);
        assert!(t.is_open("t4"));
    });
}

#[test]
fn what_is_opened_from_elsewhere_brings_its_workspace_along() {
    e2e(two_workspaces, |t| {
        unfold(t);
        let notice = |t: &mut E2e, address: &str| {
            let tag = format!("session:hc:{address}");
            t.window(|window, cx| {
                let app = window.root::<KarasApp>().unwrap().unwrap();
                app.update(cx, |app, cx| app.open_notice(&tag, window, cx));
            });
            t.run(SETTLES);
            assert!(t.is_open(address));
        };
        // With all in view there is nowhere to go.
        notice(t, "t5");
        assert_eq!(picked(t), None);

        pick(t, "商城");
        // Also if it is open already.
        notice(t, "t5");
        assert_eq!(picked(t).as_deref(), Some("博客"));
        assert_eq!(rows(t), ["t3", "t5"]);
        notice(t, "t2");
        assert_eq!(picked(t).as_deref(), Some("商城"));
        t.keys("cmd-[");
        t.until("the one before", |t| t.is_open("t5"));
        assert_eq!(picked(t).as_deref(), Some("博客"));
        // The bot's own session is in none.
        t.click("sb-bot-ann");
        t.until("the bot", |t| t.is_open("t1"));
        assert_eq!(picked(t).as_deref(), Some("博客"));

        // A search goes through all, and picking a workspace ends it.
        t.keys("cmd-k");
        t.type_text("给订单列表");
        t.run(SETTLES);
        assert_eq!(rows(t), ["t4"]);
        pick(t, "博客");
        assert!(rows(t) == ["t3", "t5"] && !t.sees("sb-search-bar"));
        t.keys("cmd-k");
        t.type_text("给订单列表");
        t.run(SETTLES);
        t.open_session("t4");
        assert_eq!(picked(t).as_deref(), Some("商城"));
        t.keys("cmd-k");
        t.run(SETTLES);
        assert_eq!(rows(t), ["t2", "t4"]);
        blocks(t, "t5");
        t.keys("cmd-shift-p");
        t.type_text("Jump to Next");
        t.keys("enter");
        t.until("the one that waits", |t| t.is_open("t5"));
        assert_eq!(picked(t).as_deref(), Some("博客"));

        pick(t, "商城");
        let topic = t.app(|app, _| app.topics.list[0].id.clone());
        t.window(|window, cx| {
            let app = window.root::<KarasApp>().unwrap().unwrap();
            app.update(cx, |app, cx| app.open_topic(topic.clone(), window, cx));
        });
        t.until("its topic", |t| t.sees(&format!("sb-topic-{topic}")));
        assert_eq!(picked(t).as_deref(), Some("博客"));
    });
}

#[test]
fn what_is_started_in_a_workspace_is_in_it() {
    e2e(two_workspaces, |t| {
        unfold(t);
        let shop = t.home.join("商城");
        pick(t, "商城");
        for start in ["cmd-n", "sb-chats-new-btn", "sb-new-chat-btn"] {
            if start.starts_with("cmd") { t.keys("cmd-n") } else { t.click(start) }
            assert_eq!(t.app(|app, _| PathBuf::from(&app.new_chat_cwd)), shop, "{start}");
            t.run(SETTLES);
            t.keys("escape");
            t.run(SETTLES);
        }
        t.hover("sb-bot-ann");
        t.click("sb-bot-neww-ann");
        t.until("the bot's new session", |t| t.is_open("t6"));
        assert_eq!(t.core.calls("terminal.run")[0]["cwd"], json!(shop));
        t.until("its row", |t| t.row("t6").is_some());
        assert_eq!(picked(t).as_deref(), Some("商城"));
    });
}

#[test]
fn the_workspace_is_still_picked_after_a_restart_until_it_is_gone() {
    let leave = |t: &mut E2e| {
        unfold(t);
        pick(t, "博客");
    };
    e2e_and_again(two_workspaces, leave, |t| {
        t.run(SETTLES);
        assert_eq!(picked(t).as_deref(), Some("博客"));
        assert!(t.is_open("t3") || t.is_open("t5"));
        assert!(t.row("t4").is_none() && t.row("t5").is_some());

        // Its sessions end, and then its topic goes.
        for address in ["t3", "t5"] {
            t.core.set(address, "reason", json!("killed"));
            t.core.set(address, "state", json!("finished"));
        }
        t.until("them to go", |t| t.row("t3").is_none() && t.row("t5").is_none());
        t.run(SETTLES);
        assert_eq!(picked(t).as_deref(), Some("博客"), "its topic is left");
        let topics = Topics::new(HerdrClient::new(t.home.join("s")));
        let topic = topics.list().unwrap()[0].id.clone();
        topics.archive(&topic, "", "").unwrap();
        t.until("all again", |t| picked(t).is_none());
        assert!(t.row("t4").is_some());
        let kept = std::fs::read_to_string(t.home.join("config/ui-state.json")).unwrap();
        assert!(!kept.contains("博客"), "{kept}");
    });
}

#[test]
fn pictures_of_the_workspaces() {
    e2e(two_workspaces, |t| {
        t.core.set("t2", "status", json!({ "state": "working" }));
        for look in ["dark", "light", "frosted"] {
            let window = match look {
                "frosted" => {
                    let desk = t.home.join("desk.png");
                    let color = |x, y| image::Rgb([(x / 9) as u8 + 40, (y / 7) as u8 + 30, 150]);
                    image::RgbImage::from_fn(1440, 900, color).save(&desk).unwrap();
                    json!({ "material": "frosted", "opacity": 0.6, "image": { "path": desk } })
                }
                _ => json!({}),
            };
            let appearance = if look == "light" { "light" } else { "dark" };
            let settings = json!({ "language": "zh", "appearance": appearance, "window": window });
            std::fs::create_dir_all(t.home.join("config")).unwrap();
            std::fs::write(t.home.join("config/settings.jsonc"), settings.to_string()).unwrap();
            t.until(look, |t| {
                t.app(|app, _| app.theme.dark == (look != "light") && app.cfg.window.image.is_some() == (look == "frosted"))
            });
            if look == "dark" {
                unfold(t);
            }
            pick(t, "");
            t.shot(&format!("all-{look}"));
            pick(t, "商城");
            t.shot(&format!("one-{look}"));
            blocks(t, "t3");
            t.shot(&format!("waits-{look}"));
            t.core.set("t3", "status", json!({ "state": "done" }));
            t.run(SETTLES);
        }
    });
}
