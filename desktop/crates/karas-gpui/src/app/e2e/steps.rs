use serde_json::{Value, json};

use super::*;

fn call(id: &str, name: &str, arguments: Value) -> Value {
    json!({ "type": "toolCall", "id": id, "name": name, "arguments": arguments })
}

impl FakeCore {
    /// The agent of the first session thinks or calls tools.
    fn does(&self, content: Value) {
        self.record("t1", json!({ "role": "assistant", "content": content }));
    }

    fn ends(&self, id: &str, output: &str, is_error: bool, details: Value) {
        self.record(
            "t1",
            json!({
                "role": "toolResult",
                "toolCallId": id,
                "content": [{ "type": "text", "text": output }],
                "isError": is_error,
                "details": details,
            }),
        );
    }

    fn done(&self, id: &str, output: &str) {
        self.ends(id, output, false, Value::Null);
    }

    fn failed(&self, id: &str, output: &str) {
        self.ends(id, output, true, Value::Null);
    }

    fn edited(&self, id: &str, path: &str, diff: &str) {
        self.ends(id, "anchors-of-the-edit", false, json!({ "path": path, "diff": diff }));
    }
}

const FIRST_DIFF: &str = " 32|.summary {
 33|  padding: 20px;
-34|  min-width: 420px;
+34|  width: min(100%, 420px);
+35|  min-width: 0;
 36|}
 37|.checkout {
-38|  grid-template-columns: 1fr 420px;
+38|  grid-template-columns: minmax(0, 1fr) auto;
 39|}";
const SECOND_DIFF: &str = " 17|const box = render(summary);
-18|expect(styleOf(box).minWidth).toBe('420px');
+18|expect(styleOf(box).minWidth).toBe('0');";
const FAILURE: &str = "✓ checkout.test.ts (14)
✗ order-summary.test.ts (1)
  AssertionError: expected '0' to be '420px'
    at order-summary.test.ts:18:35

Wall time: 2.1 seconds

Command exited with code 1";

/// The conversation the look of steps was designed with.
fn a_repair(core: &FakeCore) {
    core.add_session("omp", "work");
    let asked = "结账页在手机上会横向滚动，帮我修一下，再跑一遍测试。";
    core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": asked }] }));
    core.say("t1", "我先看结账页的布局，找出是哪一块把页面撑宽了。");
    let read = |id: &str, file: &str| {
        call(id, "read", json!({ "path": format!("src/checkout/{file}") }))
    };
    core.does(json!([
        read("r0", "checkout.tsx"),
        read("r1", "order-summary.tsx"),
        read("r2", "checkout.css")
    ]));
    for id in ["r0", "r1", "r2"] {
        core.done(id, &format!("what-{id}-says"));
    }
    core.does(json!([call("g1", "grep", json!({ "pattern": "min-width", "path": "src" }))]));
    core.done("g1", "checkout.css:34: min-width: 420px;");
    core.does(json!([{ "type": "thinking", "thinking": "a-secret-thought" }]));
    core.say("t1", "找到了。订单明细写死了 `min-width: 420px`，比手机屏幕还宽。我把它改成随屏幕收缩，桌面上的宽度不变。");
    let edit = |id: &str, path: &str| {
        call(id, "edit", json!({ "input": format!("[{path}#1A2B]\nPUT 34.=34:\n+x") }))
    };
    core.does(json!([edit("e1", "src/checkout/checkout.css")]));
    core.edited("e1", "src/checkout/checkout.css", FIRST_DIFF);
    core.does(json!([call("b1", "bash", json!({ "command": "pnpm test checkout" }))]));
    core.failed("b1", FAILURE);
    core.say("t1", "有一条测试还在检查旧的固定宽度。我把它改成检查新的规则，再跑一遍。");
    core.does(json!([edit("e2", "src/checkout/order-summary.test.ts")]));
    core.edited("e2", "src/checkout/order-summary.test.ts", SECOND_DIFF);
    core.does(json!([call("b2", "bash", json!({ "command": "pnpm test checkout" }))]));
    let checks: String = (1..=14).map(|n| format!("✓ check number {n}\n")).collect();
    let passed = "Tests  15 passed (15)\n\nWall time: 2.4 seconds";
    core.done("b2", &format!("RUN  src/checkout\n{checks}\n{passed}"));
    core.reply("t1", "**修好了，手机上不会再横向滚动。**\n\n- 订单明细会随屏幕变窄，桌面上仍是 420px。\n- 更新了一条检查旧宽度的测试，15 条全部通过。");
}

