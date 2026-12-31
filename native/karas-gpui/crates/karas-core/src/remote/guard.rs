//! What a page on the phone may ask a server on this computer.
//!
//! Every request is read before it goes on, so that a server behind an open port can't be used as a
//! way to somewhere else: it has to be HTTP with a path, for this computer by name, and from the web
//! view the page was opened in.

use httparse::{EMPTY_HEADER, Header, Request, Status};

/// The most bytes a request may have before its body.
const LONGEST_HEAD: usize = 64 * 1024;
const MOST_HEADERS: usize = 100;
/// The most bytes that say how long a piece of a body is.
const LONGEST_SIZE: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refused {
    /// It doesn't come from the page, but from another app on the phone.
    Stranger,
    NotAllowed,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Head {
    pub method: String,
    /// Starts with a slash.
    pub path: String,
    pub range: Option<String>,
    /// All of it as the server gets it.
    pub bytes: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Piece {
    Head(Head),
    Body(Vec<u8>),
}

enum State {
    Head,
    Body(u64),
    /// How long the next piece of a body is, or the lines after the last one.
    Size,
    Data(u64),
    Trailer,
    /// It wants to go on with something else than HTTP, and the server has to agree first.
    Asked,
    Through,
}

/// Reads what comes over one connection.
pub(super) struct Guard {
    /// What the web view says at the end of its `User-Agent`.
    sign: String,
    state: State,
    /// What isn't complete yet.
    held: Vec<u8>,
    first: bool,
}

impl Guard {
    pub fn new(secret: &str) -> Self {
        Self { sign: format!(" Karas/{secret}"), state: State::Head, held: Vec::new(), first: true }
    }

    /// What of `bytes`, and of those before them, may go on.
    pub fn take(&mut self, bytes: &[u8]) -> Result<Vec<Piece>, Refused> {
        self.held.extend_from_slice(bytes);
        let mut pieces = Vec::new();
        while !self.held.is_empty() {
            let len = match self.state {
                State::Head => {
                    let Some((head, len)) = self.head()? else { break };
                    self.first = false;
                    pieces.push(Piece::Head(head));
                    self.held.drain(..len);
                    continue;
                }
                State::Body(left) => {
                    let len = self.held.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                    let left = left - len as u64;
                    self.state = if left == 0 { State::Head } else { State::Body(left) };
                    len
                }
                State::Data(left) => {
                    let len = self.held.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                    let left = left - len as u64;
                    self.state = if left == 0 { State::Size } else { State::Data(left) };
                    len
                }
                State::Size | State::Trailer => {
                    let Some(end) = self.held.windows(2).position(|two| two == b"\r\n") else {
                        if self.held.len() > LONGEST_SIZE {
                            return Err(Refused::NotAllowed);
                        }
                        break;
                    };
                    let line = &self.held[..end];
                    self.state = match self.state {
                        State::Trailer if line.is_empty() => State::Head,
                        State::Trailer => State::Trailer,
                        _ => match size_of(line).ok_or(Refused::NotAllowed)? {
                            0 => State::Trailer,
                            // With the line break after it.
                            size => State::Data(size + 2),
                        },
                    };
                    end + 2
                }
                State::Asked => {
                    if self.held.len() > LONGEST_HEAD {
                        return Err(Refused::NotAllowed);
                    }
                    break;
                }
                State::Through => self.held.len(),
            };
            pieces.push(Piece::Body(self.held.drain(..len).collect()));
        }
        Ok(pieces)
    }

    /// Whether nothing goes on until the server has agreed to `agree`.
    pub fn asks(&self) -> bool {
        matches!(self.state, State::Asked)
    }

    pub fn agree(&mut self) {
        self.state = State::Through;
    }

    /// The request that is there, and how long it is.
    fn head(&mut self) -> Result<Option<(Head, usize)>, Refused> {
        let mut headers = [EMPTY_HEADER; MOST_HEADERS];
        let mut request = Request::new(&mut headers);
        let len = match request.parse(&self.held) {
            Ok(Status::Complete(len)) if len <= LONGEST_HEAD => len,
            Ok(Status::Partial) if self.held.len() <= LONGEST_HEAD => return Ok(None),
            _ => return Err(Refused::NotAllowed),
        };
        let agent = one(request.headers, "user-agent")?.unwrap_or_default();
        let Some(at) = agent.find(&self.sign) else { return Err(Refused::Stranger) };
        // From the start of all of it. The server needn't know.
        let at = agent.as_ptr() as usize - self.held.as_ptr() as usize + at;

        let path = request.path.unwrap_or_default();
        let host = one(request.headers, "host")?.unwrap_or_default();
        if !path.starts_with('/') || !is_this_computer(host) {
            return Err(Refused::NotAllowed);
        }
        let length = one(request.headers, "content-length")?;
        let coding = one(request.headers, "transfer-encoding")?;
        let upgrades = request.headers.iter().any(|h| h.name.eq_ignore_ascii_case("upgrade"));
        self.state = match (length, coding) {
            // Only then the server's next words are the answer to it.
            (None, None) if upgrades && self.first => State::Asked,
            _ if upgrades => return Err(Refused::NotAllowed),
            (None, None) => State::Head,
            (Some(length), None) if length.bytes().all(|b| b.is_ascii_digit()) => {
                match length.parse().map_err(|_| Refused::NotAllowed)? {
                    0 => State::Head,
                    length => State::Body(length),
                }
            }
            (None, Some(coding)) if coding.eq_ignore_ascii_case("chunked") => State::Size,
            _ => return Err(Refused::NotAllowed),
        };
        let mut bytes = self.held[..at].to_vec();
        bytes.extend_from_slice(&self.held[at + self.sign.len()..len]);
        let head = Head {
            method: request.method.unwrap_or_default().to_string(),
            path: path.to_string(),
            range: one(request.headers, "range")?.map(str::to_string),
            bytes,
        };
        Ok(Some((head, len)))
    }
}

/// The value of a header that may be there once. Of two, one server believes the first and another
/// the last.
fn one<'a>(headers: &[Header<'a>], name: &str) -> Result<Option<&'a str>, Refused> {
    let mut found = headers.iter().filter(|header| header.name.eq_ignore_ascii_case(name));
    let value = found.next().map(|header| std::str::from_utf8(header.value));
    if found.next().is_some() {
        return Err(Refused::NotAllowed);
    }
    value.transpose().map(|value| value.map(str::trim)).map_err(|_| Refused::NotAllowed)
}

