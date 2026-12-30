//! What other sessions and bots send with `hc send`.

use karas_core::i18n::Lang;
use serde_json::json;

use super::*;

const TASK: &str = "# 目标\n给旅行网站加一个行程页，按天列出要去的地方。\n\n# 要求\n- 每天一张卡片，写清时间、地点和怎么去。\n- 手机上一列，电脑上两列。\n- 地图先用占位图，不接真实服务。\n- 没有行程时，提示用户添加第一个地方。\n\n# 数据\n- 示例放在 data/trip.json，共三天。\n- 时间按当地时区显示。\n\n# 验收\n- 示例数据能完整显示。\n- 加一个测试，覆盖没有行程的情况。\n- 深色和浅色各截一张图。\n\n做完直接回复：改了哪些文件，测试结果如何。";

fn told(core: &FakeCore, text: &str) {
    core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": text }] }));
}

/// The first session hears from the user, a bot, a session, one that is over, and that bot's
/// earlier session, in this order.
fn a_busy_session(core: &FakeCore) {
    for (folder, title) in [("trip", "旅行网站"), ("plans", "安排工作"), ("shop", "网店结算页")] {
        let address = core.add_session("omp", folder);
        core.set(&address, "title", json!(title));
    }
    let cwd = PathBuf::from(core.terminal("t1")["cwd"].as_str().unwrap());
    let config = cwd.parent().unwrap().join("config");
    std::fs::create_dir_all(&config).unwrap();
    let home = |address: &str, created: i64| {
        json!({ "id": address, "owner": "ann", "home": true, "address": address, "created": created })
    };
    let workspace = json!({
        "bots": [{ "id": "ann", "name": "小安", "mascot": "J1", "color": "#e0a458" }],
        "sessions": [home("t8", 1), home("t2", 2)],
    });
    std::fs::write(config.join("workspace.json"), workspace.to_string()).unwrap();

    told(core, "先看看这个项目，告诉我还缺什么。");
    core.say("t1", "首页和搜索已经能用，还缺行程页。");
    told(core, &format!("<hc from=\"t2\" reach=\"hc send t2 when done or stuck\">{TASK}</hc>"));
    core.say("t1", "收到，我先写数据，再写页面。");
    told(core, "<hc from=\"t3\">日期组件我改好了，你可以直接用。</hc>");
    told(core, "<hc from=\"t9 review\">测试都通过了。</hc>");
    told(core, "<hc from=\"t8\">做完记得回复。</hc>");
    core.reply("t1", "好的，马上用上。");
}

fn use_settings(t: &mut E2e, appearance: &str) {
    let settings = json!({ "language": "zh", "appearance": appearance }).to_string();
    std::fs::write(t.home.join("config/settings.jsonc"), settings).unwrap();
    let dark = appearance == "dark";
    t.until(appearance, |t| t.app(|app, _| app.theme.dark == dark && app.lang == Lang::Zh));
    t.run(500);
}

/// The cards on screen, from the top.
fn cards(t: &E2e) -> Vec<(String, Bounds<Pixels>)> {
    let ids = t.all("hc-card-").into_iter();
    let mut cards: Vec<_> = ids.filter_map(|id| t.find(&id).map(|at| (id, at))).collect();
    cards.sort_by(|a, b| f32::from(a.1.top()).total_cmp(&f32::from(b.1.top())));
    cards
}

/// What stands before the name on a card.
fn face(t: &mut E2e, card: &str) -> image::RgbaImage {
    let from = t.bounds(&card.replace("hc-card-", "hc-from-"));
    t.picture_of(Bounds::new(from.origin, gpui::size(px(20.0), from.size.height)))
}

