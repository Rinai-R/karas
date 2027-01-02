//! Which of the messages that were sent a conversation has. The window and the phones show the others
//! at its end until it has them.

use std::time::{Duration, Instant};

use chrono::DateTime;

use crate::herdr::HerdrPane;
use crate::review::Review;
use crate::sessions::outbox::asks;
use crate::transcript::{ChatItem, ChatItemKind, SentBy};

/// How a message went to its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Went {
    /// What the conversation shows of it.
    pub shown: String,
    /// When it set out, in ms. The conversation has it from later on.
    pub from_ms: i64,
    pub arrived: Instant,
    /// The turn the session was in.
    pub turn: u64,
}

impl Went {
    /// One that sets out now, in this turn.
    pub fn now(shown: String, turn: u64) -> Self {
        Self { shown, from_ms: chrono::Utc::now().timestamp_millis(), arrived: Instant::now(), turn }
    }
}

/// How long a message is shown that was sent but isn't in the conversation, if its agent isn't at work
/// or it is a command. Some never get there.
const SHOWN_FOR: Duration = Duration::from_secs(20);
/// By how many ms the clock of another machine may be behind.
const CLOCKS_APART: i64 = 60_000;

/// Finds the messages that were sent in the conversation, so that each is shown all the time, and once.
/// It goes by when they were sent, as a phone may have come only since, and may have little of it.
#[derive(Default)]
pub struct Arrivals {
    /// The messages of the user in what was read last, and when each was told, in ms.
    read: Vec<(i64, String)>,
    /// When what was read last begins, unless that is the whole conversation.
    since: Option<i64>,
}

impl Arrivals {
    /// Takes what was read: the items from number `start` on.
    pub fn read(&mut self, start: usize, items: &[ChatItem]) {
        let at = |item: &ChatItem| Some(DateTime::parse_from_rfc3339(&item.time).ok()?.timestamp_millis());
        let user = |item: &ChatItem| match &item.kind {
            ChatItemKind::User { text, sender: None, .. } => Some((at(item)?, text.clone())),
            ChatItemKind::User { sender: Some(SentBy::Trigger(event)), .. } => Some((at(item)?, event.message())),
            _ => None,
        };
        self.read = items.iter().filter_map(user).collect();
        self.since = items.first().filter(|_| start > 0).and_then(at);
    }

    /// Which of the messages that were sent to `pane`, in the order they went, the conversation is still
    /// to get. They are shown until then.
    pub fn to_come(&self, sent: &[&Went], pane: &HerdrPane) -> Vec<bool> {
        // One from before what was read is further up, or nowhere. So is one from a turn long over.
        let may_be = |went: &Went| {
            self.since.is_none_or(|since| went.from_ms >= since) && pane.turns <= went.turn + 1
        };
        let all: Vec<_> = (0..sent.len()).filter(|n| may_be(sent[*n])).collect();
        // The conversation has a review without its tag.
        let words = |went: &Went| {
            let told = Review::told(&went.shown, |around| around.trim().to_string());
            told.map_or_else(|| went.shown.clone(), |(_, text)| text)
        };
        let words: Vec<_> = all.iter().map(|n| (sent[*n], words(sent[*n]))).collect();
        let there = self.there(&words, if pane.machine().is_some() { CLOCKS_APART } else { 0 });
        let is_busy = pane.is_working() || asks(pane);
        let mut to_come = vec![false; sent.len()];
        for ((n, (went, words)), is_there) in all.into_iter().zip(&words).zip(there) {
            let is_new = went.arrived.elapsed() < SHOWN_FOR;
            to_come[n] = !is_there && (is_new || is_busy && !is_command(words));
        }
        to_come
    }

