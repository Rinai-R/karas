//! Changes since the turn, the last commit and the session began, and reviews of these.

use std::path::Path;

use karas_core::review::Review;
use karas_core::review::starts::Scope;
use serde_json::json;

use super::diff::{comment, number, submit, turn};
use super::*;
use crate::inspector::changes::{By, Note};
use crate::inspector::files_panel::others_key;

const CART: &str = "import { load } from \"./store\";

export function items(): Item[] {
  const items = load();
  return items;
}

export function total(items: Item[]): number {
  let sum = 0;
  for (const item of items) {
    sum += item.price * item.count;
  }
  return sum;
}

export function clear(): void {
  store.remove(\"cart\");
}
";

fn git(t: &Path, args: &[&str]) {
    let mut git = std::process::Command::new("git");
    git.args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).current_dir(t.join("shop"));
    assert!(git.status().unwrap().success(), "git {args:?}");
}

fn write(home: &Path, file: &str, text: &str) {
    let file = home.join("shop").join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// A repository in which the user has something of their own going on.
fn a_shop(core: &FakeCore, agents: &[&str]) {
    let mut home = PathBuf::new();
    for agent in agents {
        let address = core.add_session(agent, "shop");
        home = PathBuf::from(core.terminal(&address)["cwd"].as_str().unwrap()).parent().unwrap().into();
    }
    write(&home, "src/cart.ts", CART);
    write(&home, "src/old.ts", "export const old = 1;\nexport const older = 2;\n");
    write(&home, "README.md", "# 商城\n");
    git(&home, &["init", "-q", "-b", "main"]);
    git(&home, &["add", "."]);
    git(&home, &["commit", "-q", "-m", "first"]);
    write(&home, "README.md", "# 商城\n\n我自己写到一半的说明。\n");
}

fn one(core: &FakeCore) {
    a_shop(core, &["omp"]);
    core.set("t1", "title", json!("购物车去掉失效商品"));
}

fn begun(t: &mut E2e, pane: &str) -> Option<i64> {
    t.app(|app, _| {
        let pane = app.sessions.snapshot().panes.iter().find(|p| p.address == pane)?.clone();
        app.starts.when(&pane, None).get(&Scope::Turn).copied()
    })
}

/// Tells an agent something, which begins a turn.
fn tell(t: &mut E2e, pane: &str, text: &str) {
    let before = begun(t, pane);
    let message = json!({ "role": "user", "content": [{ "type": "text", "text": text }] });
    t.core.record(pane, message);
    t.core.set(pane, "status", json!({ "state": "working" }));
    t.until("the turn", |t| begun(t, pane) != before);
}

/// Changes a file the way an agent does with its tool.
fn edits(t: &E2e, pane: &str, file: &str, text: &str) {
    write(&t.home, file, text);
    let call = json!({
        "type": "toolCall", "id": format!("{pane}-{file}-{}", text.len()), "name": "edit",
        "arguments": { "path": file, "oldText": "a", "newText": "b" },
    });
    t.core.record(pane, json!({ "role": "assistant", "content": [call] }));
}

fn open_panel(t: &mut E2e) {
    t.click("hdr-insp-toggle");
    t.bounds("scope-btn");
    t.run(500);
}

fn scope(t: &mut E2e) -> Scope {
    t.app(|app, _| app.inspector_snap.scope)
}

fn files(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| app.inspector_snap.repos.iter().flat_map(|r| &r.changes).map(|c| c.rel.clone()).collect())
}

fn notes(t: &mut E2e) -> Vec<Note> {
    t.app(|app, _| app.inspector_snap.repos.iter().flat_map(|r| r.notes.clone()).collect())
}

fn pick(t: &mut E2e, to: Scope) {
    t.click("scope-btn");
    t.click(&format!("scope-row-{to:?}"));
    t.until("the scope", |t| scope(t) == to && t.app(|app, _| app.scopes.picked.is_none()));
    t.run(400);
}

fn until_files(t: &mut E2e, all: &[&str]) {
    t.until(&format!("{all:?}"), |t| {
        t.app(|app, cx| app.refresh_stale_inspector(cx));
        files(t) == all
    });
}

fn fixed() -> String {
    CART.replace("  return items;\n", "  return items.filter((item) => item.count > 0);\n")
}

/// The agent fixes the cart and commits that, and has more that isn't committed.
fn work(t: &mut E2e) {
    tell(t, "t1", "购物车里数量为 0 的商品不要显示。");
    edits(t, "t1", "src/cart.ts", &fixed());
    git(&t.home.clone(), &["commit", "-qm", "fix", "src/cart.ts"]);
    edits(t, "t1", "src/cart.test.ts", "test(\"empty\", () => {\n  expect(items()).toEqual([]);\n});\n");
    std::fs::remove_file(t.home.join("shop/src/old.ts")).unwrap();
}

