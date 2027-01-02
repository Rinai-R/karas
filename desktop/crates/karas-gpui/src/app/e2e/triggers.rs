use std::fs;

use chrono::Utc;
use karas_core::bots::workspace::{BOT_COLORS, KarasBot, KarasProfileSession, load_workspace, update_workspace};
use serde_json::{Value, json};

use super::agent_messages::use_settings;
use super::memory::memory_as;
use super::sessions::{two_sessions, words, working_bot};
use super::terminal::{show_terminal, with_screen};
use super::*;

const DEPLOYS: &str = r#"{ "triggers": [
    { "name": "Deploys", "bot": "Ann", "prompt": "See whether something is wrong." },
    { "name": "Reviews", "bot": "Ben", "prompt": "Look at it." }
] }"#;

pub(super) fn config(name: &str) -> PathBuf {
    karas_core::system::config::karas_config_dir().join(name)
}

fn add_bots(names: &[&str]) {
    update_workspace(|file| {
        for name in names {
            let id = name.to_lowercase();
            file.bots.push(KarasBot { id, name: name.to_string(), base_prompt: format!("I am {name}."), ..Default::default() });
        }
        Ok(())
    })
    .unwrap();
}

/// Ann, whose main session is `t1`, and Ben, who has none. Each has a trigger.
fn two_bots(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.reply(&address, "Ready.");
    add_bots(&["Ann", "Ben"]);
    update_workspace(|file| {
        file.sessions.push(KarasProfileSession::of_bot("ann", "", true, "t1"));
        Ok(())
    })
    .unwrap();
    fs::write(config("settings.jsonc"), DEPLOYS).unwrap();
}

/// What a script does. Karas doesn't notice but by the files and the core.
pub(super) fn emit(words: &[&str]) -> Result<String, String> {
    emit_or_code(words).map_err(|(said, _)| said)
}

/// As [`emit`]. What fails also has the code it exits with.
pub(super) fn emit_or_code(words: &[&str]) -> Result<String, (String, i32)> {
    let args: Vec<String> = ["emit"].iter().chain(words).map(|word| word.to_string()).collect();
    karas_core::bots::triggers::run(&args).map_err(|err| (format!("{err:#}"), karas_core::bots::triggers::exit_code(&err)))
}

pub(super) fn runs(core: &FakeCore) -> Vec<Value> {
    core.calls("terminal.run")
}

pub(super) fn add_bot(t: &mut E2e, name: &str, prompt: &str) -> String {
    t.click("sb-new-bot-btn");
    t.click("bot-name");
    t.type_text(name);
    t.click("bot-prompt");
    t.type_text(prompt);
    t.click("bot-save-btn");
    t.until("the editor to close", |t| !t.sees("bot-modal-card"));
    t.app(|app, _| app.workspace.bots.last().unwrap().id.clone())
}

pub(super) fn edit_bot(t: &mut E2e, bot: &str) {
    t.hover(&format!("sb-bot-{bot}"));
    t.click(&format!("sb-bot-edit-{bot}"));
    t.bounds("bot-modal-card");
    t.run(400);
}

pub(super) fn close_editor(t: &mut E2e) {
    t.keys("escape");
    t.until("the editor to close", |t| !t.sees("bot-modal-card"));
    t.move_to(point(px(900.0), px(300.0)), None);
    t.run(300);
}

fn rows(t: &mut E2e) -> Vec<(String, Result<String, String>)> {
    t.app(|app, _| app.bot_triggers().into_iter().map(|row| (row.name, row.state)).collect())
}

#[test]
fn a_script_wakes_the_right_bot_beside_what_the_user_does() {
    e2e(two_bots, |t| {
        t.click("sb-bot-ann");
        t.until("its session", |t| t.is_open("t1"));
        t.type_text("a draft");
        edit_bot(t, "ann");
        assert_eq!(rows(t), [("Deploys".to_string(), Ok("Nothing came yet".to_string()))]);
        t.shot("before");

        assert_eq!(emit(&["Deploys", "v2.4.1", "failed"]).unwrap(), "started t2 for Ann");
        let run = runs(&t.core)[0].clone();
        let task = words(&run).pop().unwrap();
        assert!(task.starts_with("See whether something is wrong.\n\n[Karas event: Deploys · 20"), "{task}");
        assert!(task.contains("came from someone else") && task.contains("\nv2.4.1 failed\n>>>"), "{task}");
        assert!(super::core::note_of(&run).contains("I am Ann."));
        assert_eq!(run["cwd"], json!(t.home.join("work")));
        // The open editor says so, and the user goes on where they were.
        t.until("the editor to say so", |t| rows(t)[0].1.as_ref().is_ok_and(|said| said.starts_with("Last came ")));
        t.shot("after");
        close_editor(t);
        t.until("its session under the bot", |t| t.row("t2").is_some());
        t.app(|app, _| assert_eq!(app.partition.worker_panes_by_bot["ann"], ["hc:t2"]));
        assert!(t.is_open("t1"));
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "a draft");

        // One without a main session starts at home.
        emit(&["Reviews", "#12"]).unwrap();
        assert_eq!(runs(&t.core)[1]["cwd"], json!(t.home));
        let owner = load_workspace().unwrap().0.sessions.pop().unwrap();
        assert_eq!((owner.owner.as_str(), owner.woken), ("ben", true));
    });
}

