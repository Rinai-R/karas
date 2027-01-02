//! Pages of this computer on a phone: what a server on one of its ports says, or the HTML files of a
//! session.
//!
//! A page is one request of the phone, over which its web view's connections go. It is there as long
//! as the page is open. The phone only ever names a port or a file, never a host, and each thing the
//! page asks is looked at first, see `guard.rs`.
//!
//! A message of either end is what it does (a byte), its connection (4 bytes) and what belongs to
//! it. Connections are numbered by the phone. What a server says is compressed: the phone takes in
//! what is encrypted much slower than any server sends it.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail, ensure};
use flate2::{Compress, Compression, FlushCompress};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::{Semaphore, oneshot};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::timeout;

use super::guard::{Guard, Head, Piece, Refused};
use super::link::Request;
use super::streams::Message;
use crate::agents::openui::{percent_decode, resolve_image_path};
use crate::platform::listeners;
use crate::system::i18n::Trouble;

const OPEN: u8 = 1;
const DATA: u8 = 2;
/// Of a connection. From here it says why, as in `Over`.
const CLOSE: u8 = 3;
/// How many bytes were taken in, so that as many more may follow. Of connection 0 it is about all
/// of them, and says that they arrived, not that anyone read them.
const READ: u8 = 4;
const HEADER: usize = 5;
/// So that a message is one packet, between which others get through.
const ROOM: usize = 12 * 1024 - 9 - HEADER;
/// The most bytes on their way to one connection, and to the whole page. What a conversation has to
/// say waits behind no more than that.
const WINDOW: usize = 128 * 1024;
const PAGE_WINDOW: usize = 256 * 1024;
const MOST_CONNECTIONS: usize = 64;
const CONNECT_LIMIT: Duration = Duration::from_secs(2);
const PIECE: usize = 32 * 1024;

const NOTHING_LISTENS: Trouble =
    Trouble("nothing is listening on this port of the computer", "电脑上没有程序在监听这个端口");
const OURS: Trouble =
    Trouble("this port is Karas's own and can't be opened", "这是 Karas 自己的端口，不能打开");
const GONE: Trouble = Trouble("this file isn't there", "没有这个文件，可能已经被删掉或改名");
const NO_PAGE: Trouble = Trouble("only HTML files can be opened", "只能打开 HTML 文件");
const OUTSIDE: Trouble = Trouble(
    "this file isn't in the session's folder, and the phone only gets what is in there",
    "这个文件不在会话的文件夹里，手机只能打开文件夹里的内容",
);
const HIDDEN: Trouble =
    Trouble("this file is in a hidden folder, which the phone doesn't get", "这个文件在隐藏文件夹里，手机不能打开");
const TOO_WIDE: Trouble = Trouble(
    "this file is right in the home folder. In a folder of its own it can be opened",
    "这个文件直接放在个人文件夹里，放进单独的文件夹后才能打开",
);

/// What a page is of.
pub(super) enum Target {
    Port(u16),
    Files(Files),
}

impl Target {
    /// A port someone listens on, unless it is Karas's own.
    pub async fn port(port: u16) -> Result<Self> {
        let all = tokio::task::spawn_blocking(listeners).await??;
        ensure!(!all.iter().any(|l| l.port == port && l.is_ours()), OURS);
        ensure!(connect(port).await.is_some(), NOTHING_LISTENS);
        Ok(Self::Port(port))
    }
}

/// A folder a page may have files of.
pub(super) struct Files {
    root: PathBuf,
    /// Where the page itself is. A build has its files named as if this were the root.
    start: PathBuf,
}

impl Files {
    /// For the page `file`, as an agent in `folder` calls it. Also gives the path to ask for.
    pub fn open(folder: &str, file: &str) -> Result<(Self, String)> {
        Self::open_for(folder, file, crate::platform::home_dir().as_deref())
    }