/// Any other name only leads here because someone lets it, to have a page of theirs read this one.
fn is_this_computer(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "localhost" | "127.0.0.1" | "[::1]") || name.ends_with(".localhost")
}

fn size_of(line: &[u8]) -> Option<u64> {
    let digits = line.split(|&byte| byte == b';').next()?.trim_ascii();
    let plain = !digits.is_empty() && digits.len() <= 15 && digits.iter().all(u8::is_ascii_hexdigit);
    plain.then(|| u64::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGENT: &str = "User-Agent: Web Karas/s3cret\r\n";

    fn takes(text: &str) -> Result<Vec<Piece>, Refused> {
        Guard::new("s3cret").take(text.as_bytes())
    }

    fn body(text: &str) -> Piece {
        Piece::Body(text.into())
    }

    #[test]
    fn only_the_page_asks_and_the_server_does_not_learn_how_it_is_known() {
        let ask = |agent: &str| takes(&format!("GET /a?b HTTP/1.1\r\nHost: localhost:5173\r\n{agent}\r\n"));
        for stranger in ["", "User-Agent: Web\r\n", "User-Agent: Web Karas/other\r\n", "X: Karas/s3cret\r\n"] {
            assert_eq!(ask(stranger), Err(Refused::Stranger), "{stranger}");
        }
        let pieces = ask(AGENT).unwrap();
        let [Piece::Head(head)] = &pieces[..] else { panic!("{pieces:?}") };
        assert_eq!((head.method.as_str(), head.path.as_str()), ("GET", "/a?b"));
        let sent = String::from_utf8(head.bytes.clone()).unwrap();
        assert_eq!(sent, "GET /a?b HTTP/1.1\r\nHost: localhost:5173\r\nUser-Agent: Web\r\n\r\n");
    }

    #[test]
    fn nothing_is_asked_of_another_host() {
        let ask = |line: &str, host: &str| takes(&format!("{line} HTTP/1.1\r\nHost: {host}\r\n{AGENT}\r\n"));
        for host in ["localhost", "LOCALHOST:80", "app.localhost:3000", "127.0.0.1:5173", "[::1]:5173"] {
            assert!(ask("GET /", host).is_ok(), "{host}");
        }
        for host in ["example.com", "192.168.1.1", "localhost.example.com", "127.0.0.1.nip.io:80", "", "0.0.0.0"] {
            assert_eq!(ask("GET /", host), Err(Refused::NotAllowed), "{host}");
        }
        // As a proxy is asked.
        for line in ["GET http://192.168.1.1/", "CONNECT 192.168.1.1:443", "GET http://localhost/", "OPTIONS *"] {
            assert_eq!(ask(line, "localhost"), Err(Refused::NotAllowed), "{line}");
        }
        assert_eq!(takes("\x05\x01\x00"), Err(Refused::NotAllowed), "SOCKS");
        let two = format!("GET / HTTP/1.1\r\nHost: localhost\r\nHost: example.com\r\n{AGENT}\r\n");
        assert_eq!(takes(&two), Err(Refused::NotAllowed));
    }

    #[test]
    fn no_request_hides_behind_the_body_of_another() {
        let head = |more: &str| format!("POST /a HTTP/1.1\r\nHost: localhost\r\n{AGENT}{more}\r\n\r\n");
        let hidden = &format!("CONNECT 192.168.1.1:443 HTTP/1.1\r\nHost: localhost\r\n{AGENT}\r\n");
        for (framing, sent) in [
            ("Content-Length: 5", "hello"),
            ("Transfer-Encoding: chunked", "5;x=y\r\nhello\r\n0\r\nTrailer: a\r\n\r\n"),
        ] {
            let whole = head(framing) + sent;
            assert!(takes(&whole).is_ok(), "{framing}");
            assert_eq!(takes(&(whole.clone() + hidden)), Err(Refused::NotAllowed), "{framing}");
            // The same however it is cut.
            let mut guard = Guard::new("s3cret");
            let mut bodies = Vec::new();
            for byte in (whole + &head("Content-Length: 0")).bytes() {
                for piece in guard.take(&[byte]).unwrap() {
                    match piece {
                        Piece::Head(head) => assert_eq!(head.path, "/a"),
                        Piece::Body(bytes) => bodies.extend(bytes),
                    }
                }
            }
            assert_eq!(String::from_utf8(bodies).unwrap(), sent);
        }
        for odd in [
            "Content-Length: 5\r\nTransfer-Encoding: chunked",
            "Content-Length: 5\r\nContent-Length: 6",
            "Content-Length: +5",
            "Transfer-Encoding: gzip, chunked",
        ] {
            assert_eq!(takes(&head(odd)), Err(Refused::NotAllowed), "{odd}");
        }
        assert_eq!(takes(&(head("Transfer-Encoding: chunked") + "zz\r\n")), Err(Refused::NotAllowed));
    }

    #[test]
    fn something_else_than_http_only_follows_once_the_server_agrees() {
        let upgrade = format!("GET /ws HTTP/1.1\r\nHost: localhost\r\n{AGENT}Upgrade: websocket\r\n\r\n");
        let mut guard = Guard::new("s3cret");
        let early = guard.take(format!("{upgrade}CONNECT").as_bytes()).unwrap();
        assert!(matches!(&early[..], [Piece::Head(_)]) && guard.asks());
        assert_eq!(guard.take(b" x").unwrap(), []);
        guard.agree();
        assert_eq!(guard.take(b"!").unwrap(), [body("CONNECT x!")]);
        // After another request, the server's next words may be the answer to that one.
        let plain = format!("GET / HTTP/1.1\r\nHost: localhost\r\n{AGENT}\r\n");
        assert_eq!(takes(&(plain + &upgrade)), Err(Refused::NotAllowed));
    }
}