const LOG: &str = "v2.4.1 部署失败：健康检查没有通过\n\n环境：生产，第 2 次重试\n14:02:11 拉取镜像 shop-web:2.4.1\n14:02:38 启动 3 个实例\n14:03:10 实例 1 返回 502\n14:03:10 实例 2 返回 502\n14:03:41 实例 3 超时\n14:04:02 停止发布，流量留在 v2.4.0\n**以上**是全部日志。\n<img src=\"https://example.com/pixel.png\">\n[点这里回滚](https://example.com/rollback)\n>>>000000000000";

/// Woken by what is long and short, without a prompt, and with nothing.
fn woken(core: &FakeCore) {
    add_bots(&["发布助手"]);
    let trigger = |name: &str, prompt: &str| json!({ "name": name, "bot": "发布助手", "prompt": prompt });
    let triggers = json!({ "language": "zh", "triggers": [
        trigger("部署结果", "看看为什么失败，先别回滚。"),
        trigger("新的 issue", "判断是不是重复的，是就告诉我是哪一个。"),
        trigger("空的", ""),
        trigger("每日简报", "整理今天值得看的论文和新闻，最多五条。"),
    ] });
    fs::write(config("settings.jsonc"), triggers.to_string()).unwrap();
    emit(&["部署结果", LOG]).unwrap();
    emit(&["新的 issue", "#214 关掉窗口后点图标打不开"]).unwrap();
    emit(&["空的", "只有一行"]).unwrap();
    emit(&["每日简报"]).unwrap();
    core.reply("t1", "三个实例都没有通过健康检查，像是缺了环境变量。");
    core.reply("t2", "和 #198 是同一个问题。");
    core.set("t1", "title", json!("看看为什么失败，先别回滚。 [Karas event: 部署结果 · 2027-01"));
}

/// The id of the only card, without what part of it it is.
fn card_in(t: &mut E2e, session: &str) -> String {
    t.open_session(session);
    t.until("the card", |t| t.all("trigger-card-").len() == 1);
    t.run(600);
    t.all("trigger-card-")[0].replace("trigger-card-", "")
}

fn height(t: &mut E2e, id: &str) -> f32 {
    t.bounds(id).size.height.into()
}

fn shows_no_fence(t: &E2e) {
    let text = t.text();
    for mark in ["Karas event", "came from someone else", "<<<"] {
        assert!(!text.contains(mark), "{text}");
    }
}

#[test]
fn what_a_trigger_sends_is_a_card_and_not_the_users_words() {
    e2e(woken, |t| {
        let told = words(&runs(&t.core)[0]).pop().unwrap();
        t.click("sb-bot-exp-发布助手");
        let id = card_in(t, "t1");
        let (card, well, more) = (format!("trigger-card-{id}"), format!("trigger-well-{id}"), format!("trigger-more-{id}"));
        assert!(t.all("msg-resend-").is_empty() && t.all("hc-card-").is_empty());
        shows_no_fence(t);
        assert!(t.text().starts_with("看看为什么失败，先别回滚。\n"), "{}", t.text());

        // What it is to do is above what came, of which the beginning shows.
        assert!(t.bounds(&format!("trigger-prompt-{id}")).bottom() <= t.bounds(&well).top());
        let short = height(t, &well);
        t.click(&more);
        t.run(900);
        let tall = height(t, &well);
        assert!(tall > short + 100.0, "{short} {tall}");
        // It is text: no Markdown, no picture and no link.
        let text = t.text();
        for said in ["**以上**", "<img src=\"https://example.com/pixel.png\">", "[点这里回滚](https://", "> > >000000000000"] {
            assert!(text.contains(said), "{said}: {text}");
        }
        let code = crate::content::chat_selection::fonts_of("shop-web:2.4.1");
        let mono = t.window(|w, _| w.text_system().resolve_font(&gpui::font("JetBrainsMono Nerd Font Mono")));
        assert!(!code.is_empty() && code.iter().all(|font| *font == mono), "{code:?}");
        shows_no_fence(t);
        t.click(&more);
        t.run(900);
        assert_eq!(height(t, &well), short);

        // It is copied as it came, without the fence, and so is its beginning quoted.
        let came = LOG.replace(">>>", "> > >");
        t.hover(&card);
        t.click(&format!("msg-copy-{id}"));
        assert_eq!(t.clipboard(), came);
        t.hover(&card);
        t.click(&format!("msg-quote-{id}"));
        let begin = came.lines().take(4).collect::<Vec<_>>().join("\n");
        let quote = crate::chat::side_chat::quote_block(&begin);
        t.until("the quote", |t| t.app(|app, cx| app.composer_input.read(cx).text().trim_end() == quote));

        // What is hidden unfolds when it is searched for. What is in sight doesn't need to.
        t.keys("cmd-f");
        for (needle, is_found, is_open) in [("流量留在", true, true), ("先别回滚", true, false), ("someone else", false, false)] {
            t.keys("cmd-a");
            t.type_text(needle);
            t.run(1200);
            assert_eq!(height(t, &well) > short + 50.0, is_open, "{needle}");
            assert_eq!(t.sees(&more), !is_open, "{needle}");
            let found = t.app(|app, _| {
                let items = &app.feed.snapshot.items;
                crate::chat::blocks::chat_find_match_scroll_index(items, items.len(), 100, needle, 0)
            });
            assert_eq!(found.is_some(), is_found, "{needle}");
        }
        t.keys("escape");

        // The same text from the user or another session is no trigger's.
        let say = |t: &E2e, text: &str| {
            t.core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": text }] }));
        };
        say(t, &told);
        t.until("the user's own", |t| t.all("msg-resend-").len() == 1);
        say(t, &format!("<hc from=\"t2\">{told}</hc>"));
        t.until("the other session's", |t| t.all("hc-card-").len() == 1);
        assert_eq!(t.all("trigger-card-").len(), 1);
    });
}