    fn open_for(folder: &str, file: &str, home: Option<&Path>) -> Result<(Self, String)> {
        let named = resolve_image_path(file, folder).ok_or(GONE)?;
        let real = |path: &Path| std::fs::canonicalize(path).map_err(|_| GONE);
        let mut root = real(Path::new(folder))?;
        let page = real(&named)?;
        ensure!(page.starts_with(&root), OUTSIDE);
        ensure!(!is_hidden(page.strip_prefix(&root)?), HIDDEN);
        let html = page.extension().is_some_and(|ext| {
            ["html", "htm", "xhtml"].iter().any(|known| ext.eq_ignore_ascii_case(known))
        });
        ensure!(page.is_file() && html, NO_PAGE);
        let start = page.parent().unwrap_or(&root).to_path_buf();
        // Such a session's folder would give a page everything the user has.
        let home = home.and_then(|home| std::fs::canonicalize(home).ok());
        if home.as_ref().is_some_and(|home| home.starts_with(&root)) {
            root.clone_from(&start);
            ensure!(!home.is_some_and(|home| home.starts_with(&root)), TOO_WIDE);
        }
        let path = page.strip_prefix(&root)?.components().map(|part| match part {
            Component::Normal(name) => encode(&name.to_string_lossy()),
            _ => String::new(),
        });
        let path = format!("/{}", path.collect::<Vec<_>>().join("/"));
        Ok((Self { root, start }, path))
    }

    /// The file a page asks for by `path`, with links followed.
    fn find(&self, path: &str) -> Option<PathBuf> {
        let path = percent_decode(path.split(['?', '#']).next()?);
        let path = Path::new(path.trim_start_matches('/'));
        if is_hidden(path) {
            return None;
        }
        [&self.root, &self.start].into_iter().find_map(|from| {
            let mut file = std::fs::canonicalize(from.join(path)).ok()?;
            if file.is_dir() {
                file = std::fs::canonicalize(file.join("index.html")).ok()?;
            }
            let within = file.strip_prefix(&self.root).is_ok_and(|rest| !is_hidden(rest));
            (within && file.is_file()).then_some(file)
        })
    }
}

/// Whether some part of it starts with a dot, as `..` does, too.
fn is_hidden(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str().as_encoded_bytes().starts_with(b"."))
}