    /// Which of them are there. `clocks_apart`: by how much the clock of the session may be behind.
    fn there(&self, sent: &[(&Went, String)], clocks_apart: i64) -> Vec<bool> {
        let mut whose = vec![None; self.read.len()];
        for (n, (went, shown)) in sent.iter().enumerate() {
            let is_it = |(at, text): &(i64, String)| {
                at + clocks_apart >= went.from_ms && text.split_whitespace().eq(shown.split_whitespace())
            };
            if let Some(at) = (0..whose.len()).find(|at| whose[*at].is_none() && is_it(&self.read[*at])) {
                whose[at] = Some(n);
            }
        }
        // Some are told in other words, such as a command. An agent takes them in turn, so what nobody
        // else sent is such a one, and those before one that is there are as well.
        for (n, (went, _)) in sent.iter().enumerate() {
            if !whose.iter().flatten().any(|of| *of >= n)
                && let Some(at) = (0..whose.len()).find(|at| whose[*at].is_none() && self.read[*at].0 >= went.from_ms)
            {
                whose[at] = Some(n);
            }
        }
        (0..sent.len()).map(|n| whose.iter().flatten().any(|of| *of >= n)).collect()
    }
}

/// An agent does these itself, and its conversation may never have them.
fn is_command(text: &str) -> bool {
    let name = text.split_whitespace().next().and_then(|first| first.strip_prefix('/'));
    text.starts_with('!') || name.is_some_and(|name| !name.contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sent_message_is_shown_until_the_conversation_has_it() {
        let user = |at: i64, text: &str| ChatItem {
            id: String::new(),
            time: DateTime::from_timestamp_millis(at).unwrap().to_rfc3339(),
            kind: ChatItemKind::User { text: text.into(), images: vec![], sender: None, review: None },
        };
        let sent = |from_ms: i64, text: &str| {
            Went { shown: text.into(), from_ms, arrived: Instant::now(), turn: 3 }
        };
        let old = |went: Went| Went { arrived: went.arrived - SHOWN_FOR, ..went };
        let pane = |status: &str, turns: u64| HerdrPane {
            address: "t1".into(),
            status: status.into(),
            turns,
            ..Default::default()
        };
        let works = pane("working", 3);
        let shown = |pane: &HerdrPane, sent: &[Went], read: &[ChatItem]| {
            let mut arrivals = Arrivals::default();
            arrivals.read(0, read);
            let to_come = arrivals.to_come(&sent.iter().collect::<Vec<_>>(), pane);
            let waits = sent.iter().zip(to_come).filter(|(_, to_come)| *to_come);
            waits.map(|(went, _)| went.shown.clone()).collect::<Vec<_>>()
        };
        let nothing: [&str; 0] = [];

        // Of two with the same words each has its own, and what was said before is neither.
        let two = [old(sent(10, "go on")), old(sent(12, "go on"))];
        assert_eq!(shown(&works, &two, &[user(5, "go on")]), ["go on", "go on"]);
        assert_eq!(shown(&works, &two, &[user(5, "go on"), user(15, "go  on\n")]), ["go on"]);
        assert_eq!(shown(&works, &two, &[user(15, "go on"), user(15, "go on")]), nothing);
        // In other words, one each, and not for one that was sent after it.
        let two = [old(sent(10, "look at this")), old(sent(20, "and this"))];
        assert_eq!(shown(&works, &two, &[user(15, "[Image #1] look at this")]), ["and this"]);
        assert_eq!(shown(&works, &two, &[user(25, "[Image #1] look at this")]), ["and this"]);
        assert_eq!(shown(&works, &two, &[user(25, "and this")]), nothing);
        // What never gets there is gone in a while, and doesn't come back with the next turn.
        let lost = [old(sent(10, "lost"))];
        assert_eq!(shown(&works, &lost, &[]), ["lost"]);
        assert_eq!(shown(&pane("blocked", 3), &lost, &[]), ["lost"]);
        assert_eq!(shown(&pane("idle", 4), &lost, &[]), nothing);
        assert_eq!(shown(&pane("working", 5), &lost, &[]), nothing);
        assert_eq!(shown(&pane("idle", 4), &[sent(10, "lost")], &[]), ["lost"]);
        // Nor does a command stay as long as the agent works. A path is none.
        assert_eq!(shown(&works, &[sent(10, "/compact now")], &[]), ["/compact now"]);
        let words = [old(sent(10, "/compact now")), old(sent(11, "/tmp/a.txt is wrong"))];
        assert_eq!(shown(&works, &words, &[]), ["/tmp/a.txt is wrong"]);
        // The clock of another machine may be behind.
        let far = HerdrPane { address: "box/t1".into(), ..works };
        assert_eq!(shown(&far, &[old(sent(50_000, "go on"))], &[user(1_000, "go on")]), nothing);
    }
}