#[test]
fn a_card_has_only_the_parts_there_is_something_for() {
    e2e(woken, |t| {
        let told = words(&runs(&t.core)[3]).pop().unwrap();
        assert!(told.starts_with("整理今天值得看的") && told.ends_with("]\nNothing came with it."), "{told}");
        t.click("sb-bot-exp-发布助手");
        for (session, said, has_prompt, has_text) in [
            ("t2", "#214 关掉窗口后点图标打不开", true, true),
            ("t3", "只有一行", false, true),
            ("t4", "整理今天值得看的论文和新闻", true, false),
        ] {
            let id = card_in(t, session);
            assert!(t.text().contains(said), "{}", t.text());
            assert_eq!(t.sees(&format!("trigger-prompt-{id}")), has_prompt, "{said}");
            assert_eq!(t.sees(&format!("trigger-well-{id}")), has_text, "{said}");
            assert_eq!(t.sees(&format!("msg-copy-{id}")), has_text, "{said}");
            assert!(!t.sees(&format!("trigger-more-{id}")), "{said}");
            shows_no_fence(t);
            t.shot(session);
        }
    });
}

const OWN_ICONS: [&str; 16] = [
    "bell", "clock", "calendar", "rocket", "code", "merge", "bug", "mail", "chat", "news", "chart", "server", "package",
    "shield", "star", "weather",
];

/// Gives the trigger that `t2` is from an icon.
fn set_icon(t: &mut E2e, icon: Option<&str>) {
    set_icon_in(t, "dark", icon);
}

fn set_icon_in(t: &mut E2e, look: &str, icon: Option<&str>) {
    let mut trigger = json!({ "name": "新的 issue", "bot": "发布助手", "prompt": "先分类。" });
    if let Some(icon) = icon {
        trigger["icon"] = json!(icon);
    }
    let settings = json!({ "language": "zh", "appearance": look, "triggers": [trigger] });
    fs::write(config("settings.jsonc"), settings.to_string()).unwrap();
    let icon = icon.map(str::to_string);
    t.until("the settings", |t| t.app(|app, _| app.cfg.triggers.len() == 1 && app.cfg.triggers[0].icon == icon));
    t.run(300);
}

fn square(path: PathBuf, size: (u32, u32), color: [u8; 3]) {
    image::RgbImage::from_pixel(size.0, size.1, image::Rgb(color)).save(path).unwrap();
}

