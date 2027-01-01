//! What answers have besides plain Markdown, as it shows in the window.

use super::*;

/// Starts with one session in which the agent said these, one after the other.
fn saying(texts: &'static [&'static str]) -> impl Fn(&FakeCore) {
    move |core| {
        let address = core.add_session("omp", "work");
        texts.iter().for_each(|text| core.reply(&address, text));
        core.long_ago(&address);
    }
}

#[track_caller]
fn assert_without(t: &E2e, marks: &[&str]) {
    let text = t.text();
    for mark in marks {
        assert!(!text.contains(mark), "{mark} in {text}");
    }
}

/// What a click with the mouse held from the one text to the other selects.
fn copied(t: &mut E2e, from: &str, to: &str) -> String {
    let (from, to) = (t.text_bounds(from), t.text_bounds(to));
    t.drag(point(from.left() + px(1.0), from.center().y), point(to.right() + px(4.0), to.center().y));
    t.bounds("selection-bar");
    t.keys("cmd-c");
    t.clipboard()
}

#[test]
fn blocks_between_colons_show_as_blocks() {
    e2e(
        saying(&["Before.\n\n:::warning Shelf 2 is **not** empty\nTake these off:\n\n- the lamps\n- the box\n:::\n\n\
                  ::::note\nOuter words.\n\n:::tip Inner title\nInner words.\n:::\n::::\n\n:::steps\n- a step\n:::\n\nAfter."]),
        |t| {
            t.until_text("After.");
            assert_without(t, &[":::", "warning", "steps", "**"]);
            let blocks: Vec<_> = t.all("callout-").iter().map(|id| t.bounds(id)).collect();
            assert_eq!(blocks.len(), 3);
            let around = |t: &mut E2e, text: &str| {
                let at = t.text_bounds(text).center();
                blocks.iter().filter(|block| block.contains(&at)).count()
            };
            for (text, count) in [("Before.", 0), ("Shelf 2", 1), ("the box", 1), ("Note", 1), ("Inner title", 2), ("Inner words", 2), ("a step", 0), ("After.", 0)] {
                assert_eq!(around(t, text), count, "{text}");
            }
            t.shot("blocks");

            let copied = copied(t, "Before.", "Inner words.");
            for part in ["Before.", "Shelf 2 is not empty", "the box", "Outer words.", "Inner words."] {
                assert!(copied.contains(part), "{part} in {copied}");
            }
        },
    );
}

#[test]
fn words_in_a_block_are_found() {
    let on_screen = || {
        let mut runs = crate::content::chat_selection::painted().into_iter();
        runs.any(|(text, at)| text.contains("needle") && at.top() > px(0.0))
    };
    e2e(
        |core| {
            let address = core.add_session("omp", "work");
            core.reply(&address, ":::note Title\nA needle.\n:::");
            (0..3).for_each(|_| core.reply(&address, &"Hay.\n\n".repeat(40)));
            core.long_ago(&address);
        },
        |t| {
            t.until_text("Hay.");
            t.run(500);
            assert!(!on_screen());
            t.keys("cmd-f");
            t.type_text("needle");
            t.until("the words in the block", |_| on_screen());
        },
    );
}

#[test]
fn a_block_shows_no_mark_before_its_end_is_written() {
    e2e(
        saying(&[
            "One.\n\n:::",
            "Two.\n\n:::warn",
            "Three.\n\n:::warning Half a ti",
            "Four.\n\n:::warning Title\nFirst words.\n\n- a po",
            "Five.\n\n::::note\nOuter.\n\n:::tip\nInner.\n:::\n::",
        ]),
        |t| {
            t.until_text("Inner.");
            t.until_text("First words.");
            assert_without(t, &["::"]);
            assert_eq!(t.all("callout-").len(), 4);
        },
    );
}

#[test]
fn thousands_of_blocks_that_never_end_show_as_text() {
    e2e(
        |core| {
            let address = core.add_session("omp", "work");
            core.reply(&address, &format!("In a title.\n\n{}\n:::", ":::note ".repeat(5000)));
            core.reply(&address, &format!("A log.\n\n{}Last words.", ":::note\n".repeat(5000)));
            core.long_ago(&address);
        },
        |t| {
            t.until_text("In a title.");
            t.until_text("Last words.");
            assert_eq!(t.all("callout-").len(), 9);
        },
    );
}