fn sent(t: &E2e) -> Review {
    let calls = t.core.calls("terminal.send");
    Review::read(calls.last().expect("something sent")["text"].as_str().unwrap()).expect("a review")
}

#[test]
fn what_an_agent_committed_can_be_reviewed_until_the_next_turn_and_after() {
    e2e(one, |t| {
        work(t);
        open_panel(t);
        let all = ["src/cart.test.ts", "src/cart.ts", "src/old.ts"];
        until_files(t, &all);
        assert_eq!((scope(t), notes(t)), (Scope::Turn, vec![]));
        t.core.reply("t1", "改好了，也提交了。");
        t.run(1500);
        // It is over, and still there.
        assert_eq!(files(t), all);

        // A line that was added and committed, one that was only removed, and a file that is gone.
        turn(t, "src/cart.ts");
        comment(t, "src/cart.ts", "count > 0", "count > 0", "用 isValid。");
        let removed = number(t, "src/cart.ts", "return items;").center();
        t.drag(removed, removed);
        t.bounds("review-comment-input");
        t.type_text("为什么删掉这行？");
        t.keys("cmd-enter");
        t.run(700);
        turn(t, "src/old.ts");
        comment(t, "src/old.ts", "old = 1", "older", "别删这个文件。");

        // In another scope they stay, with what they are about.
        pick(t, Scope::Uncommitted);
        assert_eq!(files(t), ["README.md", "src/old.ts", "src/cart.test.ts"]);
        assert_eq!(t.all("review-said-").len(), 3);
        assert_eq!(t.all("review-outdated-").len(), 2, "those on the cart");
        t.shot("beyond");
        pick(t, Scope::Session);
        assert_eq!(files(t), all);

        // The agent goes on meanwhile, so that the numbers are others.
        let moved = format!("// 购物车\n{}", fixed());
        write(&t.home, "src/cart.ts", &moved);
        git(&t.home.clone(), &["commit", "-qam", "more"]);
        submit(t);
        t.until("the review", |t| !t.core.calls("terminal.send").is_empty());
        let review = sent(t);
        let told: Vec<_> = review.plain().lines().filter(|l| l.starts_with("src/") || l.starts_with("> ")).map(String::from).collect();
        assert_eq!(told, [
            "src/cart.ts:6 (removed just above this line)",
            "> -  return items;",
            "src/cart.ts:6",
            "> +  return items.filter((item) => item.count > 0);",
            "src/old.ts (removed with the whole file)",
            "> -export const old = 1;",
            "> -export const older = 2;",
        ]);
        assert_eq!(moved.lines().nth(5).unwrap(), "  return items.filter((item) => item.count > 0);");

        // That began a turn without changes, which leads to the others.
        pick(t, Scope::Turn);
        until_files(t, &[]);
        t.shot("nothing-yet");
        t.click("scope-nearby-Session");
        t.until("the session", |t| scope(t) == Scope::Session && files(t) == all);
        // From the conversation one gets to the code wherever it is.
        pick(t, Scope::Turn);
        t.app(|app, cx| {
            let sent = app.reviews.history[0].review.clone();
            app.go_to_comment(&Arc::new(sent), 1, cx);
        });
        t.until("the code", |t| t.app(|app, _| app.reviews.is_gone_to()));
        assert_eq!(scope(t), Scope::Session);
    });
}

#[test]
fn the_scope_is_picked_with_keys_and_commands_and_kept_over_a_restart() {
    let first = |t: &mut E2e| {
        work(t);
        open_panel(t);
        until_files(t, &["src/cart.test.ts", "src/cart.ts", "src/old.ts"]);
        t.click("composer-input");
        t.type_text("half a thought");
        t.click("scope-btn");
        t.bounds("scope-menu");
        t.run(400);
        t.keys("escape");
        t.run(400);
        assert!(!t.sees("scope-menu") && scope(t) == Scope::Turn);
        t.click("scope-btn");
        t.bounds("scope-menu");
        t.keys("down enter");
        t.until("uncommitted", |t| scope(t) == Scope::Uncommitted);
        // What is typed goes where it went before.
        t.type_text("!");
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "half a thought!");
        // A click elsewhere closes it, and one on the button doesn't open it again.
        t.click("scope-btn");
        t.bounds("scope-menu");
        t.run(300);
        t.click("scope-btn");
        t.run(400);
        assert!(!t.sees("scope-menu"));
        t.click("hdr-insp-toggle");
        t.run(500);
        t.keys("cmd-shift-p");
        t.bounds("command-palette-card");
        t.type_text("whole session");
        t.keys("enter");
        t.until("the session", |t| t.sees("scope-btn") && scope(t) == Scope::Session);
        t.core.reply("t1", "好了。");
        // The change was written down by then.
        t.run(1000);
    };
    e2e_and_again(one, first, |t| {
        t.until_text("好了");
        open_panel(t);
        t.until("the session", |t| scope(t) == Scope::Session);
        let all = ["src/cart.test.ts", "src/cart.ts", "src/old.ts"];
        until_files(t, &all);
        pick(t, Scope::Turn);
        assert_eq!((files(t).as_slice(), notes(t)), (all.map(String::from).as_slice(), vec![]));
    });
}