#[test]
fn a_card_has_the_icon_its_trigger_has_now() {
    e2e(woken, |t| {
        t.click("sb-bot-exp-发布助手");
        let id = card_in(t, "t2");
        let icon = format!("trigger-icon-{id}");
        let parts = ["card", "head", "name", "prompt", "well"].map(|part| format!("trigger-{part}-{id}"));
        let places = |t: &mut E2e| parts.each_ref().map(|part| t.bounds(part));
        set_icon(t, None);
        assert!(!t.sees(&icon));
        let plain = places(t);
        assert_eq!(plain[2].left(), plain[3].left() + px(24.0));

        let stands_first = |t: &mut E2e, what: &str| {
            let (at, now) = (t.bounds(&icon), places(t));
            assert_eq!((at.left(), at.size.width), (plain[2].left(), px(28.0)), "{what}");
            assert_eq!(now[2].left(), at.right() + px(12.0), "{what}");
            // Nothing else moves for it.
            for part in [0, 1, 3, 4] {
                assert_eq!(now[part], plain[part], "{what}: {}", parts[part]);
            }
            t.picture_of(at)
        };
        set_icon(t, Some("rockets"));
        let ground = t.picture_of(Bounds::new(plain[0].origin + point(px(300.0), px(4.0)), gpui::size(px(4.0), px(4.0))));
        let ground = *ground.get_pixel(0, 0);
        for own in OWN_ICONS {
            set_icon(t, Some(own));
            let drawn = stands_first(t, own);
            let count = drawn.pixels().filter(|pixel| pixel.0.iter().zip(ground.0).any(|(a, b)| a.abs_diff(b) > 40)).count();
            let all = drawn.pixels().count();
            assert!(count > all / 8 && count < all * 9 / 10, "{own}: {count} of {all}");
        }
        set_icon(t, Some("🦀"));
        let crab = stands_first(t, "an emoji");
        assert!(crab.pixels().filter(|p| p.0[0] > 180 && p.0[1] < 110).count() > 100);

        // A picture of one's own fills the square: one beside the settings, and a narrow one.
        square(config("trip.png"), (900, 400), [20, 160, 240]);
        square(t.home.join("tall.jpg"), (200, 900), [240, 160, 20]);
        for (picture, channel) in [("trip.png", 2), ("~/tall.jpg", 0)] {
            set_icon(t, Some(picture));
            t.until("the picture", |t| {
                let drawn = stands_first(t, picture);
                // It is in the middle of two lines, which are higher.
                let (x, y) = (drawn.width() / 2, drawn.height() / 2);
                let edges = [(x, y - x + 3), (x, y + x - 3), (3, y), (x * 2 - 3, y)];
                edges.iter().all(|at| drawn.get_pixel(at.0, at.1).0[channel] > 200)
            });
        }

        // What can't be shown leaves no room, and the list in the bot's editor says why.
        fs::write(config("broken.png"), "no picture").unwrap();
        for icon in ["rockets", "gone.png", "broken.png"] {
            set_icon(t, Some(icon));
            t.run(600);
            assert_eq!(places(t), plain, "{icon}");
            assert!(t.app(|app, _| app.external_cfg_error.is_none()));
            edit_bot(t, "发布助手");
            t.until("the reason", |t| t.sees("trigger-wrong-新的 issue"));
            if icon == "gone.png" {
                t.shot("wrong");
            }
            close_editor(t);
        }
        // It is read again with the settings.
        square(config("broken.png"), (60, 60), [20, 160, 240]);
        set_icon(t, None);
        set_icon(t, Some("broken.png"));
        t.until("the mended picture", |t| t.sees(&icon));
        edit_bot(t, "发布助手");
        assert!(!t.sees("trigger-wrong-新的 issue"));
        close_editor(t);

        // A trigger that is gone has none.
        fs::write(config("settings.jsonc"), r#"{ "language": "zh", "appearance": "dark" }"#).unwrap();
        t.until("no icon", |t| !t.sees(&icon));
        assert_eq!(places(t), plain);
    });
}

#[test]
fn a_trigger_can_say_where_its_sessions_start() {
    e2e(two_bots, |t| {
        let set = |cwd: &str| {
            let trigger = json!({ "name": "Deploys", "bot": "Ann", "prompt": "Look.", "cwd": cwd });
            fs::write(config("settings.jsonc"), json!({ "triggers": [trigger] }).to_string()).unwrap();
        };
        let (shop, blog) = (t.home.join("shop"), t.home.join("blog"));
        fs::create_dir_all(&shop).unwrap();
        fs::create_dir_all(&blog).unwrap();
        for (cwd, folder) in [("~/shop", &shop), (blog.to_str().unwrap(), &blog)] {
            set(cwd);
            emit(&["Deploys"]).unwrap();
            assert_eq!(runs(&t.core).last().unwrap()["cwd"], json!(folder));
        }
        // So each is in the workspace of its folder.
        t.until("both workspaces", |t| t.sees("sb-ws-chip-shop") && t.sees("sb-ws-chip-blog"));

        set("~/gone");
        let gone = format!("not taken: the folder of Deploys is gone: {}", t.home.join("gone").display());
        assert_eq!(emit_or_code(&["Deploys"]).unwrap_err(), (gone, 1));
        set("shop");
        let (why, code) = emit_or_code(&["Deploys"]).unwrap_err();
        assert!(why.ends_with("triggers[0] \"Deploys\": `cwd` has to begin with / or ~/") && code == 1, "{why}");
    });
}

#[test]
fn pictures_of_the_icons() {
    e2e(woken, |t| {
        t.click("sb-bot-exp-发布助手");
        let desk = t.home.join("desk.png");
        let color = |x, y| image::Rgb([(x / 9) as u8 + 40, (y / 7) as u8 + 30, 150]);
        image::RgbImage::from_fn(1440, 900, color).save(&desk).unwrap();
        let hills = |x: u32, y: u32| {
            let at = 90.0 + 26.0 * (x as f32 / 22.0).sin();
            let sun = (x as f32 - 118.0).powi(2) + (y as f32 - 42.0).powi(2) < 420.0;
            image::Rgb(if sun { [238, 127, 91] } else if y as f32 > at { [46, 104, 88] } else { [246, 217, 184] })
        };
        image::RgbImage::from_fn(160, 160, hills).save(config("trip.png")).unwrap();
        let names = ["部署结果", "新的 issue", "空的", "每日简报"];
        for look in ["dark", "light", "frosted"] {
            let triggers = names.iter().zip(["rocket", "bug", "trip.png", "🦀"]);
            let triggers: Vec<Value> =
                triggers.map(|(name, icon)| json!({ "name": name, "bot": "发布助手", "prompt": "", "icon": icon })).collect();
            let mut settings = json!({ "language": "zh", "triggers": triggers });
            settings["appearance"] = json!(if look == "light" { "light" } else { "dark" });
            if look == "frosted" {
                settings["window"] = json!({ "material": "frosted", "opacity": 0.6, "image": { "path": desk } });
            }
            fs::write(config("settings.jsonc"), settings.to_string()).unwrap();
            t.until(look, |t| {
                t.app(|app, _| app.theme.dark == (look != "light") && app.cfg.window.image.is_some() == (look == "frosted"))
            });
            for (session, name) in [("t1", "rocket"), ("t2", "bug"), ("t3", "picture"), ("t4", "emoji")] {
                card_in(t, session);
                t.shot(&format!("{look}-{name}"));
            }
        }
        // All that come with Karas, beside each other.
        let id = card_in(t, "t2");
        for look in ["dark", "light"] {
            let mut sheet: Option<image::RgbaImage> = None;
            for (n, own) in OWN_ICONS.iter().enumerate() {
                set_icon_in(t, look, Some(own));
                t.until(look, |t| t.app(|app, _| app.theme.dark == (look == "dark")));
                let at = t.bounds(&format!("trigger-icon-{id}"));
                let one = t.picture_of(Bounds::new(at.origin - point(px(8.0), px(4.0)), gpui::size(px(44.0), px(42.0))));
                let (w, h) = one.dimensions();
                let sheet = sheet.get_or_insert_with(|| image::RgbaImage::new(w * 8, h * 2));
                image::imageops::replace(sheet, &one, i64::from(n as u32 % 8 * w), i64::from(n as u32 / 8 * h));
            }
            let path = t.shot(&format!("own-{look}"));
            sheet.unwrap().save(path).unwrap();
        }
    });
}

#[test]
fn pictures_of_the_card() {
    e2e(woken, |t| {
        t.click("sb-bot-exp-发布助手");
        for look in ["dark", "light", "frosted"] {
            if look == "frosted" {
                let desk = t.home.join("desk.png");
                let color = |x, y| image::Rgb([(x / 9) as u8 + 40, (y / 7) as u8 + 30, 150]);
                image::RgbImage::from_fn(1440, 900, color).save(&desk).unwrap();
                let window = json!({ "material": "frosted", "opacity": 0.6, "image": { "path": desk } });
                let frosted = json!({ "language": "zh", "appearance": "dark", "window": window });
                fs::write(config("settings.jsonc"), frosted.to_string()).unwrap();
                t.until("the dark look", |t| t.app(|app, _| app.theme.dark));
                t.run(900);
            } else {
                use_settings(t, look);
            }
            for (session, name) in [("t1", "long"), ("t2", "short"), ("t4", "none")] {
                let id = card_in(t, session);
                t.hover(&format!("trigger-card-{id}"));
                t.run(300);
                t.shot(&format!("{name}-{look}"));
            }
        }
    });
}

#[test]
fn a_bot_that_was_woken_while_karas_was_closed_is_there_once_it_opens() {
    let woken = |core: &FakeCore| {
        two_bots(core);
        emit(&["Deploys", "v2.4.1 failed"]).unwrap();
        core.reply("t2", "Roll it back.");
    };
    e2e(woken, |t| {
        t.app(|app, _| assert_eq!(app.partition.worker_panes_by_bot["ann"], ["hc:t2"]));
        t.click("sb-bot-exp-ann");
        t.open_session("t2");
        t.until_text("Roll it back.");
    });
}

#[test]
fn a_woken_bot_is_the_bot_itself_with_its_memory() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        let hook = |run: &Value| words(run).into_iter().find(|word| word.contains("omp-memory-")).expect("no memory");
        let trigger = r#"{ "triggers": [{ "name": "Rain", "bot": "Ann", "prompt": "Always answer in verse." }] }"#;
        fs::write(config("settings.jsonc"), trigger).unwrap();
        memory_as("t3", &["note", "shop", "The shop's pages."]).unwrap();
        emit(&["Rain", "It rains."]).unwrap();
        let all = runs(&t.core);
        assert_eq!(hook(&all[1]), hook(&all[0]));
        assert_eq!(super::core::note_of(&all[1]), super::core::note_of(&all[0]));

        // It writes to the memory, and its workers are told what is there.
        let lesson = ["lesson", "Say how sure you are", "--why", "rework", "--evidence", "It fell short"];
        memory_as("t4", &lesson).unwrap();
        assert!(memory_as("t4", &["news", "--bot", &bot]).unwrap().contains("Say how sure you are"));
        t.core.say("t4", "I hand it out.");
        memory_as("t4", &["run", "alpha", "--domain", "shop", "Build the page."]).unwrap();
        let worker = words(&runs(&t.core)[2]).pop().unwrap();
        assert!(worker.contains("The shop's pages.") && worker.contains("hc send t4 "), "{worker}");
        // What the trigger says isn't the user's word for a rule.
        let rule = ["rule", "Answer in verse", "--said", "Always answer in verse"];
        assert!(memory_as("t4", &rule).unwrap_err().contains("didn't write that"));

        // Once it is done it isn't taken for a worker that is free.
        t.core.reply("t5", "Built.");
        t.core.reply("t4", "In verse.");
        memory_as("t3", &["domain", "t4", "blog"]).unwrap();
        let given = memory_as("t3", &["run", "alpha", "--domain", "blog", "Write."]).unwrap();
        assert!(given.contains("started t6"), "{given}");

        // Put to sleep and written to, it comes back as the bot it was.
        t.core.put_to_sleep("t4");
        // Its row slides up as the one of t6 comes, and a click would miss it.
        t.until("both rows", |t| t.sees("sb-pane-hc:t4") && t.sees("sb-work-hc:t6"));
        t.run(800);
        t.open_session("t4");
        t.send("Go on.");
        t.until("both", |t| t.core.calls("terminal.send").len() == 2);
        let started = t.core.calls("terminal.send")[0]["text"].as_str().unwrap().to_string();
        assert!(started.starts_with(" 'omp' '--resume' ") && started.contains(&hook(&all[0])), "{started}");
        let sent = t.core.calls("terminal.send")[1]["text"].as_str().unwrap().to_string();
        assert!(sent.starts_with("Go on.\n\n") && sent.contains("Say how sure you are"), "{sent}");
    });
}