#[test]
fn what_is_nested_without_end_opens_and_shows_its_words() {
    let texts = || {
        let list: String = (0..100).map(|n| format!("{}- at {n}\n", "  ".repeat(n))).collect();
        [
            "> ".repeat(200),
            "> ".repeat(5000),
            "- ".repeat(200),
            "- ".repeat(5000),
            "1. ".repeat(200),
            "> - ".repeat(200),
            format!(":::note\n{}", "> ".repeat(200)),
            format!("{list}\n\n"),
            // None of these is a block.
            "*a **b ".repeat(2000),
            "[".repeat(5000),
            "***".repeat(3000),
        ]
    };
    e2e(
        move |core| {
            let address = core.add_session("omp", "work");
            for (n, text) in texts().iter().enumerate() {
                core.reply(&address, &format!("{text}Deep {n}."));
            }
            core.reply(&address, &format!("{}One.\n\n{}Two.", "> ".repeat(200), "- ".repeat(200)));
            core.long_ago(&address);
        },
        move |t| {
            for n in 0..texts().len() {
                t.until_text(&format!("Deep {n}."));
            }
            t.until_text("at 99");
            assert_eq!(copied(t, "One.", "Two."), "One.\nTwo.");
            let on_screen = || {
                let mut runs = crate::content::chat_selection::painted().into_iter();
                runs.any(|(text, at)| text.contains("Deep 0.") && at.top() > px(0.0))
            };
            assert!(!on_screen());
            t.keys("cmd-f");
            t.type_text("deep 0.");
            t.until("what was found", |_| on_screen());
        },
    );
}

#[test]
fn colons_in_code_stay() {
    e2e(saying(&["Write it so:\n\n```text\n:::note\nwords\n:::\n```\n\n:::note\nOr `:::tip`.\n:::\n"]), |t| {
        t.until_text("Or");
        let text = t.text();
        assert!(text.contains(":::note\nwords\n:::") && text.contains(":::tip"), "{text}");
        assert_eq!(t.all("callout-").len(), 1);
    });
}

#[test]
fn notes_as_github_has_them_show_as_blocks() {
    e2e(saying(&["> [!IMPORTANT]\n> The count closes.\n\n> Only said.", "> [!NO"]), |t| {
        t.until_text("Only said.");
        t.until_text("Important");
        assert_without(t, &["[!"]);
        assert_eq!(t.all("callout-").len(), 1);
    });
}

#[test]
fn words_in_html_are_not_lost() {
    e2e(
        saying(&["<div align=\"center\">Centered words</div>\n\n<details>\n<summary>The summary</summary>\n\nHidden words.\n\n</details>\n\n\
                  H<sub>2</sub>O and 10<sup>3</sup>, <kbd>Cmd</kbd>, <u>under</u>, <b>bold</b> and <name>.",
                 "Half.\n\n<details>\n<summa"]),
        |t| {
            for text in ["Centered words", "The summary", "Hidden words.", "H₂O and 10³", "and <name>.", "Half."] {
                t.until_text(text);
            }
            assert_without(t, &["<sub", "<kbd", "<u>", "</", "<b>", "<summa"]);
        },
    );
}

#[test]
fn columns_of_a_table_are_aligned() {
    e2e(saying(&["| Name | Left | Price |\n| :--- | :---: | ---: |\n| Lamp | 12 | 25.00 |\n| Kettle | 1234567 | 3.50 |\n"]), |t| {
        let near = |a: Pixels, b: Pixels| (a - b).abs() < px(1.0);
        let [head, long, short] = ["Price", "25.00", "3.50"].map(|text| t.text_bounds(text));
        assert!(near(head.right(), long.right()) && near(long.right(), short.right()), "{head:?} {long:?} {short:?}");
        // Otherwise each would just fill its cell.
        assert!(short.left() > long.left() + px(3.0), "{long:?} {short:?}");
        let [head, short, long] = ["Left", "12", "1234567"].map(|text| t.text_bounds(text));
        assert!(near(head.center().x, short.center().x) && near(short.center().x, long.center().x));
        assert!(short.left() > long.left() + px(3.0), "{long:?} {short:?}");
        let [head, name] = ["Name", "Kettle"].map(|text| t.text_bounds(text));
        assert!(near(head.left(), name.left()));
        assert_eq!(copied(t, "25.00", "25.00"), "25.00");
    });
}

#[test]
fn a_formula_stays_in_its_item_of_a_list() {
    e2e(
        saying(&["1. Add up\n   $$\\sum_{i=1}^n i$$\n2. Divide\n\n   $$\n   \\frac{a}{b}\n   $$\n3. Done\n\nAfter.", "- Half\n  $$\n  \\frac{c"]),
        |t| {
            t.until_text("After.");
            for (item, formula) in [("Add up", "\\sum"), ("Divide", "{a}{b}"), ("Half", "\\frac{c")] {
                let (item, formula) = (t.text_bounds(item), t.text_bounds(formula));
                assert!((item.left() - formula.left()).abs() < px(1.0), "{item:?} {formula:?}");
            }
        },
    );
}

#[test]
fn formulas_in_latex_brackets_are_drawn() {
    e2e(saying(&["With \\(x_1\\) as `\\(x\\)`:\n\n\\[\n\\frac{a}{b}\n\\]\n\n\\[ y = x \\]\n\nAfter.", "Half.\n\n\\[ z = "]), |t| {
        t.until_text("After.");
        t.until_text("Half.");
        assert!(t.text().contains("x₁") && t.text().contains("as \u{202F}\\(x\\)"), "{}", t.text());
        let formula = t.text_bounds("\\frac{a}{b}");
        assert!(colours(&t.picture_of(formula)) > 3);
        assert_without(t, &["\\[", "\\]", "[ y"]);
        assert_eq!(t.all("math-copy-").len(), 3);
    });
}
