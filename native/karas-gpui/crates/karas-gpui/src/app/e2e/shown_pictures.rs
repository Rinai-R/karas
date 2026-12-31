use image::{Rgb, RgbImage, imageops};
use serde_json::{Value, json};

use super::*;

/// A made-up page of an app, `n` telling them apart.
fn page(n: u32) -> RgbImage {
    let (w, h) = (1440, 900);
    let accent = [[91, 140, 255], [52, 199, 140], [255, 159, 67], [235, 87, 120], [150, 110, 250]];
    let accent = Rgb(accent[n as usize % 5]);
    let mut page = RgbImage::from_pixel(w, h, Rgb([246, 247, 250]));
    let mut block = |x: u32, y: u32, w: u32, h: u32, colour: Rgb<u8>| {
        imageops::replace(&mut page, &RgbImage::from_pixel(w, h, colour), x.into(), y.into());
    };
    block(0, 0, w, 72, accent);
    block(0, 72, 260, h - 72, Rgb([228, 231, 238]));
    for row in 0..6 {
        block(32, 112 + row * 56, 150 + row * 37 % 60, 20, Rgb([176, 183, 198]));
    }
    for card in 0..3 {
        let x = 300 + card * 376;
        block(x, 112, 340, 220, Rgb([255, 255, 255]));
        block(x + 24, 136, 160, 22, Rgb([120, 128, 145]));
        block(x + 24, 182, 90 + (n + card) % 4 * 50, 44, accent);
    }
    for bar in 0..12 {
        let tall = 80 + (bar * 53 + n * 97) % 340;
        block(320 + bar * 92, 860 - tall, 56, tall, accent);
    }
    page
}

fn blob(n: u32) -> String {
    format!("{n:064x}")
}

fn keep_blob(home: &std::path::Path, n: u32) {
    let dir = home.join(".omp/agent/blobs");
    std::fs::create_dir_all(&dir).unwrap();
    let mut bytes = std::io::Cursor::new(Vec::new());
    page(n).write_to(&mut bytes, image::ImageFormat::WebP).unwrap();
    std::fs::write(dir.join(blob(n)), bytes.into_inner()).unwrap();
}

fn calls(core: &FakeCore, calls: &[(&str, &str, Value)]) {
    let content: Vec<Value> = calls
        .iter()
        .map(|(id, name, input)| json!({ "type": "toolCall", "id": id, "name": name, "arguments": input }))
        .collect();
    core.record("t1", json!({ "role": "assistant", "content": content }));
}

/// The call ends with these words and the picture kept as `n`.
fn pictured(core: &FakeCore, id: &str, text: &str, n: u32) {
    let image = json!({ "type": "image", "mimeType": "image/webp", "data": format!("blob:sha256:{}", blob(n)) });
    let content = json!([{ "type": "text", "text": text }, image]);
    core.record("t1", json!({ "role": "toolResult", "toolCallId": id, "content": content, "isError": false }));
}

const NOTE: &str = "Read image file [image/png] (displayed as image/webp)
[Image: original 2880x1800, displayed at 1440x900. Multiply coordinates by 2.00 to map to original image.]";

const PAGES: [&str; 5] = ["home.png", "orders.png", "cart.png", "profile.png", "settings.png"];

fn looks_at_pages(core: &FakeCore) {
    core.add_session("omp", "work");
    let home = PathBuf::from(core.terminal("t1")["cwd"].as_str().unwrap()).parent().unwrap().to_path_buf();
    (0..6).for_each(|n| keep_blob(&home, n));
    page(1).save(home.join("work/orders.png")).unwrap();
    let asked = "这五张截图里，哪一页的按钮没有对齐？";
    core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": asked }] }));
    core.say("t1", "我先把五张截图都看一遍。");
    let ids = ["r0", "r1", "r2", "r3", "r4"];
    let reads: Vec<_> = ids.iter().zip(PAGES).map(|(id, name)| (*id, "read", json!({ "path": name }))).collect();
    calls(core, &reads);
    for (n, id) in ids.iter().enumerate() {
        pictured(core, id, NOTE, n as u32);
    }
    core.say("t1", "订单页的按钮偏了。我打开它再截一张确认。");
    calls(core, &[("s1", "browser", json!({ "i": "Taking a screenshot of the orders page" }))]);
    pictured(core, "s1", "Saved to shots/orders-now.png", 5);
    calls(core, &[("r9", "read", json!({ "path": "old.png" }))]);
    pictured(core, "r9", NOTE, 99);
    core.reply("t1", "就是这一页，中间那个按钮比两边低：\n\n<img src=\"orders.png\" alt=\"订单页\" width=\"300\">\n\n把它的上边距去掉就对齐了。");
}

fn use_settings(t: &mut E2e, settings: &str) {
    std::fs::create_dir_all(t.home.join("config")).unwrap();
    std::fs::write(t.home.join("config/settings.jsonc"), settings).unwrap();
}

