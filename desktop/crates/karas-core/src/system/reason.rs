//! Why something failed, in the few words there is room for. What ssh and herdr-core say is long,
//! English, and names what was called before it comes to the point.

use crate::system::i18n::Lang;

/// What is shown of an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    pub text: String,
    /// All that was said, if `text` leaves something out.
    pub whole: Option<String>,
}

/// The point of what was `said`: the usual troubles with a computer in words of their own, and of
/// anything else what comes last.
pub fn short(said: &str, lang: Lang) -> String {
    let zh = lang == Lang::Zh;
    let low = said.to_ascii_lowercase();
    let with = |en: &str, zh_text: &str, what: Option<String>, tail: &str| match (what, zh) {
        (Some(what), true) => format!("{zh_text}：{what}{tail}"),
        (Some(what), false) => format!("{en}: {what}"),
        (None, true) => zh_text.to_string(),
        (None, false) => en.to_string(),
    };
    let at = ssh_address(said);
    if low.contains("could not resolve hostname") {
        let host = after(said, &low, "could not resolve hostname ");
        return with("Host not found", "找不到主机", host, "");
    }
    if low.contains("permission denied (") && !low.contains("permission denied (os error") {
        let who = said.split(": ").zip(low.split(": ").skip(1)).find(|(_, next)| next.starts_with("permission denied ("));
        return with("SSH access denied", "SSH 没有权限", who.map(|(who, _)| who.trim().to_string()), "");
    }
    if low.contains("timed out") {
        return match at {
            Some(at) => with("SSH timed out", "SSH 超时", Some(at), " 无响应"),
            None => with("Timed out", "超时", None, ""),
        };
    }
    if low.contains("connection refused") {
        return match at {
            Some(at) => with("SSH refused", "SSH 拒绝连接", Some(at), ""),
            None => with("Connection refused", "连接被拒绝", None, ""),
        };
    }
    if low.contains("permission denied") {
        return with("Permission denied", "没有权限", None, "");
    }
    capitalized(last_part(said))
}

/// The host and port in `connect to host 10.0.0.9 port 22`, or `Connection to 10.0.0.9 port 22`.
fn ssh_address(said: &str) -> Option<String> {
    let (before, after) = said.split_once(" port ")?;
    let host = before.rsplit(char::is_whitespace).next().filter(|host| !host.is_empty())?;
    let port: String = after.chars().take_while(char::is_ascii_digit).collect();
    if port.is_empty() {
        return None;
    }
    Some(if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") })
}

/// The word that follows `before` in `said`, which is `low` in small letters.
fn after(said: &str, low: &str, before: &str) -> Option<String> {
    let rest = &said[low.find(before)? + before.len()..];
    let word = rest.split(|c: char| c.is_whitespace()).next()?.trim_end_matches(':');
    (!word.is_empty()).then(|| word.to_string())
}

fn last_part(said: &str) -> &str {
    let line = said.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    let line = line.split_once(" (os error ").map_or(line, |(line, _)| line).trim_end_matches('.');
    let Some((before, last)) = line.rsplit_once(": ") else { return line };
    // A name alone says nothing, such as the terminal that isn't there.
    if last.contains(char::is_whitespace) || !last.is_ascii() {
        return last;
    }
    &line[before.rfind(": ").map_or(0, |at| at + 2)..]
}

pub fn capitalized(text: &str) -> String {
    let mut rest = text.chars();
    rest.next().map(|first| first.to_uppercase().chain(rest).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_troubles_with_a_computer_are_told_in_a_few_words() {
        let core = "herdr-core machine.add failed (failed): ";
        for (said, en, zh) in [
            (
                "ssh: connect to host 10.0.0.99 port 22: Operation timed out",
                "SSH timed out: 10.0.0.99:22",
                "SSH 超时：10.0.0.99:22 无响应",
            ),
            ("connect to host box port 2222: Connection refused", "SSH refused: box:2222", "SSH 拒绝连接：box:2222"),
            ("ssh: connect to host fe80::1 port 22: Connection refused", "SSH refused: [fe80::1]:22", "SSH 拒绝连接：[fe80::1]:22"),
            (
                "ssh: Could not resolve hostname Mini.local: nodename nor servname provided, or not known",
                "Host not found: Mini.local",
                "找不到主机：Mini.local",
            ),
            (
                "ssh: me@box: Permission denied (publickey,password).",
                "SSH access denied: me@box",
                "SSH 没有权限：me@box",
            ),
            ("read timed out", "Timed out", "超时"),
            // A file is no login.
            ("open /x: Permission denied (os error 13)", "Permission denied", "没有权限"),
        ] {
            let said = format!("{core}{said}");
            assert_eq!((short(&said, Lang::En).as_str(), short(&said, Lang::Zh).as_str()), (en, zh));
        }
    }

    #[test]
    fn of_anything_else_what_comes_last_is_left() {
        for (said, left) in [
            ("herdr-core terminal.run failed (failed): the holder did not answer", "The holder did not answer"),
            ("cannot reach me@box: ssh: connect to host box port 22: No route to host", "No route to host"),
            ("herdr-core terminal.get failed (not_found): unknown terminal: t1", "Unknown terminal: t1"),
            ("Warning: added the key\r\nHost key verification failed.\r\n", "Host key verification failed"),
            ("it can't be read: No such file or directory (os error 2)", "No such file or directory"),
            ("磁盘已满", "磁盘已满"),
            ("", ""),
        ] {
            assert_eq!(short(said, Lang::En), left);
        }
    }
}