fn use_settings(t: &mut E2e, settings: &str) {
    std::fs::create_dir_all(t.home.join("config")).unwrap();
    std::fs::write(t.home.join("config/settings.jsonc"), settings).unwrap();
}

/// omp's record of `cd web && pnpm build; pnpm test | tail -2; git status`, `done` of which are over.
fn trace(done: usize) -> Value {
    let script = "cd web && pnpm build; pnpm test | tail -2; git status --short";
    let spans = [(0, 6), (10, 20), (22, 41), (43, 61)];
    let mut nodes = vec![json!({ "k": "and_or", "lo": 0, "hi": 20, "state": "ok" })];
    let ms = |ms: usize| ms * 1_000_000;
    for (n, (lo, hi)) in spans.iter().enumerate() {
        let state = match n {
            _ if n > done => "pending",
            _ if n == done => "running",
            2 => "fail",
            _ => "ok",
        };
        let mut node = json!({ "k": "pipeline", "lo": lo, "hi": hi, "state": state });
        if n < 2 {
            node["p"] = json!(0);
        }
        if n <= done {
            node["at"] = json!(ms(n * 1500));
        }
        if n < done {
            node["end_ns"] = json!(ms(n * 1500 + if n == 0 { 1 } else { 1400 }));
            node["st"] = json!(u8::from(n == 2));
        }
        nodes.push(node);
    }
    let outputs = [(2, "built in 1.4s\n"), (3, "✗ cart.test.ts\n1 failed\n"), (4, " M web/cart.ts\n")];
    let history: Vec<Value> = outputs
        .iter()
        .filter(|(node, _)| *node <= done + 1)
        .map(|(node, text)| {
            json!({ "kind": "Output", "t_ns": ms((node - 1) * 1500 + 9), "u": 0, "n": node, "text": text })
        })
        .collect();
    json!({
        "script": script,
        "units": [{ "at": 0, "bytes": script.len(), "nodes": nodes }],
        "history": history,
    })
}

#[test]
fn the_commands_of_a_call_show_how_far_they_are() {
    let running = |core: &FakeCore| {
        core.add_session("omp", "work");
        core.say("t1", "I build it and run the tests.");
        let input = json!({ "i": "Building and testing", "command": trace(0)["script"] });
        core.does(json!([call("c/1", "bash", input)]));
        core.set("t1", "status", json!({ "state": "working" }));
        core.set("t1", "turn", json!(1));
    };
    e2e(running, |t| {
        t.bounds("tool-row-c/1");
        let live = t.home.join("config/live");
        std::fs::create_dir_all(&live).unwrap();
        let tell = |done| std::fs::write(live.join("c_1.json"), trace(done).to_string()).unwrap();
        tell(1);
        t.until("the commands", |t| t.sees("command-c/1:3"));
        t.until_text("built in 1.4s");
        t.run(600);
        t.shot("running");
        assert!(!t.text().contains("1 failed"));
        tell(2);
        t.until_text("1 failed");
        t.run(600);
        t.shot("later");
        let at = t.bounds("command-c/1:3");

        std::fs::remove_file(live.join("c_1.json")).unwrap();
        let output = "built in 1.4s\n✗ cart.test.ts\n1 failed\n M web/cart.ts\n";
        t.core.ends("c/1", output, false, json!({ "trace": trace(4) }));
        t.until_text("M web/cart.ts");
        t.run(600);
        t.shot("done");
        assert_eq!(t.bounds("command-c/1:3").origin.x, at.origin.x);
        let text = t.text();
        assert_eq!(text.matches("1 failed").count(), 1, "{text}");
        for shown in ["cd web", "&& pnpm build", "pnpm test | tail -2", "git status --short"] {
            assert!(text.contains(shown), "{shown} is missing in {text}");
        }
        t.click("tool-row-c/1");
        t.until("them to fold", |t| !t.sees("command-c/1:0"));

        // It goes on in the background, and what says so isn't left out.
        t.core.does(json!([call("c2", "bash", json!({ "command": trace(0)["script"] }))]));
        t.core.ends("c2", "Backgrounded as job bg_1", false, json!({ "trace": trace(1) }));
        t.until_text("Backgrounded as job bg_1");
        t.until("its commands alone", |t| t.sees("command-c2:3") && !t.text().contains("built in"));
    });
}

