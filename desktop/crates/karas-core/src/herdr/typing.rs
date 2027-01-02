//! How a message gets into the input of an agent, and back out of it if the agent doesn't take it.
//!
//! What was pasted and not submitted would go with the next message. So it is taken out of omp's input
//! again, but only if that was empty before and ends with our words now: anything else may be someone's
//! draft. What can't be taken out is noted on the terminal, and nothing more is sent as long as it is
//! seen there. Other agents don't all have the cursor in their input, so theirs is never cleared.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{Value, json};
use unicode_width::UnicodeWidthChar;

use super::{
    FRAME_DATA, HerdrClient, LinkEvent, RpcError, is_command, open_attach_link, parse_terminal_pane,
    run_attach_link, turn_of,
};
use crate::sessions::asks::ASKS;
use crate::sessions::prompt::strip_ansi;
use crate::system::i18n::Trouble;

/// Why a message counts as not sent though it was typed. Sent again, it would be there twice.
pub const LEFT_IN_INPUT: Trouble = Trouble(
    "the agent didn't start on it. It may still be in the input of its terminal, so look there \
     before you send it again",
    "智能体没有开始处理。内容可能还留在它终端的输入框里，重发前请先看一下",
);
const TAKEN_BACK: Trouble = Trouble(
    "the agent didn't start on it, so it was taken out of its input. You can send it again",
    "智能体没有开始处理，已经从它的输入框里取回，可以再发一次",
);
const STILL_THERE: Trouble = Trouble(
    "a message that didn't go is still in the input of its terminal, and this one would be added to \
     it. Send or clear that one in the terminal first",
    "上一条没发出去的内容还留在它终端的输入框里，再发会粘在一起。请先在终端里发出或清掉它",
);
const OCCUPIED: Trouble = Trouble(
    "something else is in the input of its terminal, and the message would be added to it. Send or clear \
     that first",
    "它终端的输入框里有别的内容，发过去会粘在一起。请先发出或清掉它",
);
/// The user stopped it on its way.
pub const STOPPED: Trouble = Trouble("it was stopped before it was sent", "发送前已停止");

/// The turn and the last words of what stayed in the input, on the terminal itself: it outlives Karas,
/// and other programs send to it too.
const LEFT_LABEL: &str = "karas.left";
/// The same for those whose core was gone just then, by address.
static UNNOTED: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// omp folds a paste with more lines or UTF-16 units than this, and adds a space to it. From 100 lines
/// on, or what its settings say, it first asks what to do with one, and the Enter that follows answers
/// that instead of sending. 19.8 saves one over 2000 lines to a file and sends the name of that.
const FOLDS_OVER: (usize, usize) = (10, 1000);
/// How many of its last characters tell a message.
const TAIL: usize = 60;

/// Takes a message back that is on its way.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<Mutex<Way>>);

#[derive(Debug, Default)]
struct Way {
    stopped: bool,
    /// The core types nothing anymore once this is hung up, unless it did already.
    line: Option<UnixStream>,
}

impl Stop {
    pub fn ask(&self) {
        let mut way = self.0.lock();
        way.stopped = true;
        if let Some(line) = way.line.take() {
            let _ = line.shutdown(Shutdown::Both);
        }
    }

    pub(crate) fn is_asked(&self) -> bool {
        self.0.lock().stopped
    }

    pub(super) fn check(&self) -> Result<()> {
        ensure!(!self.is_asked(), STOPPED);
        Ok(())
    }

    fn hold(&self, line: &UnixStream) -> Result<()> {
        let mut way = self.0.lock();
        ensure!(!way.stopped, STOPPED);
        way.line = Some(line.try_clone()?);
        Ok(())
    }
}

/// Whether it is certain that nothing was typed: a question came first, or the core said so, and not
/// that it lost another machine meanwhile.
fn was_refused(err: &anyhow::Error) -> bool {
    err.downcast_ref() == Some(&ASKS) || err.downcast_ref::<RpcError>().is_some_and(|err| {
        !err.message.starts_with("lost the line") && !err.message.contains("didn't answer within")
    })
}

fn folds(text: &str) -> bool {
    text.matches('\n').count() >= FOLDS_OVER.0 || text.encode_utf16().count() > FOLDS_OVER.1
}