#[test]
fn a_message_from_a_bot_or_a_session_does_not_look_like_the_users() {
    e2e(a_busy_session, |t| {
        t.open_session("t1");
        t.until_text("好的，马上用上。");
        t.until("four cards", |t| cards(t).len() == 4);
        for appearance in ["light", "dark"] {
            use_settings(t, appearance);
            t.shot(appearance);
        }

        // It stands where answers do, and as wide as they may be. The user's own is on the right.
        let answer = t.text_bounds("收到，我先写数据");
        let own = t.text_bounds("先看看这个项目");
        let all = cards(t);
        for (_, card) in &all {
            assert!((card.left() - answer.left()).abs() < px(2.0), "{card:?}, {answer:?}");
            assert!(own.right() < card.right() && own.left() > card.left() + px(100.0), "{own:?}");
        }

        // By name: a bot, a session, and one that is over by what it was called.
        for name in ["小安", "网店结算页", "review"] {
            assert!(t.sees(&format!("hc-name-{name}")), "{name}: {:?}", t.all("hc-name-"));
        }
        assert_eq!(t.all("hc-name-").len(), 3, "both sessions of the bot go by its name");
        let faces: Vec<_> = all.iter().map(|(id, _)| face(t, id)).collect();
        assert_same(&faces[0], &faces[3], "the bot's picture");
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            assert!(difference(&faces[a], &faces[b]) > 20, "{a} and {b} have the same picture");
        }

        // Only what the user wrote can be sent again.
        assert_eq!(t.all("msg-resend-").len(), 1);
        for (id, _) in &all {
            assert!(t.all("msg-copy-").contains(&id.replace("hc-card-", "msg-copy-")));
        }
    });
}

#[test]
fn a_long_message_from_another_session_is_folded_until_asked() {
    e2e(a_busy_session, |t| {
        t.open_session("t1");
        t.until_text("好的，马上用上。");
        t.until("four cards", |t| cards(t).len() == 4);
        t.run(500);
        let height = |t: &E2e| cards(t)[0].1.size.height;
        let folded = height(t);
        assert!(folded < px(170.0), "{folded:?}");
        // Short ones have nothing to unfold.
        let more = t.all("more-hc-");
        assert_eq!(more.len(), 1, "{more:?}");

        // Its text is copied whole.
        let (card, _) = cards(t)[0].clone();
        t.hover(&card);
        t.click(&card.replace("hc-card-", "msg-copy-"));
        assert_eq!(t.clipboard(), TASK);

        t.click(&more[0]);
        t.until("all of it", |t| {
            t.find(&card).is_none_or(|at| at.size.height > folded * 2.0)
        });
        t.run(600);
        t.shot("whole");
        t.wheel(-4000.0);
        t.run(300);
        // The user has it folded again.
        t.until("its last line", |t| t.sees(&more[0]) || { t.wheel(120.0); false });
        t.click(&more[0]);
        t.until("it folded", |t| {
            t.find(&card).is_some_and(|at| (at.size.height - folded).abs() < px(1.0))
        });
    });
}

#[test]
fn what_is_selected_in_a_message_from_another_session_is_copied_as_it_was_sent() {
    e2e(a_busy_session, |t| {
        t.open_session("t1");
        t.until_text("好的，马上用上。");
        t.until("four cards", |t| cards(t).len() == 4);
        t.run(500);
        let copied = |t: &mut E2e, from: Point<Pixels>, to: Point<Pixels>| {
            t.drag(from, to);
            t.keys("cmd-c");
            t.clipboard()
        };
        // Within what shows of a folded one: its second line, without what is hidden.
        let words = t.text_bounds("# 目标");
        let line = words.size.height / 4.0;
        let at = |n: f32| words.top() + line * (n + 0.5);
        let second = "给旅行网站加一个行程页，按天列出要去的地方。";
        let end = words.right() - px(2.0);
        assert_eq!(copied(t, point(words.left() + px(1.0), at(1.0)), point(end, at(1.0))), second);
        t.until("what is offered for it", |t| t.sees("selection-bar"));
        t.shot("folded");

        // Below the card is the answer, not the hidden rest. From before the card to there, all of
        // it is taken along.
        let answer = t.text_bounds("收到，我先写数据");
        assert!(answer.top() > words.bottom());
        let own = t.text_bounds("先看看这个项目");
        let all = copied(
            t,
            point(own.left() + px(1.0), own.center().y),
            point(answer.right() - px(1.0), answer.bottom() - px(4.0)),
        );
        assert!(all.contains(TASK), "{all}");
        assert!(all.starts_with("先看看") && all.ends_with("再写页面。"), "{all}");
        let answer_alone = copied(
            t,
            point(answer.left() + px(1.0), answer.center().y),
            point(answer.right() - px(1.0), answer.center().y),
        );
        assert_eq!(answer_alone, "收到，我先写数据，再写页面。");

        t.click_at(point(answer.right() - px(4.0), answer.bottom() + px(6.0)));
        let more = t.all("more-hc-").remove(0);
        t.click(&more);
        t.run(800);
        t.wheel(4000.0);
        t.run(300);
        let words = t.text_bounds("# 目标");
        let row = line;
        assert!(words.size.height > row * 15.0, "{words:?}");
        let at = |n: f32| words.top() + row * (n + 0.5);
        let some = copied(t, point(words.left() + px(1.0), at(3.0)), point(end, at(5.0)));
        assert_eq!(some, "# 要求\n- 每天一张卡片，写清时间、地点和怎么去。\n- 手机上一列，电脑上两列。");
        t.shot("open");
    });
}

