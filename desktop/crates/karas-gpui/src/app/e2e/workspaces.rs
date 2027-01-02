//! The sidebar shows everything, or what is in one workspace.

use karas_core::bots::topic::{Member, Topics};
use karas_core::bots::workspace::{KarasBot, KarasProfileSession, update_workspace};
use karas_core::herdr::HerdrClient;
use karas_core::sessions::archive::Kept;
use serde_json::json;

use super::*;

const MINUTE: i64 = 60_000;
/// Long enough for rows to come, go and glide to their places.
pub(super) const SETTLES: u64 = 900;

/// A bot at work in two workspaces, beside chats, a topic and archived sessions in both. Its main
/// session `t1` is in neither: `t2` and `t4` are in the shop, `t3` and `t5` in the blog.
pub(super) fn two_workspaces(core: &FakeCore) {
    let home = karas_core::platform::home_dir().unwrap();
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

pub(super) fn unfold(t: &mut E2e) {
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
pub(super) fn rows(t: &E2e) -> Vec<&'static str> {
    ["t2", "t3", "t4", "t5"].into_iter().filter(|address| t.row(address).is_some()).collect()
}

pub(super) fn topic_rows(t: &E2e) -> usize {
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
        assert!(t.bounds("sb-ws-head").bottom() <= t.bounds("sb-ws-chip-").top());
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
        assert_eq!(rows(t), ["t5"]);
        assert!(t.sees("sb-bot-status-ann"));
        t.click("sb-bot-exp-ann");
        t.run(SETTLES);
        assert_eq!(rows(t), ["t3", "t5"]);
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
        // With the only one left there is nothing to choose from.
        assert!(t.row("t4").is_some() && !t.sees("sb-ws-head"));
        let kept = std::fs::read_to_string(t.home.join("config/ui-state.json")).unwrap();
        assert!(!kept.contains("博客"), "{kept}");
    });
}

const NAMES: [&str; 12] = [
    "商城", "blog", "笔记", "billing", "search", "mobile-app", "基础设施", "docs", "设计", "scripts",
    "archive-2026", "playground",
];

/// A session in each of `count` workspaces, and enough in the first to scroll through.
fn many(core: &FakeCore, count: usize) {
    update_workspace(|file| {
        let bot = |id: &str, name: &str, mascot: &str| KarasBot {
            id: id.into(), name: name.into(), mascot: mascot.into(), ..Default::default()
        };
        file.bots.extend([bot("ann", "发布助手", "H1"), bot("ben", "每日简报", "H2")]);
        file.sessions.push(KarasProfileSession::of_bot("ann", "", true, "t1"));
        Ok(())
    })
    .unwrap();
    core.add_session("omp", "");
    core.set("t1", "title", json!("发布助手"));
    let now = chrono::Utc::now().timestamp_millis();
    let what = ["结算页", "订单列表", "促销页", "库存同步", "退款流程", "搜索排序", "登录", "邮件模板"];
    let titles = ["修复", "重写", "检查", "整理"].into_iter().flat_map(|verb| what.map(|what| format!("{verb}{what}")));
    let others = ["修复首页的图片", "整理读书笔记", "核对上月账单", "升级分词", "换启动图", "迁移日志", "补接口说明", "统一图标", "清理旧脚本", "压缩附件", "试新的排版"];
    let others = others.into_iter().zip(&NAMES[1..count]).map(|(title, name)| (title.to_string(), *name));
    let mut all: Vec<_> = others.chain(titles.map(|title| (title, NAMES[0]))).collect();
    let first = all.remove(count - 1);
    all.insert(0, first);
    for (n, (title, name)) in all.into_iter().enumerate() {
        let address = core.add_session("omp", name);
        core.set(&address, "title", json!(title));
        core.set(&address, "status_ms", json!(now - (n as i64 + 2) * MINUTE));
    }
}

fn chips(t: &E2e) -> usize {
    t.all("sb-ws-chip-").iter().filter(|id| t.sees(id)).count()
}

fn names(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| app.workspace_tabs().into_iter().map(|tab| tab.name).collect())
}