#[test]
fn changes_and_commands_show_and_the_rest_is_folded() {
    e2e(a_repair, |t| {
        t.until_text("15 passed");
        let folded = r#""chat": { "expand": { "thinking": false, "read": false, "other": false } }"#;
        use_settings(t, &format!(r#"{{ "language": "zh", "appearance": "light", "theme": "paper", {folded} }}"#));
        t.run(1500);
        t.shot("light");
        use_settings(t, &format!(r#"{{ "language": "zh", {folded} }}"#));
        t.until("the dark theme", |t| t.app(|app, _| app.theme.dark));
        t.run(700);
        t.shot("steps");
        for id in ["tool-row-b1", "diff-e2", "tool-row-b2"] {
            assert!(t.sees(id), "{id} is missing");
        }
        let text = t.text();
        for shown in ["AssertionError", "check number 14"] {
            assert!(text.contains(shown), "{shown} is missing in {text}");
        }
        for hidden in [
            "what-r0-says",
            "checkout.css:34",
            "a-secret-thought",
            "anchors-of-the-edit",
            "check number 5\n",
            "Wall time",
            "exited with code",
        ] {
            assert!(!text.contains(hidden), "{hidden} shows in {text}");
        }
        t.click("more-b2:out");
        t.until_text("RUN  src/checkout");
        assert!(t.text().contains("check number 5\n"));

        let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
        t.move_to(feed.center(), None);
        t.wheel(5000.0);
        t.until("the first steps", |t| t.sees("tool-row-g1") && t.sees("diff-e1"));
        t.shot("top");
        assert_eq!(t.all("reads-row-"), ["reads-row-r0:reads"]);

        // A step in a step opens alone.
        t.click("reads-row-r0:reads");
        t.until("the files", |t| t.sees("tool-row-r2"));
        t.run(600);
        t.click("tool-row-r1");
        t.until_text("what-r1-says");
        t.run(600);
        t.shot("read");
        assert!(t.sees("tool-row-r0") && t.sees("tool-row-r2"));
        assert!(!t.text().contains("what-r0-says"));
        t.click("reads-row-r0:reads");
        t.until("them to fold", |t| !t.sees("tool-row-r2") && !t.text().contains("what-r1-says"));

        // What was folded by hand stays so when more comes.
        t.run(600);
        t.click("tool-row-e1");
        t.until("the change to fold", |t| !t.sees("diff-e1"));
        t.core.say("t1", "One more thing.");
        t.until_text("One more thing.");
        assert!(!t.sees("diff-e1") && t.text().contains("RUN  src/checkout"));

        t.click("hdr-mode-split");
        t.run(900);
        t.shot("narrow");
    });
}

#[test]
fn settings_keep_even_failed_and_commands_folded() {
    e2e(a_repair, |t| {
        t.until_text("AssertionError");
        use_settings(t, r#"{ "chat": { "expand": { "edit": false, "bash": false } } }"#);
        t.until("the change to fold", |t| !t.sees("diff-e1") && !t.text().contains("15 passed"));
        // What failed folds like the rest.
        t.until("the failure to fold", |t| !t.text().contains("AssertionError"));
        t.run(700);
        t.click("tool-row-e2");
        t.until("the change", |t| t.sees("diff-e2"));
    });
}

#[test]
fn the_actions_of_a_message_leave_the_step_below_alone() {
    let wide = |core: &FakeCore| {
        core.add_session("omp", "work");
        core.say("t1", "Now I look.");
        let path = format!("{}/a.rs", "a-long-folder/".repeat(12));
        core.does(json!([call("r1", "read", json!({ "path": path }))]));
        core.done("r1", "it-is-printed");
        core.set("t1", "status", json!({ "state": "done" }));
    };
    e2e(wide, |t| {
        let words = t.text_bounds("Now I look.");
        let row = t.bounds("tool-row-r1");
        t.run(500);
        t.move_to(words.center(), None);
        t.run(200);
        let actions = t.all("msg-bar-").remove(0);
        let at = t.bounds(&actions);
        assert!(at.top() >= words.bottom() && at.bottom() <= row.top(), "{at:?} and {row:?} overlap");
        let copy = t.all("msg-copy-").remove(0);
        t.click(&copy);
        assert_eq!(t.clipboard(), "Now I look.");
        t.run(700);
        assert!(t.text().contains("it-is-printed"), "the step folded");
    });
}

#[test]
fn output_unfolds_evenly_and_an_open_file_stays_open() {
    let reading = |core: &FakeCore| {
        core.add_session("omp", "work");
        for n in 0..30 {
            core.say("t1", &format!("Line number {n}."));
        }
        core.does(json!([call("r1", "read", json!({ "path": "one.txt" }))]));
        core.done("r1", &"what-one-says\n".repeat(6));
        core.set("t1", "status", json!({ "state": "working" }));
        core.set("t1", "turn", json!(1));
    };
    e2e(reading, |t| {
        use_settings(t, r#"{ "chat": { "expand": { "read": false } } }"#);
        t.until("the file to fold", |t| t.sees("tool-row-r1") && !t.text().contains("what-one-says"));
        t.run(700);
        for opens in [true, false, true] {
            let height = |t: &mut E2e| t.app(|app, _| f32::from(app.chat_scroll_handle.max_offset().y));
            t.hover("tool-row-r1");
            let (from, start) = (height(t), Instant::now());
            let (mut at, mut last) = (from, start);
            let mut moves = Vec::new();
            t.press(MouseButton::Left, 1);
            t.release(MouseButton::Left, 1);
            while start.elapsed() < Duration::from_millis(1200) {
                std::thread::sleep(Duration::from_millis(16).saturating_sub(last.elapsed()));
                let took = last.elapsed();
                last += took;
                t.cx.advance_clock(took);
                t.frame();
                let now = height(t);
                moves.push((took.as_secs_f32(), now - at));
                at = now;
            }
            let whole = at - from;
            assert_eq!(whole > 60.0, opens, "{moves:?}");
            // One way, and no further than it gets in the time a frame took, which depends on the
            // machine.
            let even = |&(took, by): &(f32, f32)| {
                by * whole >= 0.0 && by.abs() < whole.abs() * (0.05 + 8.0 * took)
            };
            assert!(moves.iter().all(even), "{whole} by {moves:?}");
        }
        t.core.does(json!([call("r2", "read", json!({ "path": "two.txt" }))]));
        t.core.done("r2", "what-two-says");
        t.until("both files", |t| t.sees("reads-row-r1:reads"));
        t.wheel(-500.0);
        t.until("the second", |t| t.sees("tool-row-r2"));
        assert!(t.text().contains("what-one-says") && !t.text().contains("what-two-says"));
    });
}

#[test]
fn a_command_shows_its_clock_and_then_its_output_without_leaving_the_end() {
    let running = |core: &FakeCore| {
        core.add_session("omp", "work");
        for n in 0..40 {
            core.say("t1", &format!("Line number {n}."));
        }
        core.does(json!([call("c1", "bash", json!({ "command": "sleep 60" }))]));
        core.set("t1", "status", json!({ "state": "working" }));
        core.set("t1", "turn", json!(1));
    };
    e2e(running, |t| {
        let area = t.bounds("tool-row-c1");
        t.run(400);
        let before = t.picture_of(area);
        t.run(1200);
        assert!(difference(&before, &t.picture_of(area)) > 0, "the clock stands still");
        t.shot("running");

        let output: String = (1..=7).map(|n| format!("printed {n}\n")).collect();
        t.core.done("c1", &output);
        t.until_text("printed 7");
        t.run(900);
        t.shot("done");
        assert!(t.below().abs() < 1.0, "the end is {} away", t.below());

        // Whoever reads further up isn't moved by what comes.
        let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
        t.move_to(feed.center(), None);
        t.wheel(400.0);
        t.run(300);
        let read = t.app(|app, _| app.chat_scroll_handle.offset());
        let was_below = t.below();
        t.core.does(json!([call("c2", "bash", json!({ "command": "ls" }))]));
        t.core.done("c2", &output);
        t.until("the next command", |t| t.below() > was_below + 100.0);
        t.run(900);
        assert_eq!(t.app(|app, _| app.chat_scroll_handle.offset()), read);
    });
}

#[test]
fn a_step_at_work_is_not_repeated_below_it() {
    let running = |core: &FakeCore| {
        core.add_session("omp", "work");
        for n in 0..40 {
            core.say("t1", &format!("Line number {n}."));
        }
        core.does(json!([{ "type": "thinking", "thinking": "Which tests are there?" }]));
        core.set("t1", "status", json!({ "state": "working" }));
        core.set("t1", "turn", json!(1));
    };
    e2e(running, |t| {
        // A thought doesn't turn by itself.
        t.bounds("chat-working-label");
        t.core.does(json!([call("c1", "bash", json!({ "command": "sleep 60" }))]));
        let row = t.bounds("tool-row-c1");
        t.run(900);
        assert!(!t.sees("chat-working-label") && t.sees("chat-working-clock"));
        assert!(t.below().abs() < 1.0);
        t.shot("running");
        let row_at = t.bounds("tool-row-c1");
        assert_eq!(row.left(), row_at.left());

        t.core.done("c1", "");
        t.bounds("chat-working-label");
        for _ in 0..40 {
            t.run(16);
            assert_eq!(t.bounds("tool-row-c1").origin, row_at.origin);
        }
    });
}

#[test]
fn subagents_tell_what_they_do_until_they_are_done() {
    let handed_over = |core: &FakeCore| {
        core.add_session("omp", "work");
        core.does(json!([call("c1", "task", json!({ "tasks": [] }))]));
        let agent = |id: &str| json!({ "id": id, "status": "pending" });
        let details = json!({
            "progress": [agent("ReadParser"), agent("FixTests"), agent("WriteDocs")],
            "async": { "state": "running", "jobId": "ReadParser", "type": "task" },
        });
        core.ends("c1", "Spawned 3 agents.", false, details);
        // It waits for them, and is not at work itself.
        core.reply("t1", "They are on it.");
        let reads = call("s1", "read", json!({ "path": "src/parser.rs" }));
        core.agent_does("t1", "ReadParser", reads);
        core.agent_does("t1", "FixTests", call("s1", "bash", json!({ "command": "cargo test" })));
    };
    e2e(handed_over, |t| {
        let at_work = |t: &mut E2e| t.app(|app, _| app.agents_at_work().map_or(0, |(_, ids)| ids.len()));
        let does = |t: &mut E2e, name: &str| {
            t.app(|app, _| app.feed.agent_steps.get(name).map(|step| step.id.clone()))
        };
        t.until("what they do", |t| does(t, "ReadParser").is_some() && does(t, "FixTests").is_some());
        assert_eq!(at_work(t), 3);
        assert!(!t.text().contains("Spawned"));
        t.run(600);
        t.shot("at-work");

        let row = t.bounds("agent-row-c1:FixTests");
        let searches = call("s2", "grep", json!({ "pattern": "fn broken" }));
        t.core.agent_does("t1", "FixTests", searches);
        t.until("the next step", |t| does(t, "FixTests").as_deref() == Some("s2"));
        t.run(100);
        assert_ne!(t.bounds("agent-row-c1:FixTests").size, row.size, "the row says the same");

        let ended = |id: &str, status: &str| {
            json!({ "jobId": id, "status": status, "durationMs": 90000 })
        };
        let jobs = json!([ended("ReadParser", "completed"), ended("FixTests", "failed")]);
        t.core.append(
            "t1",
            json!({
                "type": "custom_message",
                "customType": "async-result",
                "details": { "jobs": jobs },
            }),
        );
        t.until("two to be done", |t| at_work(t) == 1);
        t.run(600);
        t.shot("two-done");
        t.core.append("t1", json!({ "type": "custom", "customType": "session_exit" }));
        t.until("none at work", |t| at_work(t) == 0);
        t.run(600);
        t.shot("ended");

        t.click("tool-row-c1");
        t.until("them to fold", |t| !t.sees("agent-row-c1:WriteDocs"));
    });
}

#[test]
fn of_many_steps_the_first_are_left_out_until_asked_for() {
    let many = |core: &FakeCore| {
        core.add_session("omp", "work");
        for n in 0..64 {
            let id = format!("g{n}");
            core.does(json!([call(&id, "grep", json!({ "pattern": format!("word {n}") }))]));
            core.done(&id, "nothing");
        }
        core.reply("t1", "Searched.");
    };
    e2e(many, |t| {
        t.until_text("Searched.");
        t.run(400);
        let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
        t.move_to(feed.center(), None);
        assert!(!t.sees("tool-row-g29") && t.sees("tool-row-g63"));
        t.wheel(5000.0);
        t.until("the first step shown", |t| t.sees("tool-row-g30"));
        t.shot("few");
        let more = t.all("more-grp-").remove(0);
        t.click(&more);
        t.until("the first step", |t| t.sees("tool-row-g0"));
        t.run(900);
        t.click(&more);
        t.until("them to fold", |t| !t.sees("tool-row-g0") && t.sees("tool-row-g30"));
    });
}

#[test]
fn failed_steps_show_why_and_a_cut_off_one_stands_still() {
    let broken = |core: &FakeCore| {
        core.add_session("omp", "work");
        let script = "cat <<'E'\none\ntwo\nE";
        core.does(json!([
            call("r1", "read", json!({ "path": "gone.txt" })),
            call("r2", "read", json!({ "path": "here.txt" })),
            call("e1", "edit", json!({ "input": "[a.txt#1A2B]\nCUT 1.=1" })),
            call("m1", "mystery", json!({})),
            call("c1", "bash", json!({ "command": script, "i": "Printing two lines" })),
            call("c2", "bash", json!({ "command": "sleep 100" })),
        ]));
        core.failed("r1", "no-such-file");
        core.done("r2", "all-is-well");
        core.failed("e1", "stale-anchor");
        core.done("m1", "");
        core.done("c1", &format!("{}\nlast", "宽".repeat(3000)));
        // The session ended while the last one ran.
        core.set("t1", "status", json!({ "state": "done" }));
        core.long_ago("t1");
    };
    e2e(broken, |t| {
        t.until_text("no-such-file");
        t.run(600);
        t.shot("broken");
        let text = t.text();
        assert!(text.contains("stale-anchor") && text.contains("all-is-well"), "{text}");
        // A script is shown whole under what it is for, and a very long line only in part.
        let cut = format!("{}…\nlast", "宽".repeat(400));
        assert!(text.contains("one\ntwo") && text.contains(&cut), "{text}");
        assert!(t.all("reads-row-").is_empty() && t.sees("tool-row-m1"));

        // Nothing runs anymore, so nothing moves.
        t.move_to(point(px(700.0), px(5.0)), None);
        t.run(700);
        let before = t.picture();
        t.run(500);
        assert_same(&before, &t.picture(), "a finished session");

        t.click("more-c1:out");
        t.until_text(&"宽".repeat(3000));
    });
}

#[test]
fn what_was_read_is_coloured_and_copied_as_it_was_printed() {
    const CODE: &str = "9:fn total(items: &[Item]) -> u64 {
10:    let note = \"two
11:        lines\";
12:
13:    items.iter().map(|i| i.price).sum() // 含税
14:}";
    const FOUND: &str = "# src/\n## cart.rs#BDFF\n 9:fn total() {\n*10:    let note = 1;";
    let reading = |core: &FakeCore| {
        core.add_session("omp", "work");
        for (id, name, input, output) in [
            ("r1", "read", json!({ "path": "src/cart.rs:9-14" }), format!("[src/cart.rs#1A2B]\n{CODE}")),
            ("g1", "grep", json!({ "pattern": "note" }), FOUND.to_string()),
            ("r2", "read", json!({ "path": "cart.txt" }), format!("[cart.txt#1A2B]\n{CODE}")),
            ("g2", "grep", json!({ "pattern": "odd" }), "odd 9:fn total() { let a = 1; }".to_string()),
        ] {
            core.does(json!([call(id, name, input)]));
            core.done(id, &output);
        }
        core.reply("t1", "Read.");
    };
    e2e(reading, |t| {
        t.until_text("Read.");
        t.run(700);
        t.shot("read");
        let vivid = |t: &mut E2e, text: &str| {
            let area = t.text_bounds(text);
            let picture = t.picture_of(area);
            let spread = |p: &image::Rgba<u8>| p.0[..3].iter().max().unwrap() - p.0[..3].iter().min().unwrap();
            picture.pixels().filter(|p| spread(p) > 60).count()
        };
        assert!(vivid(t, "[src/cart.rs") > 200 && vivid(t, "## cart.rs") > 50, "code is grey");
        assert_eq!((vivid(t, "[cart.txt"), vivid(t, "odd 9:")), (0, 0), "words are coloured");

        let copied = |t: &mut E2e, from: Point<Pixels>, to: Point<Pixels>| {
            t.drag(from, to);
            t.keys("cmd-c");
            t.clipboard()
        };
        for whole in [format!("[src/cart.rs#1A2B]\n{CODE}"), FOUND.to_string()] {
            let area = t.text_bounds(&whole);
            let (first, last) = (area.top() + px(8.0), area.bottom() - px(8.0));
            let ends = (point(area.left() + px(1.0), first), point(area.right() - px(2.0), last));
            assert_eq!(copied(t, ends.0, ends.1), whole);
            assert_eq!(copied(t, ends.1, ends.0), whole, "upwards");
        }
        // From within one line to within another, with the number between them.
        let area = t.text_bounds("[src/cart.rs");
        let row = area.size.height / 7.0;
        let at = |n: f32| area.top() + row * (n + 0.5);
        let some = copied(t, point(area.right() - px(2.0), at(1.0)), point(area.right() - px(2.0), at(3.0)));
        assert_eq!(some, "\n10:    let note = \"two\n11:        lines\";");
        // From one number to another, and a word alone.
        let left = area.left() + px(3.0);
        assert_eq!(copied(t, point(left, at(2.0)), point(left, at(4.0))), "10:    let note = \"two\n11:        lines\";\n");
        // What is offered for a selection may lie over the word, so it goes first.
        t.click_at(point(area.right() + px(40.0), at(0.0)));
        t.until("nothing to be selected", |t| !t.sees("selection-bar"));
        t.move_to(point(area.left() + px(12.0), at(0.0)), None);
        t.press(MouseButton::Left, 2);
        t.release(MouseButton::Left, 2);
        t.keys("cmd-c");
        assert_eq!(t.clipboard(), "src");
    });
}

/// OpenCode, which has its database open for as long as it runs.
struct OpenCode(std::process::Child);

impl OpenCode {
    fn start(home: &std::path::Path) -> Self {
        let folder = home.join(".local/share/opencode");
        std::fs::create_dir_all(&folder).unwrap();
        let program = std::process::Command::new("/usr/bin/sqlite3")
            .arg(folder.join("opencode.db"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut this = Self(program);
        this.run("PRAGMA journal_mode = WAL;
            CREATE TABLE session (id TEXT, parent_id TEXT, directory TEXT, time_created INTEGER,
                time_updated INTEGER, title TEXT);
            CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
            CREATE TABLE part (id TEXT, message_id TEXT, session_id TEXT, data TEXT);");
        let (cwd, now) = (home.join("work"), chrono::Utc::now().timestamp_millis());
        this.run(&format!(
            "INSERT INTO session VALUES ('s', NULL, '{}', {at}, {at}, 'Fix the summary');",
            cwd.display(),
            at = now + 1000,
        ));
        this
    }

    fn run(&mut self, sql: &str) {
        use std::io::Write;
        writeln!(self.0.stdin.as_mut().unwrap(), "{sql}").unwrap();
    }

    fn writes(&mut self, id: &str, message: Value, parts: &[Value]) {
        let now = chrono::Utc::now().timestamp_millis();
        let mut sql = format!("BEGIN; INSERT INTO message VALUES ('{id}', 's', {now}, '{message}');");
        for (n, part) in parts.iter().enumerate() {
            sql += &format!("INSERT INTO part VALUES ('{id}-{n}', '{id}', 's', '{part}');");
        }
        self.run(&(sql + "COMMIT;"));
    }
}

impl Drop for OpenCode {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn opencode_is_followed_through_its_database() {
    let started = |core: &FakeCore| {
        core.add_session("opencode", "work");
        core.set("t1", "title", json!("OC | Fix the summary"));
    };
    e2e(started, |t| {
        let mut opencode = OpenCode::start(&t.home);
        let question = json!({ "type": "text", "text": "Make it fit" });
        opencode.writes("m1", json!({ "role": "user" }), &[question]);
        t.until_text("Make it fit");
        let works = |t: &mut E2e| t.app(|app, _| app.active_pane().is_some_and(|p| p.is_working()));
        t.until("it to work", works);

        let tool = |name: &str, state: Value| {
            json!({ "type": "tool", "tool": name, "callID": name, "state": state })
        };
        let edit = json!({
            "status": "completed",
            "input": { "filePath": "summary.css", "oldString": "420px", "newString": "100%" },
            "output": "Edit applied successfully.",
            "metadata": { "diff": "--- summary.css\n+++ summary.css\n@@ -1 +1 @@\n-width: 420px\n+width: 100%\n" },
        });
        let test = json!({
            "status": "completed",
            "input": { "command": "npm test" },
            "output": "1 failed\n",
            "metadata": { "exit": 1 },
        });
        let step = |finish: &str| {
            json!({ "role": "assistant", "finish": finish, "time": { "completed": 1 } })
        };
        opencode.writes("m2", step("tool-calls"), &[tool("edit", edit), tool("bash", test)]);
        t.until_text("1 failed");
        assert!(works(t), "it is between two steps");
        assert!(t.sees("tool-row-edit"));
        t.run(600);
        t.shot("at-work");

        let answer = json!({ "type": "text", "text": "One test still fails." });
        opencode.writes("m3", step("stop"), &[answer]);
        t.until_text("One test still fails.");
        t.until("it to be done", |t| !works(t));
        t.run(600);
    });
}
