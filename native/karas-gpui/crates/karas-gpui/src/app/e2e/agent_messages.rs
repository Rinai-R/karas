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
pub(super) fn a_busy_session(core: &FakeCore) {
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
pub(super) fn cards(t: &E2e) -> Vec<(String, Bounds<Pixels>)> {
    let ids = t.all("hc-card-").into_iter();
    let mut cards: Vec<_> = ids.filter_map(|id| t.find(&id).map(|at| (id, at))).collect();
    cards.sort_by(|a, b| f32::from(a.1.top()).total_cmp(&f32::from(b.1.top())));
    cards
}

/// Unfolds or folds the message on a card by its line.
fn toggle(t: &mut E2e, card: &str) {
    t.click(&card.replace("hc-card-", "hc-row-"));
    t.run(800);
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
            t.hover(id);
            assert!(t.sees(&id.replace("hc-card-", "msg-copy-")), "{id}");
            assert!(t.sees(&id.replace("hc-card-", "msg-quote-")), "{id}");
        }
    });
}

#[test]
fn a_message_from_another_session_is_a_line_that_unfolds() {
    e2e(a_busy_session, |t| {
        t.open_session("t1");
        t.until_text("好的，马上用上。");
        t.until("four cards", |t| cards(t).len() == 4);
        t.run(500);
        let height = |t: &E2e, card: &str| t.find(card).map_or(0.0, |at| f32::from(at.size.height));
        let all = cards(t);
        for (id, at) in &all {
            assert!(at.size.height < px(30.0), "{id}: {at:?}");
        }
        // One after the other they stand close together.
        assert!(all[2].1.top() - all[1].1.bottom() < px(8.0), "{all:?}");
        assert!(all[3].1.top() - all[2].1.bottom() < px(8.0), "{all:?}");

        // Its text is copied whole.
        let card = all[0].0.clone();
        t.hover(&card);
        t.click(&card.replace("hc-card-", "msg-copy-"));
        assert_eq!(t.clipboard(), TASK);
        assert!(height(t, &card) < 30.0, "copying doesn't unfold it");

        // Short ones have nothing to unfold.
        toggle(t, &all[1].0);
        assert_eq!(height(t, &all[1].0), f32::from(all[1].1.size.height));
        assert!(t.all("hc-ground-").is_empty());

        toggle(t, &card);
        let some = height(t, &card);
        assert!((100.0..200.0).contains(&some), "{some}");
        t.shot("some");
        let more = card.replace("hc-card-", "more-hc-");
        t.click(&more);
        t.run(800);
        assert!(height(t, &card) > some * 1.5, "{}", height(t, &card));
        t.shot("whole");

        // Folded and unfolded again, it starts out short.
        toggle(t, &card);
        assert!(height(t, &card) < 30.0);
        toggle(t, &card);
        assert!((height(t, &card) - some).abs() < 1.0, "{}", height(t, &card));
    });
}