/// Nobody filed the worker under the bot: it is there because the bot started it.
#[test]
fn what_a_worker_reports_to_its_bot_goes_by_the_workers_own_name() {
    let working = |core: &FakeCore| {
        let bot = core.add_session("omp", "plans");
        let cwd = PathBuf::from(core.terminal(&bot)["cwd"].as_str().unwrap());
        let config = cwd.parent().unwrap().join("config");
        std::fs::create_dir_all(&config).unwrap();
        let workspace = json!({
            "bots": [{ "id": "ann", "name": "小安", "mascot": "J1" }],
            "sessions": [{ "id": "s", "owner": "ann", "home": true, "address": bot, "created": 1 }],
        });
        std::fs::write(config.join("workspace.json"), workspace.to_string()).unwrap();
        let worker = core.add_child(&bot, "omp", "trip");
        core.set(&worker, "title", json!("旅行网站"));
        core.record(&worker, json!({ "role": "user", "content": "<hc from=\"t1\">加一个行程页。</hc>" }));
        core.reply(&worker, "加好了。");
        told(core, "<hc from=\"t2\">行程页做完了，测试通过。</hc>");
        core.reply(&bot, "收到，我来核对。");
    };
    e2e(working, |t| {
        t.click("sb-bot-ann");
        t.until_text("收到，我来核对。");
        t.until("its card", |t| cards(t).len() == 1);
        assert_eq!(t.all("hc-name-"), ["hc-name-旅行网站"]);
        t.run(500);
        t.shot("report");
        let from = cards(t)[0].0.replace("hc-card-", "hc-from-");
        t.click(&from);
        t.until("the worker", |t| t.is_open("t2"));
        t.until("who gave it the work", |t| t.all("hc-name-") == ["hc-name-小安"]);
        t.run(500);
        // Its row shows, though the bot was folded.
        assert_eq!(t.row("t2").as_deref(), Some("sb-pane-hc:t2"));
        let row = t.bounds("sb-active-row");
        assert!(row.top() >= t.bounds("sb-bot-ann").bottom());
        assert!(row.bottom() <= t.bounds("sb-chats-new-btn").top());
        t.shot("worker");

        let from = cards(t)[0].0.replace("hc-card-", "hc-from-");
        t.click(&from);
        t.until("the bot", |t| t.is_open("t1"));
        t.run(500);
        assert_eq!(t.bounds("sb-active-row"), t.bounds("sb-bot-ann"));
    });
}

#[test]
fn the_name_on_a_message_opens_the_session_it_is_from() {
    e2e(a_busy_session, |t| {
        t.open_session("t1");
        t.until_text("好的，马上用上。");
        t.until("four cards", |t| cards(t).len() == 4);
        t.run(500);
        let from = |t: &E2e, at: usize| cards(t)[at].0.replace("hc-card-", "hc-from-");
        // That session is over, so there is nowhere to go.
        let over = from(t, 2);
        t.click(&over);
        t.run(300);
        assert!(t.is_open("t1"));
        let shop = from(t, 1);
        t.click(&shop);
        t.until("the session it is from", |t| t.is_open("t3"));
    });
}