fn encode(name: &str) -> String {
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Why a connection is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Over {
    Done = 0,
    NothingListens = 1,
    Refused = 2,
}

enum Tell {
    Say(Vec<u8>),
    Over(u32, Over),
}

struct Open {
    said: UnboundedSender<Vec<u8>>,
    window: Arc<Semaphore>,
    task: AbortHandle,
}

/// Carries the connections of a page until the phone closes it. `secret` tells the page's web view
/// from other apps on the phone, which can connect there as well.
pub(super) async fn serve(request: &mut Request, target: Target, secret: &str) -> Result<()> {
    let target = Arc::new(target);
    let page = Arc::new(Semaphore::new(PAGE_WINDOW));
    let (tell, mut told) = unbounded_channel();
    let mut open: HashMap<u32, Open> = HashMap::new();
    // They end with this.
    let mut tasks = JoinSet::new();
    loop {
        let message = tokio::select! {
            message = request.next() => match message {
                Some(Message::Binary(message)) => message,
                Some(Message::Text(_)) => bail!("a page says bytes"),
                None => return Ok(()),
            },
            Some(tell) = told.recv() => {
                let message = match tell {
                    Tell::Say(message) => message,
                    Tell::Over(id, why) => {
                        // Not if the phone closed it.
                        if open.remove(&id).is_none() {
                            continue;
                        }
                        message(CLOSE, id, &[why as u8])
                    }
                };
                request.say_bytes(&message);
                continue;
            }
            Some(_) = tasks.join_next() => continue,
        };
        ensure!(message.len() >= HEADER, "a message without a connection");
        let (head, data) = message.split_at(HEADER);
        let id = u32::from_be_bytes(head[1..].try_into()?);
        match head[0] {
            OPEN if open.len() >= MOST_CONNECTIONS => {
                request.say_bytes(&self::message(CLOSE, id, &[Over::Refused as u8]));
            }
            OPEN => {
                let (says, said) = unbounded_channel();
                let window = Arc::new(Semaphore::new(WINDOW));
                let out = Out {
                    id,
                    tell: tell.clone(),
                    page: page.clone(),
                    window: window.clone(),
                    // Without the header of zlib: raw, as every platform reads it.
                    deflate: Compress::new(Compression::fast(), false),
                };
                let (target, guard) = (target.clone(), Guard::new(secret));
                let task = tasks.spawn(async move { carry(&target, guard, said, out).await });
                open.insert(id, Open { said: says, window, task });
            }
            DATA => {
                if let Some(open) = open.get(&id) {
                    let _ = open.said.send(data.to_vec());
                }
            }
            CLOSE => {
                if let Some(open) = open.remove(&id) {
                    open.task.abort();
                }
            }
            READ => {
                let read = u32::from_be_bytes(data.try_into()?) as usize;
                let of = if id == 0 { Some((&page, PAGE_WINDOW)) } else { open.get(&id).map(|o| (&o.window, WINDOW)) };
                if let Some((window, most)) = of {
                    ensure!(read <= most - window.available_permits().min(most), "more was read than was said");
                    window.add_permits(read);
                }
            }
            _ => bail!("a message of an unknown kind"),
        }
    }
}

fn message(kind: u8, id: u32, data: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(HEADER + data.len());
    message.push(kind);
    message.extend_from_slice(&id.to_be_bytes());
    message.extend_from_slice(data);
    message
}

/// What is told of one connection.
struct Out {
    id: u32,
    tell: UnboundedSender<Tell>,
    page: Arc<Semaphore>,
    window: Arc<Semaphore>,
    deflate: Compress,
}

impl Out {
    /// Sends bytes, compressed, once there is room for them.
    async fn data(&mut self, mut bytes: &[u8]) -> Result<()> {
        loop {
            let mut message = Vec::with_capacity(HEADER + ROOM);
            message.push(DATA);
            message.extend_from_slice(&self.id.to_be_bytes());
            let before = self.deflate.total_in();
            self.deflate.compress_vec(bytes, &mut message, FlushCompress::Sync)?;
            bytes = &bytes[(self.deflate.total_in() - before) as usize..];
            let full = message.len() == message.capacity();
            let len = (message.len() - HEADER) as u32;
            if len > 0 {
                // First its own, or one that nobody reads would keep the others waiting.
                self.window.acquire_many(len).await?.forget();
                self.page.acquire_many(len).await?.forget();
                self.tell.send(Tell::Say(message))?;
            }
            if bytes.is_empty() && !full {
                return Ok(());
            }
        }
    }

    fn read(tell: &UnboundedSender<Tell>, id: u32, len: usize) {
        let _ = tell.send(Tell::Say(message(READ, id, &(len as u32).to_be_bytes())));
    }
}

async fn carry(target: &Target, guard: Guard, said: UnboundedReceiver<Vec<u8>>, mut out: Out) {
    let (id, tell) = (out.id, out.tell.clone());
    let done = match target {
        Target::Port(port) => to_port(*port, guard, said, &mut out).await,
        Target::Files(files) => to_files(files, guard, said, &mut out).await,
    };
    let why = done.unwrap_or_else(|refused| {
        log::info!("a request of a page went nowhere: {refused:?}");
        Over::Refused
    });
    // Nobody listens once the page is closed.
    let _ = tell.send(Tell::Over(id, why));
}

/// The server on a port of this computer, and of no other.
async fn connect(port: u16) -> Option<TcpStream> {
    for ip in [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)] {
        // A port that is taken but not listened on doesn't answer at all.
        if let Ok(Ok(stream)) = timeout(CONNECT_LIMIT, TcpStream::connect((ip, port))).await {
            // Without this it is only slower.
            let _ = stream.set_nodelay(true);
            return Some(stream);
        }
    }
    None
}