fn composer_text(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn menu_rows(t: &E2e) -> usize {
    t.all("space-menu-row-").len()
}

fn is_menu_open(t: &mut E2e) -> bool {
    t.app(|app, _| app.spaces.open.is_some())
}

#[test]
fn of_many_workspaces_some_are_in_a_menu() {
    e2e(|core| many(core, 12), |t| {
        t.until("all", |t| names(t).len() == 12);
        t.run(SETTLES);
        // With the one for all there are nine.
        assert!(chips(t) == 9 && t.sees("sb-ws-more"));
        let hidden = |t: &mut E2e| {
            names(t).into_iter().filter(|name| !t.sees(&format!("sb-ws-chip-{name}"))).collect::<Vec<_>>()
        };
        let away = hidden(t);
        assert_eq!(away.len(), 4);
        // Who waits in one of them is told of there.
        assert!(!t.sees("sb-ws-more-waits"));
        let waits = t.app(|app, _| {
            let panes = &app.sessions.snapshot().panes;
            panes.iter().find(|pane| pane.workspace_label == away[3]).unwrap().address.clone()
        });
        blocks(t, &waits);
        assert!(t.sees("sb-ws-more-waits"));

        // The menu lists all, and is searched with the keyboard alone.
        t.click("composer-input");
        t.click("sb-ws-more");
        t.run(SETTLES);
        assert!(menu_rows(t) == 13 && t.sees("space-menu-on-"));
        t.type_text("nothing");
        assert_eq!(menu_rows(t), 0);
        t.keys("escape");
        assert!(menu_rows(t) == 13 && is_menu_open(t));
        t.keys("escape");
        assert!(!is_menu_open(t));
        t.run(300);
        t.click("sb-ws-more");
        t.type_text(&away[3].to_uppercase());
        assert_eq!(menu_rows(t), 1);
        t.keys("enter");
        t.run(SETTLES);
        // It took the last place.
        assert_eq!(picked(t).as_ref(), Some(&away[3]));
        assert!(!is_menu_open(t) && chips(t) == 9 && t.sees(&format!("sb-ws-chip-{}", away[3])));
        assert!(t.sees(&format!("sb-ws-waits-{}", away[3])) && !t.sees("sb-ws-more-waits"));
        let now_away = hidden(t);
        assert!(now_away.len() == 4 && now_away[1..] == away[..3], "{now_away:?}");
        // What is typed goes where it went before.
        t.type_text("hi");
        assert_eq!(composer_text(t), "hi");

        // Down begins at the top, and up goes around.
        t.click("sb-ws-more");
        t.run(SETTLES);
        t.keys("down up enter");
        assert_eq!(picked(t), names(t).pop());
        t.click("sb-ws-more");
        t.run(SETTLES);
        t.click("space-menu-row-");
        assert!(picked(t).is_none() && !is_menu_open(t));
        // A click on what opened it closes it, as one elsewhere does.
        for close in ["sb-ws-more", "sb-chats-head"] {
            t.click("sb-ws-more");
            assert!(is_menu_open(t));
            t.click(close);
            assert!(!is_menu_open(t), "{close}");
        }
    });
}

#[test]
fn ten_names_need_no_menu() {
    e2e(|core| many(core, 9), |t| {
        t.until("all", |t| chips(t) == 10);
        assert!(!t.sees("sb-ws-more"));
    });
}

fn narrow(core: &FakeCore) {
    let config = PathBuf::from(std::env::var("KARAS_CONFIG_HOME").unwrap());
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("settings.jsonc"), json!({ "sidebar": { "width": 210 } }).to_string()).unwrap();
    many(core, 3);
}

#[test]
fn once_the_workspaces_are_scrolled_away_the_header_names_the_picked_one() {
    e2e(|core| many(core, 3), |t| picks_from_the_header(t));
}

#[test]
fn the_header_of_the_narrowest_sidebar_has_room_for_the_workspace() {
    e2e(narrow, |t| picks_from_the_header(t));
}