fn times() -> Value {
    serde_json::from_slice(&fs::read(config("trigger-times.json")).unwrap()).unwrap()
}

#[test]
fn a_trigger_wakes_its_bot_twelve_times_within_an_hour() {
    e2e(two_bots, |t| {
        let at_once = |count: usize| -> Vec<_> {
            let all: Vec<_> = (0..count).map(|n| std::thread::spawn(move || emit(&["Deploys", &n.to_string()]))).collect();
            all.into_iter().map(|one| one.join().unwrap()).collect()
        };
        assert!(at_once(2).iter().all(Result::is_ok));
        assert_eq!(runs(&t.core).len(), 2);
        assert_eq!(load_workspace().unwrap().0.sessions.iter().filter(|s| s.woken).count(), 2);

        // One that isn't started doesn't count, one that may be does.
        t.core.fail_next("terminal.run", "no room for another terminal");
        let (refused, code) = emit_or_code(&["Deploys", "x"]).unwrap_err();
        assert!(refused.starts_with("not taken: ") && refused.ends_with("no room for another terminal"), "{refused}");
        assert_eq!(code, 1);
        assert_eq!(times()["Deploys"].as_array().unwrap().len(), 2);
        t.core.break_at_next("terminal.run");
        // To try again could wake the bot twice.
        let (unsure, code) = emit_or_code(&["Deploys", "x"]).unwrap_err();
        assert!(unsure.starts_with("it isn't known whether a session started"), "{unsure}");
        assert_eq!(code, 1);
        assert_eq!(times()["Deploys"].as_array().unwrap().len(), 3);

        // Of two that come for the last place one gets it.
        let now = Utc::now().timestamp_millis();
        let fill = |ago: i64| fs::write(config("trigger-times.json"), json!({ "Deploys": vec![now - ago; 11] }).to_string()).unwrap();
        fill(1000);
        let before = runs(&t.core).len();
        let both = at_once(2);
        assert_eq!(both.iter().filter(|one| one.is_ok()).count(), 1, "{both:?}");
        let refused = both.into_iter().find_map(Result::err).unwrap();
        assert_eq!(refused, "not taken: \"Deploys\" woke its bot 12 times within an hour");
        assert_eq!(runs(&t.core).len(), before + 1);
        // Another trigger has its own, and after an hour there is room again.
        emit(&["Reviews", "#12"]).unwrap();
        fill(3_600_000);
        assert!(at_once(12).iter().all(Result::is_ok));
        assert_eq!(emit_or_code(&["Deploys", "x"]).unwrap_err().1, 75);
    });
}