/// GPUI's own ellipsis ends up outside after Chinese punctuation.
#[test]
fn a_line_that_is_too_long_ends_in_an_ellipsis_and_unfolds() {
    let long = "测试，都，通过，了，".repeat(12);
    let sent = move |core: &FakeCore| {
        a_busy_session(core);
        told(core, &format!("<hc from=\"t3\">{long}</hc>"));
        core.reply("t1", "看到了。");
    };
    e2e(sent, |t| {
        t.open_session("t1");
        t.until_text("看到了。");
        t.run(500);
        t.move_to(point(px(150.0), px(650.0)), None);
        t.run(300);
        let (card, at) = cards(t).pop().unwrap();
        // The line ends within a letter's width of the room for the chevron.
        let end = at.right() - px(20.0 + 8.0);
        let part = t.picture_of(Bounds::new(point(end - px(24.0), at.top()), size(px(24.0), at.size.height)));
        let ground = *part.get_pixel(0, 0);
        let ink = |x: u32, rows: std::ops::Range<u32>| {
            rows.into_iter().any(|y| part.get_pixel(x, y).0[0].abs_diff(ground.0[0]) > 24)
        };
        let (width, height) = part.dimensions();
        let last = (0..width).rev().find(|x| ink(*x, 0..height)).expect("the line is empty at its end");
        // The dots are low, so there is nothing above them.
        let dots = 8 * width / 24;
        assert!(last >= dots && !(last - dots..=last).any(|x| ink(x, 0..height / 2)), "no ellipsis");
        t.shot("cut");
        toggle(t, &card);
        assert!(t.sees(&card.replace("hc-card-", "hc-ground-")));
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
            // What says so moves the text up, and down again once it goes.
            t.until("nothing said of it", |t| t.app(|app, _| app.status_banner.is_none()));
            t.run(500);
            t.clipboard()
        };
        let whole = |at: Bounds<Pixels>| {
            (point(at.left() + px(1.0), at.center().y), point(at.right() - px(1.0), at.center().y))
        };
        // A folded one is taken along whole, as it was sent.
        let own = t.text_bounds("先看看这个项目");
        let answer = t.text_bounds("收到，我先写数据");
        let all = copied(t, whole(own).0, whole(answer).1);
        assert!(all.contains(TASK), "{all}");
        assert!(all.starts_with("先看看") && all.ends_with("再写页面。"), "{all}");
        // One that is only a line has text like any other.
        let short = t.text_bounds("日期组件我改好了");
        assert_eq!(copied(t, whole(short).0, whole(short).1), "日期组件我改好了，你可以直接用。");
        t.until("what is offered for it", |t| t.sees("selection-bar"));

        let (card, _) = cards(t)[0].clone();
        toggle(t, &card);
        let second = t.text_bounds("给旅行网站加一个行程页");
        assert_eq!(copied(t, whole(second).0, whole(second).1), "给旅行网站加一个行程页，按天列出要去的地方。");
        // Below it is the answer, not the hidden rest.
        let answer = t.text_bounds("收到，我先写数据");
        assert_eq!(copied(t, whole(answer).0, whole(answer).1), "收到，我先写数据，再写页面。");

        // What is offered for the selection lies over the button.
        t.click_at(point(px(850.0), px(700.0)));
        t.click(&card.replace("hc-card-", "more-hc-"));
        t.run(800);
        let from = t.text_bounds("要求");
        let to = t.text_bounds("手机上一列");
        let some = copied(t, whole(from).0, whole(to).1);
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
        let mut last = cards(t).into_iter().rev().map(|(id, _)| id);
        let (log, plan) = (last.next().unwrap(), last.next().unwrap());
        toggle(t, &log);
        assert!(t.text().contains(LOG), "{}", t.text());
        toggle(t, &log);
        toggle(t, &plan);
        t.click(&plan.replace("hc-card-", "more-hc-"));
        t.run(800);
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
        t.wheel(4000.0);
        let row = plan.replace("hc-card-", "hc-row-");
        t.until("its line", |t| t.sees(&row) || { t.wheel(-60.0); false });
        t.hover(&row);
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
fn an_unfolded_message_is_cut_between_its_lines() {
    let code = "```sh\ncd trip\nbun install\nbun run lint\nbun run test\nbun run build\nbun run start\n```";
    let diff = "```diff\n-a\n+b\n c\n-d\n+e\n f\n g\n```";
    let table = "| 页面 | 状态 |\n| --- | --- |\n| 首页 | 好了 |\n| 搜索 | 好了 |\n| 行程 | 在做 |\n| 结算 | 没做 |\n| 设置 | 没做 |";
    let long = [code, diff, table, "# 结果\n都通过了。\n\n# 下一步\n等你确认。"];
    // Lines with room between them, and code with as many lines as fit.
    let short = ["# 结果\n都通过了。\n\n等你确认。", "```\n1\n2\n```"];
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
        t.run(500);
        let all: Vec<_> = cards(t).into_iter().map(|(id, _)| id).skip(4).collect();
        for (n, id) in all.iter().enumerate() {
            toggle(t, id);
            t.shot(&format!("{n}"));
            let more = t.find(&id.replace("hc-card-", "more-hc-"));
            assert_eq!(more.is_some(), n < long.len(), "{n}");
            let Some(more) = more else {
                toggle(t, id);
                continue;
            };
            let card = t.bounds(id);
            assert!(card.size.height < px(260.0), "{n}: {card:?}");
            for (text, at) in crate::chat_selection::painted() {
                let is_code = text.contains("bun install") || text.contains("+b");
                if at.top() < card.top() || at.top() >= more.top() || at.size.height < px(1.0) || is_code {
                    continue;
                }
                assert!(at.size.height > px(15.0) && at.bottom() <= more.top(), "{text} is cut: {at:?}");
            }
            toggle(t, id);
        }
    });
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
        // It can't be folded away while it is what was found.
        let found = cards(t).into_iter().find(|(_, at)| at.size.height > px(100.0)).unwrap().0;
        t.click(&found.replace("hc-card-", "hc-row-"));
        t.run(500);
        assert!(height(t) > folded * 2.0);
        t.click("chat-find-close-btn");
        t.until("it folded", |t| (height(t) - folded).abs() < 1.0);
    });
}