fn picks_from_the_header(t: &mut E2e) {
    let corners = |t: &mut E2e| ["sb-toggle-btn", "sb-search-btn", "sb-new-chat-btn"].map(|id| t.bounds(id));
    let scroll_away = |t: &mut E2e| {
        pick(t, "商城");
        t.hover("sb-chats-head");
        t.wheel(-400.0);
        t.run(SETTLES);
    };
    t.until("all", |t| chips(t) == 4);
    assert!(t.sees("sb-ws-head") && !t.sees("sb-ws-name"));
    let before = corners(t);
    scroll_away(t);
    assert_eq!(chips(t), 0);
    let name = t.bounds("sb-ws-name");
    assert_eq!(corners(t), before);
    assert!(name.left() >= before[0].right() && name.right() <= before[1].left(), "{name:?} {before:?}");

    // Another one is picked there with the keys, and the list starts from its top.
    t.click("composer-input");
    t.click("sb-ws-name");
    t.run(SETTLES);
    assert!(menu_rows(t) == 4 && !t.sees("space-menu-search"));
    t.keys("down down down enter");
    t.run(SETTLES);
    assert_eq!(picked(t).as_ref(), Some(&names(t)[1]));
    assert!(chips(t) == 4 && !t.sees("sb-ws-name"));
    t.type_text("hi");
    assert_eq!(composer_text(t), "hi");

    // Escape closes it, and it goes with what it hangs from.
    scroll_away(t);
    t.click("sb-ws-name");
    t.keys("escape");
    assert!(!is_menu_open(t));
    t.run(300);
    t.click("sb-ws-name");
    assert!(is_menu_open(t));
    t.keys("cmd-b");
    t.run(SETTLES);
    assert!(!is_menu_open(t) && !t.sees("space-menu"));
}

#[test]
fn a_bot_with_nothing_below_it_stays_as_it_was() {
    e2e(|core| many(core, 3), |t| {
        let unfolded = |t: &mut E2e| t.app(|app, _| app.expanded_bots.clone());
        let before = unfolded(t);
        for bot in ["sb-bot-ben", "sb-bot-ann", "sb-bot-ben"] {
            t.click(bot);
            assert_eq!(unfolded(t), before);
        }
    });
}

/// In each look, and in the narrowest sidebar.
fn pictures(t: &mut E2e, count: usize) {
    t.until("all", |t| names(t).len() == count);
    for (look, width) in [("dark", 310), ("light", 310), ("frosted", 310), ("frosted", 210)] {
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
        let settings = json!({
            "language": "zh", "appearance": appearance, "window": window, "sidebar": { "width": width },
        });
        std::fs::create_dir_all(t.home.join("config")).unwrap();
        std::fs::write(t.home.join("config/settings.jsonc"), settings.to_string()).unwrap();
        t.until(look, |t| {
            t.app(|app, _| {
                app.theme.dark == (look != "light")
                    && app.cfg.window.image.is_some() == (look == "frosted")
                    && app.cfg.sidebar.width == width
            })
        });
        let end = format!("{look}-{width}");
        t.move_to(point(px(100.0), px(600.0)), None);
        t.wheel(4000.0);
        t.run(SETTLES);
        pick(t, "商城");
        t.shot(&format!("one-{end}"));
        let opener = if t.sees("sb-ws-more") { "sb-ws-more" } else { "sb-ws-name" };
        t.hover("sb-chats-head");
        if opener == "sb-ws-name" {
            t.wheel(-400.0);
            t.run(SETTLES);
            t.shot(&format!("scrolled-{end}"));
        }
        t.click(opener);
        t.run(SETTLES);
        t.shot(&format!("menu-{end}"));
        t.keys("escape");
        t.run(SETTLES);
    }
}

#[test]
fn pictures_of_three_workspaces() {
    e2e(|core| many(core, 3), |t| pictures(t, 3));
}

#[test]
fn pictures_of_twelve_workspaces() {
    e2e(|core| many(core, 12), |t| {
        t.until("them", |t| names(t).len() == 12);
        let last = names(t)[11].clone();
        let waits = t.app(|app, _| {
            let panes = &app.sessions.snapshot().panes;
            panes.iter().find(|pane| pane.workspace_label == last).unwrap().address.clone()
        });
        blocks(t, &waits);
        pictures(t, 12);
    });
}
