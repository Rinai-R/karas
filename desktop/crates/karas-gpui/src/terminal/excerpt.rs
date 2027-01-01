//! What an agent is given of a terminal.

use karas_core::system::i18n::Lang;

use crate::terminal::terminal_view::is_kitty_placeholder_grapheme;

/// The last ones are kept: what went wrong is mostly at the end.
const LINES: usize = 200;
/// As many letters, for programs that print very long lines.
const LETTERS: usize = 20_000;
const TITLE: usize = 40;

/// The end of `text` as code, below which terminal it is from and how much is left out before.
pub fn excerpt(text: &str, title: &str, address: &str, lang: Lang) -> Option<String> {
    let lines: Vec<String> = text.lines().filter_map(without_pictures).collect();
    let first = lines.iter().position(|line| !line.is_empty())?;
    let last = lines.iter().rposition(|line| !line.is_empty())?;
    let lines = &lines[first..=last];

    let mut letters = 0;
    let fits = |line: &&String| {
        letters += line.chars().count();
        letters <= LETTERS
    };
    let kept = lines.iter().rev().take(LINES).take_while(fits).count().max(1);
    let (left_out, lines) = lines.split_at(lines.len() - kept);
    let left_out = match (left_out.len(), lang) {
        (0, _) => String::new(),
        (n, Lang::Zh) => format!("，前面省略了 {n} 行"),
        (1, Lang::En) => ", 1 line before this left out".to_string(),
        (n, Lang::En) => format!(", {n} lines before this left out"),
    };

    let mut title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.chars().count() > TITLE {
        title = title.chars().take(TITLE).chain(['…']).collect();
    }
    let from = match lang {
        Lang::Zh => format!("终端「{title}」（{address}）里的内容{left_out}："),
        Lang::En => format!("From the terminal “{title}” ({address}){left_out}:"),
    };
    let lines = lines.join("\n");
    let fence = "`".repeat(longest_run(&lines, '`').max(2) + 1);
    Some(format!("{from}\n{fence}\n{lines}\n{fence}"))
}

/// A line without the letters that stand for parts of a picture, `None` if it has nothing else.
fn without_pictures(line: &str) -> Option<String> {
    if !line.contains('\u{10EEEE}') {
        return Some(line.trim_end().to_string());
    }
    let mut in_picture = false;
    let text = line.chars().filter(|c| {
        // The marks after such a letter tell which part it is.
        in_picture = is_kitty_placeholder_grapheme(c.encode_utf8(&mut [0; 4]))
            || in_picture && ('\u{300}'..'\u{2000}').contains(c);
        !in_picture
    });
    let text = text.collect::<String>();
    let text = text.trim_end();
    (!text.is_empty()).then(|| text.to_string())
}

fn longest_run(text: &str, letter: char) -> usize {
    text.split(|c| c != letter).map(str::len).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Option<String> {
        excerpt(text, "bakery", "box/t1", Lang::En)
    }

    #[test]
    fn a_long_text_keeps_its_end_and_says_how_much_is_left_out() {
        let lines = |n: usize| (1..=n).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
        let whole = of(&lines(200)).unwrap();
        assert!(whole.starts_with("From the terminal “bakery” (box/t1):\n```\nline 1\n"), "{whole}");
        let cut = of(&lines(523)).unwrap();
        assert!(cut.starts_with("From the terminal “bakery” (box/t1), 323 lines before this left out:\n```\nline 324\n"));
        assert!(cut.ends_with("line 523\n```"));
        let zh = excerpt(&lines(201), "面包店", "t1", Lang::Zh).unwrap();
        assert!(zh.starts_with("终端「面包店」（t1）里的内容，前面省略了 1 行：\n```\nline 2\n"), "{zh}");
        // One line may be longer than all that is kept otherwise.
        let long = "x".repeat(LETTERS + 1);
        assert!(of(&format!("before\n{long}")).unwrap().contains(", 1 line before this left out:\n```\nxxx"));
        assert!(of(&format!("{long}\nafter")).unwrap().ends_with("left out:\n```\nafter\n```"));
    }

    #[test]
    fn blanks_go_and_neither_code_nor_pictures_break_it() {
        assert_eq!(of(" \n\n  "), None);
        assert_eq!(of("\n  a  \n\nb \n\n").unwrap().split_once('\n').unwrap().1, "```\n  a\n\nb\n```");
        assert!(of("```sh\nls\n```").unwrap().ends_with(":\n````\n```sh\nls\n```\n````"));
        let picture = "\u{10eeee}\u{305}\u{30d}\u{10eeee}";
        let text = of(&format!("a\n{picture}\n{picture} 面包\nb")).unwrap();
        assert!(text.ends_with("```\na\n 面包\nb\n```"), "{text}");
    }
}
