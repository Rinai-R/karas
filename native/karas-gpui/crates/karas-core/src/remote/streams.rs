//! Several requests at once over one connection between two devices, each in a stream of its own.
//!
//! A packet starts with what it is, its stream and how long the whole message is. Long messages are
//! cut into pieces, which follow each other directly.

use std::collections::HashSet;

use anyhow::{Result, bail, ensure};

use super::noise::Role;

const OPEN: u8 = 1;
const CLOSE: u8 = 2;
const TEXT: u8 = 3;
const BINARY: u8 = 4;
const HEADER: usize = 9;
const PIECE: usize = 12 * 1024 - HEADER;
const MAX_STREAMS: usize = 32;
/// The most bytes one message can have, to the host and from it.
const MAX_REQUEST: usize = 1024 * 1024;
const MAX_RESPONSE: usize = 8 * 1024 * 1024 + 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Opened(u32),
    Said(u32, Message),
    Closed(u32),
}

struct Partial {
    id: u32,
    kind: u8,
    len: usize,
    bytes: Vec<u8>,
}

/// Which streams there are, on one end. After an error the connection is of no use anymore.
pub struct Streams {
    role: Role,
    active: HashSet<u32>,
    last: u32,
    partial: Option<Partial>,
}

impl Streams {
    pub fn new(role: Role) -> Self {
        Self { role, active: HashSet::new(), last: 0, partial: None }
    }

    /// Opens a stream, which only the client does. Returns it and the packet that tells the host.
    pub fn open(&mut self) -> Result<(u32, Vec<u8>)> {
        ensure!(self.role == Role::Client, "the host opens no streams");
        let id = self.last.checked_add(1).filter(|_| self.active.len() < MAX_STREAMS);
        let Some(id) = id else { bail!("too many requests at once") };
        self.last = id;
        self.active.insert(id);
        Ok((id, packet(OPEN, id, 0, &[])))
    }

    /// The packets that carry a message. They have to be sent one right after the other.
    pub fn say(&self, id: u32, message: &Message) -> Result<Vec<Vec<u8>>> {
        ensure!(self.active.contains(&id), "the request is over");
        let (kind, bytes) = match message {
            Message::Text(text) => (TEXT, text.as_bytes()),
            Message::Binary(bytes) => (BINARY, bytes.as_slice()),
        };
        let most = if self.role == Role::Host { MAX_RESPONSE } else { MAX_REQUEST };
        ensure!(bytes.len() <= most, "a message of {} bytes is too large", bytes.len());
        if bytes.is_empty() {
            return Ok(vec![packet(kind, id, 0, &[])]);
        }
        Ok(bytes.chunks(PIECE).map(|piece| packet(kind, id, bytes.len(), piece)).collect())
    }

    /// Ends a stream. `None` if it is over already.
    pub fn close(&mut self, id: u32) -> Option<Vec<u8>> {
        self.active.remove(&id).then(|| packet(CLOSE, id, 0, &[]))
    }

    pub fn receive(&mut self, packet: &[u8]) -> Result<Option<Event>> {
        ensure!((HEADER..=HEADER + PIECE).contains(&packet.len()), "a packet has a wrong size");
        let (head, data) = packet.split_at(HEADER);
        let number = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().expect("4 bytes"));
        let (kind, id, len) = (head[0], number(1), number(5) as usize);
        ensure!(id != 0, "a packet belongs to no request");
        if let Some(partial) = &self.partial {
            let same = (partial.id, partial.kind, partial.len) == (id, kind, len);
            ensure!(same, "a message was interrupted by another");
        }
        match kind {
            OPEN | CLOSE => ensure!(len == 0 && data.is_empty(), "a packet says too much"),
            TEXT | BINARY => {}
            _ => bail!("a packet of an unknown kind"),
        }
        if kind == OPEN {
            let next = self.last.checked_add(1) == Some(id);
            ensure!(self.role == Role::Host && next, "a request came out of turn");
            ensure!(self.active.len() < MAX_STREAMS, "too many requests at once");
            self.last = id;
            self.active.insert(id);
            return Ok(Some(Event::Opened(id)));
        }
        ensure!(id <= self.last, "a request that was never made");
        if kind == CLOSE {
            return Ok(self.active.remove(&id).then_some(Event::Closed(id)));
        }
        let most = if self.role == Role::Host { MAX_REQUEST } else { MAX_RESPONSE };
        ensure!(len <= most, "a message is too large");
        // It was closed here while this was on its way.
        if !self.active.contains(&id) {
            self.partial = None;
            return Ok(None);
        }
        let mut partial = self.partial.take().unwrap_or(Partial { id, kind, len, bytes: Vec::new() });
        ensure!(data.len() == PIECE.min(len - partial.bytes.len()), "a piece has a wrong size");
        partial.bytes.extend_from_slice(data);
        if partial.bytes.len() < len {
            self.partial = Some(partial);
            return Ok(None);
        }
        let message = match kind {
            TEXT => Message::Text(String::from_utf8(partial.bytes)?),
            _ => Message::Binary(partial.bytes),
        };
        Ok(Some(Event::Said(id, message)))
    }
}