async fn to_port(
    port: u16,
    mut guard: Guard,
    mut said: UnboundedReceiver<Vec<u8>>,
    out: &mut Out,
) -> Result<Over, Refused> {
    let (id, tell) = (out.id, out.tell.clone());
    // The server hears of nobody who may not ask it anything.
    let mut read = 0;
    let mut pieces = Vec::new();
    while pieces.is_empty() {
        let Some(bytes) = said.recv().await else { return Ok(Over::Done) };
        read += bytes.len();
        pieces = guard.take(&bytes)?;
    }
    let Some(server) = connect(port).await else { return Ok(Over::NothingListens) };
    let (mut from, mut to) = server.into_split();
    let (agrees, agreed) = oneshot::channel();

    let up = async move {
        let mut agreed = Some(agreed);
        loop {
            for piece in pieces {
                let bytes = match piece {
                    Piece::Head(head) => head.bytes,
                    Piece::Body(bytes) => bytes,
                };
                if to.write_all(&bytes).await.is_err() {
                    // What it still has to say comes first.
                    std::future::pending::<()>().await;
                }
            }
            Out::read(&tell, id, read);
            if guard.asks() {
                let agreed = agreed.take().ok_or(Refused::NotAllowed)?;
                if !agreed.await.unwrap_or(false) {
                    // It said no, and nothing else may follow here.
                    std::future::pending::<()>().await;
                }
                guard.agree();
            }
            let Some(bytes) = said.recv().await else { return Ok(Over::Done) };
            read = bytes.len();
            pieces = guard.take(&bytes)?;
        }
    };
    let down = async {
        let mut agrees = Some(agrees);
        let mut buffer = vec![0; PIECE];
        loop {
            let len = match from.read(&mut buffer).await {
                Ok(0) | Err(_) => return Ok(Over::Done),
                Ok(len) => len,
            };
            if let Some(agrees) = agrees.take() {
                let _ = agrees.send(buffer[..len].starts_with(b"HTTP/1.1 101"));
            }
            if out.data(&buffer[..len]).await.is_err() {
                return Ok(Over::Done);
            }
        }
    };
    tokio::select! {
        over = up => over,
        over = down => over,
    }
}

async fn to_files(
    files: &Files,
    mut guard: Guard,
    mut said: UnboundedReceiver<Vec<u8>>,
    out: &mut Out,
) -> Result<Over, Refused> {
    while let Some(bytes) = said.recv().await {
        let pieces = guard.take(&bytes)?;
        Out::read(&out.tell, out.id, bytes.len());
        for piece in pieces {
            // Nothing here takes the body of a request.
            if let Piece::Head(head) = piece
                && !matches!(answer(files, &head, out).await, Ok(true))
            {
                return Ok(Over::Done);
            }
        }
    }
    Ok(Over::Done)
}

/// Answers with a file. False if nothing more may follow it.
async fn answer(files: &Files, head: &Head, out: &mut Out) -> Result<bool> {
    let refuse = |status: &str| {
        format!("HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: 0\r\nCache-Control: no-store\r\n\r\n")
    };
    if head.method != "GET" && head.method != "HEAD" {
        out.data(refuse("405 Method Not Allowed").as_bytes()).await?;
        return Ok(true);
    }
    let opened = files.find(&head.path).and_then(|path| {
        let file = File::open(&path).ok()?;
        let len = file.metadata().ok()?.len();
        Some((path, file, len))
    });
    let Some((path, mut file, len)) = opened else {
        out.data(refuse("404 Not Found").as_bytes()).await?;
        return Ok(true);
    };
    let part = head.range.as_deref().and_then(|range| part_of(range, len));
    let (start, end) = part.unwrap_or((0, len));
    let mut about = match part {
        Some(_) => format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{len}\r\n", end - 1),
        None => "HTTP/1.1 200 OK\r\n".to_string(),
    };
    about += &format!(
        "Content-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\r\n",
        kind_of(&path),
        end - start,
    );
    out.data(about.as_bytes()).await?;
    if head.method == "HEAD" {
        return Ok(true);
    }
    file.seek(SeekFrom::Start(start))?;
    let mut left = end - start;
    let mut buffer = vec![0; PIECE];
    while left > 0 {
        let most = buffer.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let read = file.read(&mut buffer[..most])?;
        if read == 0 {
            // It got shorter meanwhile, and the page waits for the rest.
            return Ok(false);
        }
        out.data(&buffer[..read]).await?;
        left -= read as u64;
    }
    Ok(true)
}

/// From where to where a range goes, the end not included. `None` for one that isn't understood or
/// isn't there, for which all of the file is as good an answer.
fn part_of(range: &str, len: u64) -> Option<(u64, u64)> {
    let (start, end) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (start, end) = match (start.trim(), end.trim()) {
        ("", last) => (len.saturating_sub(last.parse().ok()?), len),
        (start, "") => (start.parse().ok()?, len),
        (start, end) => (start.parse().ok()?, end.parse::<u64>().ok()?.saturating_add(1).min(len)),
    };
    (start < end).then_some((start, end))
}

