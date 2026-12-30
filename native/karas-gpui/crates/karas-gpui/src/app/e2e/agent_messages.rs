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
        // Four lines, with room around a title.
        assert!(folded < px(200.0), "{folded:?}");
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
fn text_in_a_message_from_another_session_is_selected_and_copied() {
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
        // Within what shows of a folded one.
        let second = "给旅行网站加一个行程页，按天列出要去的地方。";
        let words = t.text_bounds(second);
        let (left, right) = (words.left() + px(1.0), words.right() - px(2.0));
        let y = words.center().y;
        assert_eq!(copied(t, point(left, y), point(right, y)), second);
        t.until("what is offered for it", |t| t.sees("selection-bar"));
        t.shot("folded");

        // Below the card is the answer, not the hidden rest. From before the card to there, all of
        // it is taken along, as it was sent.
        t.wheel(4000.0);
        t.run(300);
        let answer = t.text_bounds("收到，我先写数据");
        assert!(answer.top() > t.text_bounds(second).bottom());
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
        let from = t.text_bounds("要求");
        let to = t.text_bounds("手机上一列");
        let some = copied(t, point(from.left() + px(1.0), from.center().y), point(right, to.center().y));
        assert_eq!(some, "要求\n每天一张卡片，写清时间、地点和怎么去。\n手机上一列，电脑上两列。");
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

const PLAN: &str = "# 目标\n给旅行网站加一个**行程页**，按天列出要去的地方。\n\n## 要求\n- 每天一张卡片，写清时间、地点和怎么去。\n- 数据放在 `data/trip.json`，格式见[行程约定](https://example.com/trip)。\n- **不要**改首页。\n\n| 天 | 地点 | 交通 |\n| --- | --- | --- |\n| 1 | 老城区 | 步行 |\n| 2 | 海边 | 公交 |\n\n```ts\nexport type Stop = {\n  time: string\n  place: string\n}\n```\n\n做完直接回复：改了哪些文件，测试结果如何。";
/// What is no Markdown, though it looks like it.
const LOG: &str = "构建过了，日志在 /tmp/trip/build__final__.log：\n  ok   src/__init__.py\n  skip <vendor>/*.js";

fn a_plan_and_a_log(core: &FakeCore) {
    a_busy_session(core);
    told(core, &format!("<hc from=\"t2\">{PLAN}</hc>"));
    core.say("t1", "收到，先写数据。");
    told(core, &format!("<hc from=\"t3\">{LOG}</hc>"));
    core.reply("t1", "都看到了。");
}

#[test]
fn markdown_from_another_session_is_drawn_and_plain_text_stays_as_it_is() {
    e2e(a_plan_and_a_log, |t| {
        t.open_session("t1");
        t.until_text("都看到了。");
        t.run(500);
        for appearance in ["light", "dark"] {
            use_settings(t, appearance);
            t.shot(&format!("folded-{appearance}"));
        }
        assert!(t.text().contains(LOG), "{}", t.text());

        let (plan, _) = cards(t).into_iter().rev().nth(1).unwrap();
        t.click(&plan.replace("hc-card-", "more-hc-"));
        t.run(800);
        t.wheel(-4000.0);
        t.run(300);
        for appearance in ["light", "dark"] {
            use_settings(t, appearance);
            t.shot(&format!("whole-{appearance}"));
        }
        let text = t.text();
        assert!(text.contains("\n要求\n") && text.contains("\n不要改首页。\n"), "{text}");
        for mark in ["## 要求", "**不要**", "| --- |", "```ts", "](https"] {
            assert!(!text.contains(mark), "{mark}: {text}");
        }

        // It is quoted as it was sent.
        t.hover(&plan);
        t.click(&plan.replace("hc-card-", "msg-quote-"));
        t.until("the quote", |t| {
            let written = t.app(|app, cx| app.composer_input.read(cx).text().to_string());
            written.starts_with("> # 目标\n> 给旅行网站加一个**行程页**")
        });
    });
}

const FORM: &str = "```openui\nname = Input(\"name\", \"Your name\")\nform = Form(\"who\", [name], \"Send\")\nroot = Card(\"Who are you?\", [form])\n```";

/// What another session sends could otherwise ask for something and answer it in the user's name.
#[test]
fn a_form_from_another_session_is_only_code() {
    let sent = |core: &FakeCore| {
        a_busy_session(core);
        told(core, &format!("<hc from=\"t3\">{FORM}</hc>"));
        told(core, &format!("<hc from=\"t3\">Fill this in:\n\n{FORM}\n\nThanks.</hc>"));
        core.reply("t1", "没有填。");
    };
    e2e(sent, |t| {
        t.open_session("t1");
        t.until_text("没有填。");
        t.run(500);
        assert_eq!(t.text().matches("form = Form(\"who\", [name], \"Send\")").count(), 2);
        assert!(t.all("oui-").is_empty(), "{:?}", t.all("oui-"));
        assert!(!t.sees("card-dock"));
    });
}

#[test]
fn a_message_from_another_session_is_folded_between_its_lines() {
    let code = "```sh\ncd trip\nbun install\nbun run lint\nbun run test\nbun run build\nbun run start\n```";
    let diff = "```diff\n-a\n+b\n c\n-d\n+e\n f\n g\n```";
    let table = "| 页面 | 状态 |\n| --- | --- |\n| 首页 | 好了 |\n| 搜索 | 好了 |\n| 行程 | 在做 |\n| 结算 | 没做 |\n| 设置 | 没做 |";
    let long = [code, diff, table, "## 结果\n- 一\n- 二\n\n## 还缺\n- 三\n- 四\n- 五"];
    // Four lines with room between them, and code with as many lines as fit.
    let short = ["# 结果\n都通过了。\n\n# 下一步\n等你确认。", "```\n1\n2\n3\n4\n5\n```"];
    let sent = move |core: &FakeCore| {
        a_busy_session(core);
        for text in long.iter().chain(&short) {
            told(core, &format!("<hc from=\"t3\">{text}</hc>"));
        }
        core.reply("t1", "都看到了。");
    };
    e2e(sent, |t| {
        t.open_session("t1");
        t.until_text("都看到了。");
        t.run(800);
        t.shot("short");
        // A title is no larger than what the agent says.
        let title = t.text_bounds("下一步").size.height;
        assert!(title <= t.text_bounds("都看到了。").size.height, "{title:?}");
        let mut unfolds = 0;
        for _ in 0..3 {
            let on_screen = cards(t);
            for (id, card) in &on_screen {
                if card.top() < px(60.0) || card.bottom() > px(740.0) {
                    continue;
                }
                let more = id.replace("hc-card-", "more-hc-");
                if !t.sees(&more) {
                    continue;
                }
                let end = t.bounds(&more).top();
                assert!(card.size.height < px(240.0), "{id}: {card:?}");
                let mut shown = px(0.0);
                for (text, at) in crate::chat_selection::painted() {
                    if at.top() < card.top() || at.top() >= end || at.size.height < px(1.0)  {
                        continue;
                    }
                    // Of code, only some of the lines may show.
                    if text.contains("+b") {
                        shown = shown.max(end - card.top());
                        continue;
                    }
                    let line = if text.contains("bun") { 13.0 * 0.885 * 1.48 } else { f32::from(at.size.height) };
                    let lines = f32::from(at.size.height) / line;
                    assert!(at.size.height > px(15.0), "{text} is cut: {at:?}");
                    assert!((lines - lines.round()).abs() < 0.12, "{text} is cut: {at:?}");
                    assert!(at.bottom() <= end, "{text}: {at:?}, {end:?}");
                    shown = shown.max(at.bottom() - card.top());
                }
                // Below the name there are about four lines.
                assert!(shown > px(95.0), "{id} shows {shown:?}");
                unfolds += 1;
            }
            t.shot(&format!("long-{unfolds}"));
            t.move_to(point(px(850.0), px(400.0)), None);
            t.wheel(420.0);
            t.run(200);
        }
        assert!(unfolds >= 4, "{unfolds}");
        // Only the long ones, and the plan above them, unfold.
        assert_eq!(all_that_unfold(t), 5);
    });
}

/// How many messages from others are folded in all of the conversation.
fn all_that_unfold(t: &mut E2e) -> usize {
    let mut found = std::collections::BTreeSet::new();
    t.wheel(-8000.0);
    for _ in 0..12 {
        t.run(60);
        found.extend(t.all("more-hc-"));
        t.wheel(300.0);
    }
    found.len()
}

#[test]
fn what_is_searched_for_unfolds_the_message_it_is_in() {
    e2e(a_busy_session, |t| {
        t.open_session("t1");
        t.until_text("好的，马上用上。");
        t.until("four cards", |t| cards(t).len() == 4);
        t.run(500);
        let height = |t: &E2e| cards(t).iter().map(|(_, at)| f32::from(at.size.height)).fold(0.0, f32::max);
        let folded = height(t);
        t.keys("cmd-f");
        t.type_text("trip.json");
        t.until("all of it", |t| height(t) > folded * 2.0);
        t.run(500);
        t.shot("found");
        t.click("chat-find-close-btn");
        t.until("it folded", |t| (height(t) - folded).abs() < 1.0);
    });
}