/// What to paste one after another, so that omp takes each as it is.
fn pieces(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if !folds(&text) {
        return vec![text];
    }
    let (mut all, mut rest) = (Vec::new(), text.as_str());
    // omp would run it. It doesn't if that is in a folded paste.
    if text.trim_start().starts_with(['!', '$']) {
        let (head, tail) = folded_head(rest);
        all.push(head.to_string());
        rest = tail;
    }
    while !rest.is_empty() {
        let (piece, tail) = rest.split_at(end_of_piece(rest));
        all.push(piece.to_string());
        rest = tail;
    }
    all
}

/// Where a piece ends that omp doesn't fold. Not at the end of a line: a piece that is nothing but
/// paths of pictures would be taken for these.
fn end_of_piece(text: &str) -> usize {
    let (mut lines, mut units, mut best, mut begins) = (1, 0, None, false);
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        lines += usize::from(c == '\n');
        if lines > FOLDS_OVER.0 || units > FOLDS_OVER.1 {
            return best.unwrap_or(at);
        }
        if begins && c != '\n' {
            best = Some(at + c.len_utf8());
        }
        begins = c == '\n';
    }
    text.len()
}

/// A beginning that omp folds but doesn't ask about, and the rest. It ends at a space, which omp puts
/// back. Where there is none a line gets one at its end.
fn folded_head(text: &str) -> (&str, &str) {
    const MOST_LINES: usize = 50;
    let (mut lines, mut units, mut line_end) = (1, 0, None);
    for (at, c) in text.char_indices() {
        if lines > FOLDS_OVER.0 || units > FOLDS_OVER.1 {
            match c {
                ' ' => return (&text[..at], &text[at + 1..]),
                '\n' if line_end.is_none() => line_end = Some(at),
                _ if lines > MOST_LINES => break,
                _ => {}
            }
        }
        units += c.len_utf16();
        lines += usize::from(c == '\n');
    }
    text.split_at(line_end.filter(|_| lines > MOST_LINES).unwrap_or(text.len()))
}

/// The screen of omp down to the cursor, which is in its input.
struct Input(Vec<String>);

/// What neither is a space nor part of a frame around the input or a mark before it.
fn bare(text: &str) -> String {
    let counts = |c: &char| {
        !c.is_whitespace() && !matches!(c, '\u{2500}'..='\u{259f}' | '❯' | '›' | '>' | '»' | '\u{a0}')
    };
    text.chars().filter(counts).collect()
}

fn tail_of(text: &str) -> String {
    let bare = bare(text);
    let skip = bare.chars().count().saturating_sub(TAIL);
    bare.chars().skip(skip).collect()
}

/// What agents show in place of a long paste.
static RE_FOLDED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\[pasted?[^\]]*\]|📄#\d+").expect("valid fold regex"));

/// Whether there is room for a message in the input of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    Empty,
    Draft,
    /// It is no omp, or can't be seen.
    Unknown,
}

/// What is in the input of an agent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum There {
    Nothing,
    Ours,
    /// Or nobody can tell.
    Else,
}

/// The words at the bottom of a screen, where most agents have their input. Further up the
/// conversation may say the same.
fn low_rows(screen: &str) -> String {
    const ROWS: usize = 8;
    let clean = strip_ansi(screen);
    let rows: Vec<_> = clean.lines().map(bare).filter(|row| !row.is_empty()).collect();
    rows[rows.len().saturating_sub(ROWS)..].concat()
}