fn two(core: &FakeCore) {
    a_shop(core, &["omp", "omp"]);
    core.set("t1", "title", json!("购物车去掉失效商品"));
    core.set("t2", "title", json!("修复登录"));
}

fn work_together(t: &mut E2e) {
    t.open_session("t1");
    tell(t, "t1", "购物车里数量为 0 的商品不要显示。");
    tell(t, "t2", "登录以后跳回原来的页面。");
    edits(t, "t1", "src/cart.ts", &fixed());
    edits(t, "t2", "src/login.ts", "export const back = history.state.from;\n");
    edits(t, "t2", "src/session.ts", "export const user = null;\n");
    edits(t, "t2", "src/app.ts", "import \"./login\";\n");
    edits(t, "t1", "src/app.ts", "import \"./login\";\nimport \"./cart\";\n");
    write(&t.home, "pnpm-lock.yaml", "lockfileVersion: 9\n");
}

#[test]
fn what_other_sessions_changed_in_the_same_folder_is_told_apart_as_far_as_it_is_known() {
    e2e(two, |t| {
        work_together(t);
        open_panel(t);
        until_files(t, &["pnpm-lock.yaml", "src/app.ts", "src/cart.ts"]);
        let by = |t: &mut E2e| -> Vec<By> {
            t.app(|app, _| app.inspector_snap.repos[0].changes.iter().map(|c| c.by).collect())
        };
        assert_eq!(by(t), [By::Unsure, By::Both, By::Own]);
        assert_eq!(notes(t), [Note::Others(vec!["修复登录".into()])]);
        assert_eq!(t.all("chg-by-").len(), 2);
        // Those of the other one are a line that unfolds, and count for nothing.
        let login = format!("chg-{}", t.home.join("shop/src/login.ts").display());
        assert!(!t.sees(&login));
        assert_eq!(t.app(|app, _| app.inspector_snap.change_count()), 3);
        let others = t.all("chg-others-").pop().unwrap();
        t.click(&others);
        t.run(700);
        assert!(t.sees(&login));
        t.shot("unfolded");
        turn(t, "src/login.ts");
        comment(t, "src/login.ts", "back", "back", "没有来源时回首页。");
        let root = t.home.join("shop");
        assert!(t.app(|app, _| app.inspector_diffs_open.contains_key(&others_key(&root))));

        // It says nothing about what isn't committed, for that is how the folder is.
        pick(t, Scope::Uncommitted);
        assert_eq!((notes(t), files(t).len()), (vec![], 6));
        // For the other session it is the other way round.
        t.open_session("t2");
        until_files(t, &["pnpm-lock.yaml", "src/app.ts", "src/login.ts", "src/session.ts"]);
        assert_eq!(notes(t), [Note::Others(vec!["购物车去掉失效商品".into()])]);
    });
}

#[test]
fn a_file_is_viewed_for_what_it_was_and_became() {
    e2e(one, |t| {
        work(t);
        open_panel(t);
        until_files(t, &["src/cart.test.ts", "src/cart.ts", "src/old.ts"]);
        let viewed = |t: &mut E2e| -> Vec<String> {
            t.app(|app, _| {
                let seen = &app.reviews.viewed_of("hc:t1");
                let is = |c: &&crate::inspector::changes::GitChange| {
                    seen.get(&c.path).is_some_and(|all| all.0.iter().any(|seen| seen.from == c.from))
                };
                app.inspector_snap.changes().filter(is).map(|c| c.rel.clone()).collect()
            })
        };
        let mark = |t: &mut E2e, file: &str| {
            let all = t.all("chg-view-");
            t.click(all.iter().find(|id| id.ends_with(file)).unwrap());
        };
        mark(t, "src/old.ts");
        mark(t, "src/cart.ts");
        t.until("both", |t| viewed(t).len() == 2);
        // The same change is the same, whatever it is shown since.
        pick(t, Scope::Uncommitted);
        assert_eq!(viewed(t), ["src/old.ts"]);
        // Since its last commit the cart is something else.
        edits(t, "t1", "src/cart.ts", &format!("{}// 完\n", fixed()));
        until_files(t, &["README.md", "src/cart.ts", "src/old.ts", "src/cart.test.ts"]);
        mark(t, "src/cart.ts");
        t.until("it again", |t| viewed(t).len() == 2);
        pick(t, Scope::Turn);
        assert_eq!(viewed(t), ["src/old.ts"], "what was seen of the cart isn't all of it");
    });
}