#[test]
fn pictures_an_agent_looked_at_show_in_its_steps_and_its_answer() {
    e2e(looks_at_pages, |t| {
        t.until_text("就对齐了");
        // Offscreen there is no desktop to shine through, so a picture stands in for it.
        let desk = RgbImage::from_fn(720, 450, |x, y| Rgb([(x / 3) as u8, 90, (y / 2) as u8 + 30]));
        desk.save(t.home.join("desk.png")).unwrap();
        let desk = t.home.join("desk.png").display().to_string();
        let frosted = format!(
            r#""window": {{ "material": "frosted", "opacity": 0.6, "image": {{ "path": "{desk}" }} }}"#
        );
        for (name, look) in [
            ("light", r#""appearance": "light", "theme": "paper""#),
            ("frosted", &frosted),
            ("dark", r#""appearance": "dark""#),
        ] {
            use_settings(t, &format!(r#"{{ "language": "zh", {look} }}"#));
            t.move_to(point(px(700.0), px(5.0)), None);
            t.run(1800);
            t.shot(name);
            t.move_to(point(px(700.0), px(400.0)), None);
            t.wheel(3000.0);
            t.move_to(point(px(700.0), px(5.0)), None);
            t.run(600);
            t.shot(&format!("{name}-top"));
            t.move_to(point(px(700.0), px(400.0)), None);
            t.wheel(-3000.0);
        }
        t.move_to(point(px(700.0), px(400.0)), None);
        t.wheel(3000.0);

        let ids = ["r0", "r1", "r2", "r3", "r4"].map(|id| format!("pic-{id}-0"));
        t.until("the pages", |t| ids.iter().all(|id| t.sees(id)));
        let places = ids.each_ref().map(|id| t.bounds(id));
        assert!(places.iter().all(|at| at.origin.y == places[0].origin.y), "one row: {places:?}");
        for (n, at) in places.iter().enumerate() {
            let header = point(at.center().x, at.origin.y + px(4.0));
            let seen = t.picture_of(Bounds::centered_at(header, size(px(2.0), px(2.0))));
            let (seen, real) = (seen.get_pixel(1, 1).0, page(n as u32).get_pixel(700, 10).0);
            assert!(seen.iter().zip(real).all(|(a, b)| a.abs_diff(b) < 12), "{n}: {seen:?} {real:?}");
        }
        // On its own, it still is only as wide as it was asked to be, with its frame.
        let answer = t.all("md-img-").remove(0);
        assert_eq!(f32::from(t.bounds(&answer).size.width).round(), 312.0);
        // Another tool's comes the same way, below what the tool said.
        let shot = t.bounds("pic-s1-0");
        assert!(shot.origin.y > t.text_bounds("Saved to shots/orders-now.png").origin.y);
        let text = t.text();
        assert!(!text.contains("Read image file") && !text.contains("[Image: original"), "{text}");
        t.bounds("pic-missing-r9-0");
        assert!(text.contains("old.png · 图片无法显示"), "{text}");

        t.click("pic-r1-0");
        t.bounds("lightbox-card");
        t.run(500);
        t.shot("open");
        t.keys("escape");
        t.until("the viewer to go", |t| !t.sees("lightbox-backdrop"));
    });
}

const EMBEDS: &str = r#"Blocks:

<img src="shots/a.png" alt="First" width="300">
Words right below it.

<p align="center">
  <img alt="Second" src="/HOME/work/shots/b.png" height=90 />
</p>

Within <img src='~/c d.png' alt="Third" width="50%"> a line.

- In a list
  <img src="data:image/png;base64,DATA" alt="Fourth">

<iframe src="https://example.com/demo?a=1&amp;b=2" title="Live demo" width="100%"></iframe>

```html
<img src="shots/code.png" alt="code">
```

Also `<img src="shots/inline.png">` as code.

<img src="gone.png" alt="Fifth">

<!-- <img src="shots/a.png" alt="Hidden"> -->

The end. <img src="shots/a.png" alt="Unfin"#;

#[test]
fn pictures_and_pages_embedded_with_html_show_in_an_answer() {
    use base64::Engine;
    let said = |core: &FakeCore| {
        core.add_session("omp", "work");
        let work = PathBuf::from(core.terminal("t1")["cwd"].as_str().unwrap());
        let home = work.parent().unwrap();
        std::fs::create_dir_all(work.join("shots")).unwrap();
        for (n, path) in ["work/shots/a.png", "work/shots/b.png", "c d.png"].iter().enumerate() {
            page(n as u32).save(home.join(path)).unwrap();
        }
        let mut data = std::io::Cursor::new(Vec::new());
        page(3).write_to(&mut data, image::ImageFormat::Png).unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(data.into_inner());
        let text = EMBEDS.replace("/HOME", home.to_str().unwrap()).replace("DATA", &data);
        core.reply("t1", &text);
    };
    e2e(said, |t| {
        t.until_text("The end.");
        t.run(800);
        t.move_to(point(px(700.0), px(400.0)), None);
        // The widths of the pictures by their place in the answer, and all that is said.
        let mut widths = std::collections::BTreeMap::new();
        let mut look = |t: &mut E2e| {
            for id in t.all("md-img-") {
                if id.contains("missing") || !t.sees(&id) {
                    continue;
                }
                let place: usize = id.rsplit('-').next().unwrap().parse().unwrap();
                widths.insert(place, f32::from(t.bounds(&id).size.width).round());
            }
            t.text()
        };
        t.shot("bottom");
        let link = t.text_bounds("Live demo");
        t.click_at(link.origin + point(px(12.0), px(12.0)));
        t.until("the page", |t| t.opened().contains(&"https://example.com/demo?a=1&b=2".to_string()));
        let mut text = look(t);
        t.move_to(point(px(700.0), px(400.0)), None);
        t.wheel(3000.0);
        t.run(300);
        t.shot("top");
        text += &look(t);
        t.text_bounds("Words right below it.");
        // Each with its frame: 300, 90 high, half of the most there is, and as big as may be.
        assert_eq!(widths.into_values().collect::<Vec<_>>(), [312.0, 156.0, 292.0, 572.0]);

        assert!(text.contains("<img src=\"shots/code.png\" alt=\"code\">"), "{text}");
        assert!(text.contains("<img src=\"shots/inline.png\">"), "{text}");
        for gone in ["shots/a.png", "Hidden", "Unfin", "<iframe", "</p>", "base64"] {
            assert!(!text.contains(gone), "{gone} shows in {text}");
        }
        assert!(text.contains("Fifth (gone.png) · can't be shown"), "{text}");
    });
}