impl Input {
    /// From what the core paints for one who comes to a terminal: the rows, then where the cursor is.
    /// `None` if that isn't all there. A dialog hides the cursor, and then nobody can tell.
    fn read(paint: &str) -> Option<Option<Self>> {
        static RE_CURSOR: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\x1b\[(\d+);(\d+)H").expect("valid cursor regex"));
        let cursor = RE_CURSOR.captures_iter(paint).last()?;
        if paint.rfind("\x1b[?25l") > paint.rfind("\x1b[?25h") {
            return Some(None);
        }
        let at = |n: usize| cursor[n].parse::<usize>().ok()?.checked_sub(1);
        let (row, column) = (at(1)?, at(2)?);
        let shown = strip_ansi(&paint[..cursor.get(0)?.start()]);
        let mut rows: Vec<String> = shown.split('\n').take(row + 1).map(String::from).collect();
        rows.resize(row + 1, String::new());
        let (last, mut left) = (rows.pop()?, column);
        // Right of the cursor may be what the agent suggests.
        let fits = |c: &char| left.checked_sub(c.width().unwrap_or(0)).map(|now| left = now).is_some();
        rows.push(last.chars().take_while(fits).collect());
        Some(Some(Self(rows)))
    }

    fn is_empty(&self) -> bool {
        self.0.last().is_none_or(|row| bare(row).is_empty())
    }

    /// Whether its last words are these, or something is folded there.
    fn ends_with(&self, tail: &str) -> bool {
        if self.is_empty() {
            return false;
        }
        let all: String = self.0.iter().map(|row| bare(row)).collect();
        let folded = RE_FOLDED.find_iter(&all).last().is_some_and(|found| found.end() == all.len());
        !tail.is_empty() && all.ends_with(tail) || folded
    }

    /// Whether its last row is some of `text`, of which not all was pasted.
    fn ends_within(&self, text: &str) -> bool {
        let row = self.0.last().map(|row| bare(row)).unwrap_or_default();
        !row.is_empty() && bare(text).contains(&row)
    }
}

/// A message that is given to an agent.
pub(crate) struct Typing<'a> {
    client: &'a HerdrClient,
    address: &'a str,
    stop: &'a Stop,
    agent: String,
    size: (u16, u16),
    /// It doesn't report what it does.
    silent: bool,
    turn: u64,
    worked: bool,
    /// Whether nothing was in the input before, once that was looked at.
    was_empty: bool,
    /// Pictures and videos are in the input.
    has_media: bool,
}

impl HerdrClient {
    /// Gets the agent at `address` ready to be told something. One that was quit is started again.
    pub(crate) fn type_to<'a>(&'a self, address: &'a str, stop: &'a Stop) -> Result<Typing<'a>> {
        let (silent, record) = self.wake(address, stop)?;
        stop.check()?;
        let pane = parse_terminal_pane(&record, None).unwrap_or_default();
        let typing = Typing {
            client: self,
            address,
            stop,
            agent: pane.display_agent().to_string(),
            size: (pane.cols, pane.rows),
            silent,
            turn: turn_of(&record),
            worked: pane.is_working(),
            was_empty: false,
            has_media: false,
        };
        let noted = record["labels"][LEFT_LABEL].as_str().filter(|left| !left.is_empty()).map(String::from);
        let unnoted = UNNOTED.lock().get(address).cloned();
        for left in noted.iter().chain(&unnoted) {
            let (turn, tail) = left.split_once(' ').unwrap_or_default();
            let is_since = turn == typing.turn.to_string() && !typing.worked;
            ensure!(!is_since || typing.look(tail, None)? != There::Ours, STILL_THERE);
        }
        if noted.is_some() {
            self.set_label(address, LEFT_LABEL, "")?;
        }
        UNNOTED.lock().remove(address);
        Ok(typing)
    }

    /// Whether someone is writing in the input of the agent at `address`. Blocks on the core.
    pub fn room_at(&self, address: &str) -> Room {
        let is_omp = self.session_at(address).is_ok_and(|pane| pane.display_agent() == "omp");
        match self.input(address) {
            Ok(input) if is_omp => if input.is_empty() { Room::Empty } else { Room::Draft },
            _ => Room::Unknown,
        }
    }

    /// What is in the input of the omp at `address`.
    fn input(&self, address: &str) -> Result<Input> {
        let size = self.session_at(address).map(|pane| (pane.cols, pane.rows))?;
        let (reader, writer) = open_attach_link(&self.socket)?;
        reader.set_read_timeout(Some(Duration::from_secs(2))).ok();
        let params = json!({
            "terminal": address, "cols": size.0, "rows": size.1, "history": 0, "observe": true,
        });
        let (mut paint, mut input) = (Vec::new(), None);
        run_attach_link(reader, &writer, &params, |event| {
            if let LinkEvent::Frame(FRAME_DATA, bytes) = event {
                paint.extend(bytes);
                input = Input::read(&String::from_utf8_lossy(&paint));
            }
            input.is_none()
        });
        writer.lock().shutdown();
        input.flatten().context("the input of the agent can't be seen")
    }

    /// Empties the input of the omp at `address`, which ends with `tail`.
    fn clear_input(&self, address: &str, tail: &str) -> Result<bool> {
        const LIMIT: Duration = Duration::from_secs(2);
        self.send_keys(address, &["ctrl+c"])?;
        let (since, mut again) = (Instant::now(), false);
        while since.elapsed() < LIMIT {
            std::thread::sleep(Duration::from_millis(60));
            let now = self.input(address);
            if now.as_ref().is_ok_and(Input::is_empty) {
                return Ok(true);
            }
            // omp can be set to want it twice, or to ask. Without its word for that another key would
            // quit it, or send.
            let key = match now {
                _ if again => continue,
                Ok(now) if now.ends_with(tail) => ("again to clear", "ctrl+c"),
                Ok(_) => continue,
                Err(_) => ("Clear the prompt?", "enter"),
            };
            let screen = self.read_screen(address, 0)?;
            if screen.contains(key.0) && (key.1 != "enter" || screen.contains("❯ Yes")) {
                self.send_keys(address, &[key.1])?;
                again = true;
            }
        }
        Ok(false)
    }
}