#[test]
fn it_says_so_if_nobody_saw_the_turn_begin() {
    let before = |core: &FakeCore| {
        one(core);
        let home = PathBuf::from(core.terminal("t1")["cwd"].as_str().unwrap()).parent().unwrap().to_path_buf();
        // Notes of git are of whole seconds.
        std::thread::sleep(Duration::from_millis(1100));
        let message = json!({ "role": "user", "content": [{ "type": "text", "text": "修好购物车。" }] });
        core.record("t1", message);
        core.set("t1", "status", json!({ "state": "working" }));
        std::thread::sleep(Duration::from_millis(1100));
        write(&home, "src/cart.ts", &fixed());
        git(&home, &["commit", "-qm", "fix", "src/cart.ts"]);
    };
    e2e(before, |t| {
        t.until_text("修好购物车");
        open_panel(t);
        // With what the user had before, which is what it says.
        until_files(t, &["README.md", "src/cart.ts"]);
        assert!(matches!(&notes(t)[..], [Note::Since { .. }]), "{:?}", notes(t));
        assert_eq!(scope(t), Scope::Turn);
        t.core.reply("t1", "好了。");
        // The next one is seen.
        tell(t, "t1", "再加个测试。");
        edits(t, "t1", "src/cart.test.ts", "test();\n");
        until_files(t, &["src/cart.test.ts"]);
        assert!(notes(t).is_empty());
    });
}

#[test]
fn there_is_nothing_to_pick_where_there_are_no_scopes() {
    let before = |core: &FakeCore| {
        core.add_session("omp", "plain");
        core.add_far_session("omp", "far");
    };
    e2e(before, |t| {
        for address in ["t1", "box/t2"] {
            t.open_session(address);
            t.core.reply(address, "你好。");
            t.until_text("你好");
            if !t.app(|app, _| app.inspector_open) {
                t.click("hdr-insp-toggle");
            }
            t.run(1500);
            assert!(!t.sees("scope-btn"), "{address}");
            t.app(|app, cx| app.open_scope(Scope::Session, cx));
            t.run(800);
            assert!(!t.sees("scope-btn") && files(t).is_empty(), "{address}");
        }
    });
}

/// In each look. `show` takes the pictures of it.
pub(super) fn looks(t: &mut E2e, show: impl Fn(&mut E2e, &str)) {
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
            t.app(|app, _| {
                app.theme.dark == (look != "light") && app.cfg.window.image.is_some() == (look == "frosted")
            })
        });
        t.run(700);
        show(t, look);
    }
}

#[test]
fn pictures_of_the_scopes() {
    e2e(one, |t| {
        work(t);
        t.core.reply("t1", "改好了：数量为 0 的商品不再显示，也加了测试。修改已经提交。");
        open_panel(t);
        until_files(t, &["src/cart.test.ts", "src/cart.ts", "src/old.ts"]);
        turn(t, "src/cart.ts");
        looks(t, |t, look| {
            t.hover("composer-input");
            t.shot(&format!("turn-{look}"));
            t.click("scope-btn");
            t.run(500);
            t.shot(&format!("menu-{look}"));
            t.keys("escape");
            t.run(400);
        });
        t.app(|app, _| app.inspector_width = 300.0);
        t.run(300);
        t.shot("narrow");
        t.app(|app, _| app.inspector_width = 400.0);
        tell(t, "t1", "谢谢。");
        t.core.reply("t1", "不客气。");
        until_files(t, &[]);
        looks(t, |t, look| {
            t.hover("composer-input");
            t.shot(&format!("nothing-{look}"));
        });
    });
}

#[test]
fn pictures_of_a_shared_folder() {
    e2e(two, |t| {
        work_together(t);
        t.core.reply("t1", "改好了。");
        open_panel(t);
        until_files(t, &["pnpm-lock.yaml", "src/app.ts", "src/cart.ts"]);
        looks(t, |t, look| {
            t.hover("composer-input");
            t.shot(look);
        });
    });
}