fn packet(kind: u8, id: u32, len: usize, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(HEADER + data.len());
    packet.push(kind);
    packet.extend_from_slice(&id.to_be_bytes());
    packet.extend_from_slice(&(len as u32).to_be_bytes());
    packet.extend_from_slice(data);
    packet
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Streams, Streams, u32) {
        let (mut client, mut host) = (Streams::new(Role::Client), Streams::new(Role::Host));
        let (id, open) = client.open().unwrap();
        assert_eq!(host.receive(&open).unwrap(), Some(Event::Opened(id)));
        (client, host, id)
    }

    #[test]
    fn messages_of_every_length_arrive_whole() {
        let (mut client, host, id) = pair();
        for len in [0, 1, PIECE - 1, PIECE, PIECE + 1, 3 * PIECE] {
            let said = Message::Text("a".repeat(len));
            let packets = host.say(id, &said).unwrap();
            assert_eq!(packets.len(), len.div_ceil(PIECE).max(1));
            let heard: Vec<_> = packets.iter().filter_map(|p| client.receive(p).unwrap()).collect();
            assert_eq!(heard, [Event::Said(id, said)]);
        }
        // Too much for a request, though not for an answer.
        let long = Message::Binary(vec![0; MAX_REQUEST + 1]);
        assert!(client.say(id, &long).is_err() && host.say(id, &long).is_ok());
    }

    #[test]
    fn the_rest_of_an_answer_nobody_waits_for_is_dropped() {
        let (mut client, mut host, id) = pair();
        let packets = host.say(id, &Message::Text("a".repeat(2 * PIECE))).unwrap();
        assert_eq!(client.receive(&packets[0]).unwrap(), None);
        let close = client.close(id).unwrap();
        assert_eq!(client.receive(&packets[1]).unwrap(), None);
        assert_eq!(host.receive(&close).unwrap(), Some(Event::Closed(id)));
        assert!(host.say(id, &Message::Text(String::new())).is_err() && host.close(id).is_none());
        let (next, open) = client.open().unwrap();
        assert_eq!((next, host.receive(&open).unwrap()), (id + 1, Some(Event::Opened(id + 1))));
    }

    #[test]
    fn packets_that_break_the_order_are_refused() {
        let refused = |bad: &[u8]| {
            let (_, mut host, _) = pair();
            host.receive(bad).is_err()
        };
        assert!(refused(&packet(OPEN, 1, 0, &[])) && refused(&packet(OPEN, 3, 0, &[])));
        assert!(refused(&packet(TEXT, 2, 1, b"a")) && refused(&packet(TEXT, 0, 1, b"a")));
        assert!(refused(&packet(TEXT, 1, 2, b"a")) && refused(&packet(TEXT, 1, 1, b"aa")));
        assert!(refused(&packet(CLOSE, 1, 1, b"a")) && refused(&packet(9, 1, 0, &[])));
        assert!(refused(&packet(TEXT, 1, MAX_REQUEST + 1, &[0; PIECE])) && refused(&[TEXT]));
        let (client, mut host, id) = pair();
        let packets = client.say(id, &Message::Text("a".repeat(2 * PIECE))).unwrap();
        host.receive(&packets[0]).unwrap();
        assert!(host.receive(&packet(TEXT, id, 1, b"a")).is_err());
    }
}