fn kind_of(path: &Path) -> &'static str {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "xhtml" => "application/xhtml+xml",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        "xml" => "application/xml",
        "txt" | "md" | "csv" | "log" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::super::link::Waiting;
    use super::*;
    use crate::testing::{Folder, link};
    use flate2::{Decompress, FlushDecompress};
    use tokio::net::{TcpListener, TcpSocket};
    use tokio::time::{Instant, sleep};

    const SECRET: &str = "s3cret";

    fn get(path: &str, more: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nUser-Agent: Web Karas/{SECRET}\r\n{more}\r\n")
    }

    /// A phone with a page open. It says that it read something only when it is told to.
    struct Phone {
        waiting: Waiting,
        inflate: HashMap<u32, Decompress>,
        said: HashMap<u32, String>,
        over: HashMap<u32, u8>,
        /// How many bytes came, before they are inflated.
        came: HashMap<u32, usize>,
    }

    impl Phone {
        fn opens(target: Target) -> Self {
            let (mut request, waiting) = Request::alone();
            tokio::spawn(async move { serve(&mut request, target, SECRET).await });
            Self {
                waiting,
                inflate: HashMap::new(),
                said: HashMap::new(),
                over: HashMap::new(),
                came: HashMap::new(),
            }
        }

        fn say(&self, kind: u8, id: u32, data: &[u8]) {
            self.waiting.say(Message::Binary(message(kind, id, data)));
        }

        fn asks(&self, id: u32, text: &str) {
            self.say(OPEN, id, &[]);
            self.say(DATA, id, text.as_bytes());
        }

        fn hear(&mut self) {
            for heard in self.waiting.heard() {
                let Message::Binary(heard) = heard else { panic!("{heard:?}") };
                let (kind, id) = (heard[0], u32::from_be_bytes(heard[1..HEADER].try_into().unwrap()));
                let data = &heard[HEADER..];
                match kind {
                    DATA => {
                        *self.came.entry(id).or_default() += data.len();
                        let inflate = self.inflate.entry(id).or_insert_with(|| Decompress::new(false));
                        let mut bytes = Vec::with_capacity(8 * 1024 * 1024);
                        inflate.decompress_vec(data, &mut bytes, FlushDecompress::Sync).unwrap();
                        self.said.entry(id).or_default().push_str(&String::from_utf8_lossy(&bytes));
                    }
                    CLOSE => drop(self.over.insert(id, data[0])),
                    READ => {}
                    _ => panic!("an unknown kind"),
                }
            }
        }

        async fn until(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
            let since = Instant::now();
            while !is(self) {
                assert!(since.elapsed() < Duration::from_secs(5), "{what}: {:?} {:?}", self.said, self.over);
                sleep(Duration::from_millis(5)).await;
                self.hear();
            }
        }

        async fn answer(&mut self, id: u32, text: &str) -> String {
            self.asks(id, text);
            self.until(text, |phone| phone.over.contains_key(&id) || phone.said.contains_key(&id)).await;
            self.said.get(&id).cloned().unwrap_or_default()
        }
    }

    async fn server() -> (TcpListener, u16) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    }

    /// A port that is taken, but not listened on.
    fn silent() -> (TcpSocket, u16) {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let port = socket.local_addr().unwrap().port();
        (socket, port)
    }

    async fn hears(stream: &mut TcpStream) -> String {
        let mut buffer = vec![0; 4096];
        let len = stream.read(&mut buffer).await.unwrap();
        String::from_utf8_lossy(&buffer[..len]).into_owned()
    }

    #[tokio::test]
    async fn a_page_talks_with_the_port_it_was_opened_for() {
        let (listener, port) = server().await;
        let mut phone = Phone::opens(Target::Port(port));
        phone.asks(1, &get("/ws", "Upgrade: websocket\r\n"));
        let (mut stream, _) = listener.accept().await.unwrap();
        assert!(!hears(&mut stream).await.contains(SECRET), "the server needn't know");
        phone.say(DATA, 1, b"early");
        stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n").await.unwrap();
        phone.until("101", |phone| phone.said.contains_key(&1)).await;
        assert_eq!(hears(&mut stream).await, "early");
        // Live reload says little, and at once.
        stream.write_all(b"reload").await.unwrap();
        phone.until("live", |phone| phone.said[&1].ends_with("reload")).await;
        drop(stream);
        phone.until("the end", |phone| phone.over.get(&1) == Some(&(Over::Done as u8))).await;
    }

    #[tokio::test]
    async fn a_page_hears_that_nothing_listens_anymore() {
        let (_held, silent) = silent();
        // Nothing listens on 9, here as little as anywhere.
        for port in [9, silent] {
            let mut phone = Phone::opens(Target::Port(port));
            phone.asks(1, &get("/", ""));
            phone.until("why", |phone| phone.over.get(&1) == Some(&(Over::NothingListens as u8))).await;
        }
    }

    #[tokio::test]
    async fn who_may_not_ask_does_not_reach_the_server() {
        let (listener, port) = server().await;
        let mut phone = Phone::opens(Target::Port(port));
        let bad = [
            "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n".to_string(),
            get("http://192.168.1.1/", ""),
            get("/", "").replace("localhost", "evil.example"),
            "CONNECT 192.168.1.1:22 HTTP/1.1\r\n\r\n".to_string(),
        ];
        for (id, text) in (1..).zip(&bad) {
            assert_eq!(phone.answer(id, text).await, "");
            assert_eq!(phone.over[&id], Over::Refused as u8, "{text}");
        }
        // A server that says no to an upgrade gets nothing more.
        phone.asks(9, &get("/", "Upgrade: x\r\n"));
        let (mut stream, _) = listener.accept().await.unwrap();
        hears(&mut stream).await;
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await.unwrap();
        phone.say(DATA, 9, b"CONNECT 192.168.1.1:22 HTTP/1.1\r\n\r\n");
        let mut more = [0; 1];
        assert!(timeout(Duration::from_millis(200), stream.read(&mut more)).await.is_err());
    }

    #[tokio::test]
    async fn no_more_is_sent_than_the_phone_takes_in() {
        let (listener, port) = server().await;
        let mut phone = Phone::opens(Target::Port(port));
        // It can't be made any shorter.
        let noise: Vec<u8> = (0..40_000).flat_map(|_| *uuid::Uuid::new_v4().as_bytes()).collect();
        for id in 1..=3 {
            phone.asks(id, &get("/", ""));
            let (mut stream, _) = listener.accept().await.unwrap();
            let noise = noise.clone();
            tokio::spawn(async move {
                // Else the connection ends with an error, and Windows drops what was sent.
                hears(&mut stream).await;
                stream.write_all(&noise).await
            });
        }
        let total = |phone: &Phone| phone.came.values().sum::<usize>();
        let came = |phone: &Phone, id| phone.came.get(&id).copied().unwrap_or(0);
        phone.until("a window full", |phone| total(phone) > PAGE_WINDOW - ROOM).await;
        sleep(Duration::from_millis(200)).await;
        phone.hear();
        assert!(total(&phone) <= PAGE_WINDOW && came(&phone, 1) <= WINDOW, "{:?}", phone.came);
        // Two that nobody reads don't keep the third waiting.
        let before = came(&phone, 3);
        phone.say(READ, 0, &(total(&phone) as u32).to_be_bytes());
        phone.until("the third", |phone| came(phone, 3) > before).await;
        assert!(came(&phone, 1) <= WINDOW && came(&phone, 2) <= WINDOW);
    }

    #[tokio::test]
    async fn what_a_page_opened_ends_with_it() {
        let (listener, port) = server().await;
        let phone = Phone::opens(Target::Port(port));
        phone.asks(1, &get("/", ""));
        let (mut stream, _) = listener.accept().await.unwrap();
        hears(&mut stream).await;
        drop(phone);
        let over = timeout(Duration::from_secs(5), hears(&mut stream)).await;
        assert_eq!(over.unwrap(), "");
    }

    #[test]
    fn a_page_has_only_what_is_in_its_folder() {
        let folder = Folder::new();
        let root = folder.join("project");
        for path in ["project/docs/img", "project/.git", "project/dist/assets", "beside"] {
            std::fs::create_dir_all(folder.join(path)).unwrap();
        }
        for file in [
            "project/docs/my page.html", "project/docs/img/a.png", "project/.env", "project/.git/page.html",
            "project/dist/index.html", "project/dist/assets/a.js", "project/notes.txt", "beside/secret.html",
        ] {
            std::fs::write(folder.join(file), file).unwrap();
        }
        link(folder.join("beside"), root.join("docs/out"));
        link(root.join(".git"), root.join("docs/git"));
        link(root.join("notes.txt"), root.join(".notes"));
        let at = root.to_str().unwrap();
        let open = |file: &str| Files::open_for(at, file, None);
        let why = |file: &str| *open(file).err().expect(file).downcast_ref::<Trouble>().unwrap();

        let (files, path) = open("docs/my page.html").unwrap();
        assert_eq!(path, "/docs/my%20page.html");
        assert_eq!(files.find(&path).unwrap(), std::fs::canonicalize(root.join("docs/my page.html")).unwrap());
        assert!(files.find("/docs/img/a.png?v=1").is_some() && files.find("/notes.txt").is_some());
        for path in [
            "/.env", "/%2eenv", "/.notes", "/docs/../notes.txt", "/.git/page.html", "/docs/../.env", "/docs/%2e%2e/%2e%2e/beside/secret.html",
            "/../beside/secret.html", "/docs/out/secret.html", "/docs/git/page.html", "/docs", "/docs/", "/none",
            "//etc/passwd", "/docs/img/a.png/..",
        ] {
            assert_eq!(files.find(path), None, "{path}");
        }
        // A build calls its own files as if nothing were above it.
        let (built, path) = open(&format!("{at}/dist/index.html")).unwrap();
        assert_eq!(path, "/dist/index.html");
        assert!(built.find("/assets/a.js").is_some() && built.find("/dist/").is_some());

        assert_eq!(why("../beside/secret.html"), OUTSIDE);
        assert_eq!(why("docs/out/secret.html"), OUTSIDE);
        assert_eq!((why(".git/page.html"), why("docs/git/page.html")), (HIDDEN, HIDDEN));
        assert_eq!((why("notes.txt"), why("gone.html")), (NO_PAGE, GONE));

        // A session in the home folder doesn't give all of it.
        let (narrow, path) = Files::open_for(at, "dist/index.html", Some(&root)).unwrap();
        assert_eq!(path, "/index.html");
        assert!(narrow.find("/assets/a.js").is_some() && narrow.find("/notes.txt").is_none());
        std::fs::write(root.join("a.html"), "").unwrap();
        let bare = Files::open_for(at, "a.html", Some(&root)).err().unwrap();
        assert_eq!(bare.downcast_ref(), Some(&TOO_WIDE));
    }

    #[tokio::test]
    async fn files_are_served_whole_and_in_parts() {
        let folder = Folder::new();
        std::fs::write(folder.join("a.html"), "0123456789").unwrap();
        let (files, path) = Files::open_for(folder.to_str().unwrap(), "a.html", None).unwrap();
        let mut phone = Phone::opens(Target::Files(files));
        phone.answer(1, &get(&path, "")).await;
        phone.until("all of it", |phone| phone.said[&1].ends_with("\r\n\r\n0123456789")).await;
        assert!(phone.said[&1].starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/html"));
        // Over the same connection.
        for (range, answer) in [("2-4", "234"), ("7-", "789"), ("-2", "89"), ("8-99", "89")] {
            phone.said.clear();
            phone.say(DATA, 1, get(&path, &format!("Range: bytes={range}\r\n")).as_bytes());
            phone.until(range, |p| p.said.get(&1).is_some_and(|s| s.ends_with(&format!("\r\n\r\n{answer}")))).await;
            assert!(phone.said[&1].starts_with("HTTP/1.1 206"), "{range}");
        }
        assert!(phone.answer(2, &get("/none", "")).await.starts_with("HTTP/1.1 404"));
        assert!(phone.answer(3, &get(&path, "").replace("GET", "PUT")).await.starts_with("HTTP/1.1 405"));
    }

    #[tokio::test]
    async fn karas_own_ports_stay_closed() {
        let (_listener, port) = server().await;
        let ours = Target::port(port).await.err().unwrap();
        assert_eq!(ours.downcast_ref(), Some(&OURS));
        let free = Target::port(9).await.err().unwrap();
        assert_eq!(free.downcast_ref(), Some(&NOTHING_LISTENS));
    }
}