impl Typing<'_> {
    /// Pastes each of `paths` into the input by itself, as omp makes attachments of them then.
    pub fn paste_media(&mut self, paths: &[String]) -> Result<()> {
        self.look_first();
        self.ensure_asks_nothing()?;
        self.client.paste_ahead(self.address, self.size, paths)?;
        self.has_media = true;
        Ok(())
    }

    /// Whether pictures and videos still are in the input, for the next message.
    pub fn has_media(&self) -> bool {
        self.has_media
    }

    /// Gives the agent `text` and returns the turn it was in then. If that fails nothing of it is left
    /// in the input, or that is noted. `caller` is the session it comes from, which the agent is told.
    pub fn submit(&mut self, caller: &str, text: &str) -> Result<u64> {
        let mut ahead = if self.is_omp() { pieces(text) } else { vec![text.to_string()] };
        let last = ahead.pop().unwrap_or_default();
        if !self.has_media {
            self.look_first();
        }
        if !ahead.is_empty() {
            self.wait_for_room()?;
            self.ensure_asks_nothing()?;
            if let Err(err) = self.client.paste_ahead(self.address, self.size, &ahead) {
                return self.find_out(text, err);
            }
        }
        let (has_part, handed) = (!ahead.is_empty() || self.has_media, Cell::new(false));
        let submit = |line: UnixStream| {
            self.stop.hold(&line)?;
            handed.set(true);
            HerdrClient::submit_on(line, caller, self.address, &last)
        };
        let sent = match self.silent {
            true => self.client.unless_it_asks(self.address, submit),
            false => self.client.connect().and_then(submit),
        };
        match sent {
            Ok(sent) if sent["started"] == false && !self.silent => self.expect_reaction(text, &sent),
            Ok(sent) => Ok(turn_of(&sent)),
            Err(err) if !has_part && !handed.get() => Err(err),
            Err(err) if was_refused(&err) => Err(if has_part { self.undo(text, err) } else { err }),
            Err(err) => self.find_out(text, err),
        }
    }

    fn ensure_asks_nothing(&self) -> Result<()> {
        if self.silent { self.client.ensure_asks_nothing(self.address) } else { Ok(()) }
    }

    fn is_omp(&self) -> bool {
        self.agent == "omp"
    }

    fn look_first(&mut self) {
        self.was_empty = self.is_omp() && self.client.input(self.address).is_ok_and(|now| now.is_empty());
    }

    /// Looks for a message that ends with `tail` in the input, or for a part of `text`.
    fn look(&self, tail: &str, text: Option<&str>) -> Result<There> {
        if !self.is_omp() {
            let low = low_rows(&self.client.read_screen(self.address, 0)?);
            let is_there = !tail.is_empty() && low.contains(tail) || RE_FOLDED.is_match(&low);
            return Ok(if is_there { There::Ours } else { There::Else });
        }
        let now = self.client.input(self.address)?;
        let is_part = |text| self.was_empty && now.ends_within(text);
        Ok(match () {
            () if now.is_empty() => There::Nothing,
            () if now.ends_with(tail) || text.is_some_and(is_part) => There::Ours,
            () => There::Else,
        })
    }

    /// The core has the last piece wait for what someone is typing there, which would be too late for
    /// the others.
    fn wait_for_room(&mut self) -> Result<()> {
        const LIMIT: Duration = Duration::from_secs(60);
        let since = Instant::now();
        while !self.was_empty && !self.has_media {
            self.stop.check()?;
            let Ok(input) = self.client.input(self.address) else { break };
            self.was_empty = input.is_empty();
            if !self.was_empty {
                ensure!(since.elapsed() < LIMIT, OCCUPIED);
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        self.stop.check()
    }

    /// Fails if the agent still is as it was when the message `sent` went in. The core watched it
    /// for a few seconds before.
    fn expect_reaction(&mut self, text: &str, sent: &Value) -> Result<u64> {
        const LIMIT: Duration = Duration::from_secs(5);
        let since = Instant::now();
        while !is_command(text) && since.elapsed() < LIMIT {
            if self.stop.is_asked() {
                return self.find_out(text, STOPPED.into());
            }
            // The core may be gone for a moment.
            let now = self.now();
            if now.is_ok_and(|now| now["turn"] != sent["turn"] || now["status"]["state"] != sent["status"]) {
                return Ok(turn_of(sent));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        match self.look(&tail_of(text), None) {
            // It took it, and doesn't say so.
            Ok(There::Nothing) if self.was_empty => Ok(turn_of(sent)),
            Ok(There::Ours) if self.is_omp() => Err(self.take_back(text)),
            _ if is_command(text) => Ok(turn_of(sent)),
            _ => Err(self.take_back(text)),
        }
    }

    /// Takes the message out of the input again, if nothing else can be there. Gives what to say of it.
    fn take_back(&mut self, text: &str) -> anyhow::Error {
        let tail = tail_of(text);
        if self.was_empty && matches!(self.look(&tail, Some(text)), Ok(There::Ours)) {
            match self.client.clear_input(self.address, &tail) {
                Ok(true) => {
                    self.has_media = false;
                    return TAKEN_BACK.into();
                }
                Ok(false) => {}
                Err(err) => log::warn!("the input of {} isn't cleared: {err:#}", self.address),
            }
        }
        self.note_left(&tail);
        LEFT_IN_INPUT.into()
    }

    fn note_left(&self, tail: &str) {
        let left = format!("{} {tail}", self.turn);
        if let Err(err) = self.client.set_label(self.address, LEFT_LABEL, &left) {
            log::warn!("what is left in {} isn't noted there: {err:#}", self.address);
            UNNOTED.lock().insert(self.address.to_string(), left);
        }
    }

    /// Takes out what was pasted of a message that failed with `err`.
    fn undo(&mut self, text: &str, err: anyhow::Error) -> anyhow::Error {
        if !matches!(self.look(&tail_of(text), Some(text)), Ok(There::Ours)) {
            return err;
        }
        let said = self.take_back(text);
        if said.downcast_ref() == Some(&TAKEN_BACK) { err } else { said }
    }

    /// Nobody said what became of the message: the user stopped it on its way, or the core was gone with
    /// `err`. That restarts within a moment, and then often has pasted the message without the Enter.
    /// One that the agent has is sent, and stopped if the user wanted that.
    fn find_out(&mut self, text: &str, err: anyhow::Error) -> Result<u64> {
        /// Within which one that has it is at work.
        const WORKS: Duration = Duration::from_secs(2);
        /// Within which the core is back.
        const BACK: Duration = Duration::from_secs(10);
        let is_ours = |it: &Self| matches!(it.look(&tail_of(text), Some(text)), Ok(There::Ours));
        let (since, mut seen, mut is_there) = (Instant::now(), None, false);
        while seen.map_or(since.elapsed() < BACK, |seen: Instant| seen.elapsed() < WORKS) {
            if let Ok(has_begun) = self.has_begun() {
                if has_begun {
                    return Ok(self.turn);
                }
                seen.get_or_insert_with(Instant::now);
            }
            // The Enter comes a moment after the rest.
            std::thread::sleep(Duration::from_millis(400));
            is_there = self.is_omp() && is_ours(self);
            if is_there {
                break;
            }
        }
        if seen.is_none() && !is_there {
            // The next message looks for it.
            self.note_left(&tail_of(text));
            return Err(err);
        }
        match self.stop.is_asked() {
            _ if is_there || is_ours(self) => {
                let said = self.take_back(text);
                let is_back = said.downcast_ref() == Some(&TAKEN_BACK);
                // The Enter may have been faster after all.
                std::thread::sleep(Duration::from_millis(300));
                if is_back && self.has_begun()? {
                    return Ok(self.turn);
                }
                Err(if is_back && self.stop.is_asked() { STOPPED.into() } else { said })
            }
            // One at work may have it for later.
            true if !self.worked => Err(STOPPED.into()),
            _ => Err(err),
        }
    }

    /// Whether the agent works on the message, or did. That is stopped if the user wants it.
    fn has_begun(&self) -> Result<bool> {
        let now = self.now()?;
        let works = now["status"]["state"] == "working";
        if self.worked || !works && turn_of(&now) <= self.turn {
            return Ok(false);
        }
        if works && self.stop.is_asked() {
            self.client.interrupt(self.address)?;
        }
        Ok(true)
    }

    fn now(&self) -> Result<Value> {
        let get = json!({ "terminal": self.address });
        self.client.call("terminal.get", get, Duration::from_secs(5))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(n: usize) -> String {
        (1..=n).map(|n| format!("line {n} 第{n}行")).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn omp_takes_every_piece_as_it_is_and_gets_all_of_it() {
        let paths = vec!["/tmp/a.png"; 200].join("\n");
        let long = "一行👩‍👩‍👧‍👦 ".repeat(9000);
        let texts = [
            lines(10), lines(11), lines(99), lines(100), lines(2001), "x".repeat(1000), "x".repeat(1001),
            long, paths.clone(), "\n".repeat(50) + "end", format!("{}\n{}", "字".repeat(5000), lines(40)),
        ];
        for text in texts {
            let all = pieces(&text);
            assert_eq!(all.concat(), text);
            assert!(all.iter().all(|piece| !piece.is_empty() && !folds(piece)), "{text}");
            assert_eq!(all.len() == 1, !folds(&text));
        }
        // omp makes attachments of a paste that is nothing but those.
        let all = pieces(&paths);
        assert!(all.iter().all(|p| p.lines().any(|line| !line.is_empty() && !(line.starts_with('/') && line.ends_with(".png")))));
        assert_eq!(pieces("a\r\nb\rc"), ["a\nb\nc"]);
    }

    /// It adds a space to what it folds.
    #[test]
    fn what_omp_would_run_begins_with_a_piece_it_folds() {
        let folded = |all: &[String]| {
            assert!(folds(&all[0]) && all[0].matches('\n').count() < 99, "{:?}", all[0]);
            assert!(all[1..].iter().all(|piece| !folds(piece)));
            format!("{} {}", all[0], all[1..].concat())
        };
        for text in [format!("!ls\n{}", lines(300)), format!("$ x = 1\n{}", lines(3000)), format!("  !{}", "a ".repeat(900))] {
            assert_eq!(folded(&pieces(&text)), text);
        }
        // Without one of its own a line gets a space at its end.
        let text = format!("![图](a.png)\n{}", vec!["没有空格"; 300].join("\n"));
        let all = folded(&pieces(&text));
        assert!(all.lines().map(str::trim_end).eq(text.lines()));
        assert_eq!(pieces("!ls -l"), ["!ls -l"]);
    }

    #[test]
    fn an_input_is_read_down_to_its_cursor() {
        // As the core paints omp 19.8.16. Right of the cursor is what it suggests.
        let paint = |rows: &str, cursor: &str| {
            Input::read(&format!("\x18\x1b[!p\x1b[H\x1b[2J a reply\x1b[0m\r\n{rows}\x1b[0m\x1b[{cursor}H\x1b[=5;1u")).unwrap().unwrap()
        };
        for (row, column) in [("╰─ ok", 4), ("❯ ", 3), (" ", 2), ("▐       ▌", 3), ("▎ ", 3)] {
            assert!(paint(row, &format!("2;{column}")).is_empty(), "{row}");
        }
        let ours = "先看这里\n> and **this**: 第 8 行";
        let band = paint("╰─ 先看这里\r\n   > and **this**: 第 8 行", "3;28");
        let framed = paint("│  先看这里         │\r\n╰─ > and **this**: 第 8 行       ─╯", "3;28");
        for input in [&band, &framed] {
            assert!(!input.is_empty() && input.ends_with(&tail_of(ours)) && input.ends_within(ours));
        }
        // Someone wrote on, or something else.
        assert!(!paint("╰─ > and **this**: 第 8 行 no", "2;31").ends_with(&tail_of(ours)));
        assert!(!paint("╰─ hello", "2;9").ends_with(&tail_of(ours)));
        assert!(paint("╰─ 📄 #1 ", "2;10").ends_with(&tail_of(ours)));
        assert!(Input::read("\x1b[H\x1b[2Jno cursor").is_none());
        // As in the dialogs of omp.
        assert!(Input::read("\x1b[?25l\x1b[H\x1b[2J╰───╯\x1b[1;1H").unwrap().is_none());
    }
}