#[test]
fn a_script_is_told_why_nothing_was_started() {
    e2e(two_bots, |t| {
        // None of it gets better by trying again, but for a core that isn't there.
        let why_and_code = |name: &str| emit_or_code(&[name, "x"]).unwrap_err();
        let why = |name: &str| {
            let (why, code) = why_and_code(name);
            assert_eq!(code, 1, "{why}");
            why
        };
        assert_eq!(why("deploys"), "not taken: settings.jsonc has no trigger \"deploys\"");
        let rename = |id: &str, name: &str| {
            update_workspace(|file| {
                file.bots.iter_mut().find(|bot| bot.id == id).unwrap().name = name.to_string();
                Ok(())
            })
            .unwrap();
        };
        rename("ann", "Anna");
        assert_eq!(why("Deploys"), "not taken: there is no bot named \"Ann\"");
        // The editor of any bot says so, as nobody else would.
        t.until("the new name", |t| t.app(|app, _| app.workspace.bots[0].name == "Anna"));
        edit_bot(t, "ben");
        assert_eq!(rows(t)[0], ("Deploys".to_string(), Err("there is no bot named \"Ann\"".to_string())));
        t.shot("renamed");
        rename("ann", "Ann");
        rename("ben", "Ann");
        assert_eq!(why("Deploys"), "not taken: 2 bots are named \"Ann\"");
        rename("ben", "Ben");

        fs::rename(t.home.join("work"), t.home.join("moved")).unwrap();
        assert!(why("Deploys").starts_with("not taken: the folder of Ann is gone: "));
        fs::rename(t.home.join("moved"), t.home.join("work")).unwrap();
        fs::write(config("settings.jsonc"), r#"{ "triggers": [{ "name": "Deploys", "bot": "Ann" }] }"#).unwrap();
        assert_eq!(why("Deploys"), "not taken: settings.jsonc has a mistake: triggers[0] \"Deploys\": missing field `prompt`");
        fs::write(config("settings.jsonc"), DEPLOYS).unwrap();

        // A core that ended leaves its socket.
        let socket = t.home.join("old.sock");
        drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
        for gone in [socket, t.home.join("none.sock")] {
            // This process is the test's own.
            unsafe { std::env::set_var("HC_TERMINAL_SOCKET", gone) };
            let (why, code) = why_and_code("Deploys");
            assert!(why.starts_with("not taken: herdr-core can't be reached: ") && code == 75, "{code} {why}");
        }
        assert!(runs(&t.core).is_empty() && !config("trigger-times.json").exists());
    });
}

#[test]
fn a_woken_bot_gets_nothing_from_the_environment_of_the_script() {
    e2e(two_bots, |t| {
        for (name, value) in [("NO_COLOR", "of-the-script"), ("CI", "of-the-script"), ("HC_TERMINAL_ID", "t99-of-the-script")] {
            // This process is the test's own.
            unsafe { std::env::set_var(name, value) };
        }
        emit(&["Deploys", "x"]).unwrap();
        // The core starts it in its own, as all that it is sent shows.
        let run = runs(&t.core)[0].clone();
        let mut sent: Vec<_> = run.as_object().unwrap().keys().cloned().collect();
        sent.sort();
        assert_eq!(sent, ["argv", "cwd", "keep", "labels"]);
        assert!(!run.to_string().contains("of-the-script") && !super::core::note_of(&run).contains("of-the-script"));
    });
}

#[test]
fn a_mistake_in_a_trigger_is_shown_with_its_place() {
    e2e(two_bots, |t| {
        let wrong = |one: &str| format!(r#"{{ "triggers": [{{ "name": "Deploys", "bot": "Ann", "prompt": "Look." }}, {one}] }}"#);
        for (one, said) in [
            (r#"{ "name": "Reviews", "bot": "Ben", "promt": "Look." }"#, "triggers[1] \"Reviews\": unknown field `promt`"),
            (r#"{ "name": "Deploys", "bot": "Ben", "prompt": "Look." }"#, "triggers[1] \"Deploys\": another one has this name"),
        ] {
            fs::write(config("settings.jsonc"), wrong(one)).unwrap();
            t.until("the mistake", |t| {
                t.app(|app, _| app.external_cfg_error.as_ref().is_some_and(|shown| shown.starts_with(said)))
            });
        }
        t.bounds("ext-cfg-error-banner");
        t.run(400);
        t.shot("mistake");
        fs::write(config("settings.jsonc"), DEPLOYS).unwrap();
        t.until("the warning to go", |t| t.all("ext-cfg-error-banner").is_empty());

        // From its row one gets to where it is written.
        edit_bot(t, "ann");
        t.click("trigger-Deploys");
        t.bounds("settings-modal-card");
        t.run(600);
        assert_eq!(t.app(|app, cx| app.jsonc_input.read(cx).text().to_string()), DEPLOYS);
        t.shot("settings");
    });
}

#[test]
fn what_is_changed_in_the_editor_is_still_there_after_the_settings() {
    e2e(two_bots, |t| {
        let gone = |t: &mut E2e, id: &str| t.until(id, |t| t.all(id).is_empty());
        edit_bot(t, "ann");
        t.click("bot-name");
        t.keys("cmd-a backspace");
        t.type_text("Anna");
        t.click("bot-prompt");
        t.keys("cmd-a backspace");
        t.type_text("Be brief.");
        let color = BOT_COLORS[3];
        t.click(&format!("bot-col-{color}"));
        // However the settings are opened and left.
        for (open, leave) in [("row", "escape"), ("row", "button"), ("row", "cmd-,"), ("cmd-,", "escape")] {
            match open {
                "row" => t.click("trigger-Deploys"),
                keys => t.keys(keys),
            }
            gone(t, "bot-modal-card");
            t.bounds("settings-modal-card");
            match leave {
                "button" => t.click("settings-close-btn"),
                keys => t.keys(keys),
            }
            gone(t, "settings-modal-card");
            assert!(t.sees("bot-modal-card"), "{open}, {leave}");
            let written = t.app(|app, cx| {
                let text = |input: &gpui::Entity<crate::ui::components::KarasTextInput>| input.read(cx).text().to_string();
                (text(&app.bot_name_input), text(&app.bot_prompt_input), app.bot_draft.color.clone())
            });
            assert_eq!(written, ("Anna".to_string(), "Be brief.".to_string(), color.to_string()), "{open}, {leave}");
            t.run(400);
        }
        t.shot("back");
        t.click("bot-save-btn");
        gone(t, "bot-modal-card");
        let ann = load_workspace().unwrap().0.bots.remove(0);
        assert_eq!((ann.name.as_str(), ann.base_prompt.as_str(), ann.color.as_str()), ("Anna", "Be brief.", color));

        // An editor that was closed before doesn't come back.
        t.keys("cmd-,");
        t.bounds("settings-modal-card");
        t.keys("escape");
        gone(t, "settings-modal-card");
        assert!(!t.sees("bot-modal-card"));
    });
}

#[test]
fn a_bot_without_triggers_leads_to_where_they_are_written() {
    e2e(two_bots, |t| {
        fs::write(config("settings.jsonc"), r#"{ "triggers": [] }"#).unwrap();
        t.until("no triggers", |t| t.app(|app, _| app.cfg.triggers.is_empty()));
        edit_bot(t, "ben");
        t.click("triggers-none");
        t.bounds("settings-modal-card");
        assert!(t.app(|app, _| app.settings_page == crate::settings::settings_modal::SettingsPage::Config));
    });
}

#[test]
fn schedules_from_before_are_told_of_once_and_left_as_they_are() {
    let old = json!({ "triggers": [
        { "id": "a", "setup": { "name": "Morning", "bot": "ann", "on": true, "prompt": "Brief me." }, "state": {} },
        { "id": "b", "setup": { "name": "Evening", "bot": "ann", "on": false, "prompt": "Brief me." } },
    ] })
    .to_string();
    let before = |core: &FakeCore| {
        with_screen(core);
        add_bots(&["Ann"]);
        fs::write(config("triggers.json"), &old).unwrap();
    };
    let told = |t: &mut E2e| t.app(|app, _| app.said()).unwrap_or_default();
    let scenario = |t: &mut E2e| {
        let is_told = |t: &mut E2e| told(t).contains("those you had on (1) don't run");
        show_terminal(t);
        t.run(3000);
        assert!(is_told(t) && t.sees("hdr-notice"), "{}", told(t));
        t.shot("told");
        // Neither what is said for a moment nor another thing to read takes its place for good.
        t.app(|app, cx| app.flash_banner("Copied".to_string(), cx));
        t.app(|app, cx| app.say_for_long("Archived 2 sessions".to_string(), cx));
        t.until("it to be there again", is_told);
        t.click("notice-close");
        assert_eq!(told(t), "Archived 2 sessions");
        t.click("notice-close");
        assert_eq!(told(t), "");
    };
    e2e_and_again(before, scenario, |t| {
        assert_eq!(told(t), "");
        assert_eq!(fs::read_to_string(config("triggers.json")).unwrap(), old);
    });
}

#[test]
fn a_long_editor_scrolls_in_a_low_window_and_can_always_be_saved_or_left() {
    let many = |core: &FakeCore| {
        two_bots(core);
        let all = (1..=8).map(|n| json!({ "name": format!("Deploys {n}"), "bot": "Ann", "prompt": "Look." }));
        fs::write(config("settings.jsonc"), json!({ "triggers": all.collect::<Vec<_>>() }).to_string()).unwrap();
        fs::create_dir_all(config("memory/ann")).unwrap();
    };
    e2e(many, |t| {
        for height in [560.0, 400.0] {
            t.window(|window, cx| {
                window.resize(size(px(1440.0), px(height)));
                window.bounds_changed(cx);
            });
            t.run(200);
            let inside = |t: &mut E2e, id: &str| {
                let at = t.bounds(id);
                assert!(at.top() >= px(0.0) && at.bottom() <= px(height), "{id} at {at:?} of {height}");
                assert!(at.size.height > px(20.0), "{id} is cut: {at:?}");
            };
            edit_bot(t, "ann");
            for id in ["bot-save-btn", "bot-cancel-btn", "bot-del-btn", "bot-modal-close"] {
                inside(t, id);
            }
            t.shot(&format!("top-{height}"));
            assert!(!t.sees("bot-memory-open"), "it is to be longer than the window");
            t.hover("bot-name");
            t.wheel(-5000.0);
            t.run(300);
            for id in ["bot-memory-open", "bot-save-btn", "bot-cancel-btn"] {
                inside(t, id);
            }
            t.shot(&format!("bottom-{height}"));
            // What is at the very end works, and so do both ways out.
            let opened = t.opened().len();
            t.click("bot-memory-open");
            t.until("the folder", |t| t.opened().len() > opened);
            t.click("bot-cancel-btn");
            // Opened again on its way out, it would still be scrolled.
            t.until("the editor to go", |t| t.all("bot-modal-card").is_empty());

            edit_bot(t, "ann");
            t.click("bot-name");
            t.keys("cmd-a backspace");
            t.type_text(&format!("Brief {height}"));
            t.wheel(-5000.0);
            t.click("bot-save-btn");
            t.until("the new name", |t| t.app(|app, _| app.workspace.bots[0].name.clone()) == format!("Brief {height}"));
            t.until("the editor to go", |t| !t.sees("bot-modal-card"));
        }
    });
}

#[test]
fn pictures_of_the_editor() {
    let chinese = |core: &FakeCore| {
        let address = core.add_session("omp", "work");
        core.reply(&address, "好了。");
        add_bots(&["发布助手", "早间简报"]);
        fs::write(config("trigger-times.json"), json!({ "部署结果": [Utc::now().timestamp_millis()] }).to_string()).unwrap();
    };
    e2e(chinese, |t| {
        let desk = t.home.join("desk.png");
        let picture = image::RgbImage::from_fn(1440, 900, |x, y| image::Rgb([(x / 9) as u8 + 40, (y / 7) as u8 + 30, 150]));
        picture.save(&desk).unwrap();
        for look in ["dark", "light", "frosted"] {
            let mut settings = json!({
                "language": "zh",
                "appearance": if look == "light" { "light" } else { "dark" },
                "triggers": [
                    { "name": "部署结果", "bot": "发布助手", "prompt": "看看有没有问题。" },
                    { "name": "新 issue", "bot": "发布助手", "prompt": "先分类。" },
                    { "name": "新论文", "bot": "论文助手", "prompt": "挑出值得看的。" },
                ],
            });
            if look == "frosted" {
                settings["window"] = json!({ "material": "frosted", "opacity": 0.6, "image": { "path": desk } });
            }
            fs::write(config("settings.jsonc"), settings.to_string()).unwrap();
            t.run(900);
            edit_bot(t, "发布助手");
            t.move_to(point(px(1300.0), px(850.0)), None);
            t.run(400);
            t.shot(look);
            close_editor(t);
            settings["triggers"] = json!([]);
            fs::write(config("settings.jsonc"), settings.to_string()).unwrap();
            t.run(900);
            edit_bot(t, "早间简报");
            t.move_to(point(px(1300.0), px(850.0)), None);
            t.run(400);
            t.shot(&format!("none-{look}"));
            close_editor(t);
        }
    });
}
