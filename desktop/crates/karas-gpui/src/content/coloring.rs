//! When code gets its colours. That takes 10 ms for each kilobyte of TypeScript, and a quarter of
//! a second the first time, so it is only done in the background. A frame waits a little for what
//! is short, and shows plain what isn't done by then.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, mpsc};
use std::time::{Duration, Instant};

use gpui::{IntoElement, SharedString, Styled, canvas};
use parking_lot::Mutex;

use crate::content::markdown::{highlight_code_syntect, highlight_code_syntect_cached};
use crate::inspector::files_panel::Marks;

/// Code longer than this is not waited for.
pub const SHORT_BYTES: usize = 1024;
/// How long frames wait for colours: so much of every so long.
const SHARE: Duration = Duration::from_millis(8);
const EVERY: Duration = Duration::from_millis(100);
/// For what is short, and as many again for what is long.
const THREADS: usize = 2;
const MAX_KEPT: usize = 512;

type Work = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Pool {
    waiting: Vec<Work>,
    threads: usize,
}

static SHORT: LazyLock<Mutex<Pool>> = LazyLock::new(Default::default);
static LONG: LazyLock<Mutex<Pool>> = LazyLock::new(Default::default);

thread_local! {
    static WAITED: Cell<Option<(Instant, Duration)>> = const { Cell::new(None) };
}

/// Colours something in the background. If it is short this waits for it, as long as there is time
/// for that while frames are drawn.
pub fn aside(is_short: bool, work: impl FnOnce() + Send + 'static) {
    let (done, end) = mpsc::channel();
    let work = move || {
        work();
        let _ = done.send(());
    };
    let pool: &'static Mutex<Pool> = if is_short { &SHORT } else { &LONG };
    let mut waiting = pool.lock();
    waiting.waiting.push(Box::new(work));
    if waiting.threads < THREADS {
        waiting.threads += 1;
        std::thread::spawn(|| work_off(pool));
    }
    drop(waiting);
    if !is_short {
        return;
    }
    let now = Instant::now();
    let (since, waited) =
        WAITED.get().filter(|(since, _)| now - *since < EVERY).unwrap_or((now, Duration::ZERO));
    if let Some(left) = SHARE.checked_sub(waited).filter(|left| !left.is_zero()) {
        let _ = end.recv_timeout(left);
        WAITED.set(Some((since, waited + now.elapsed())));
    }
}

fn work_off(pool: &Mutex<Pool>) {
    loop {
        let work = {
            let mut pool = pool.lock();
            // What came into view last comes first.
            let Some(work) = pool.waiting.pop() else {
                pool.threads -= 1;
                return;
            };
            work
        };
        work();
    }
}

/// Has the next frame drawn, for colours that are on the way.
pub fn look_again() -> impl IntoElement {
    canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| {}).size_0()
}

/// What a piece of code on screen looked like when it was last coloured.
#[derive(Default)]
struct Kept {
    code: SharedString,
    lang: String,
    dark: bool,
    marks: Arc<Marks>,
    is_asked: bool,
    /// Which look it was last seen at.
    seen: usize,
}

#[derive(Default)]
struct Pieces {
    kept: HashMap<String, Kept>,
    looks: usize,
}

impl Kept {
    /// Its colours, if they are for this.
    fn colors(&self, code: &SharedString, lang: &str, dark: bool) -> Option<Arc<Marks>> {
        let is_it = self.dark == dark && self.lang == lang && self.code == *code;
        is_it.then(|| self.marks.clone())
    }
}

impl Pieces {
    /// Where to keep a piece. What is on screen was looked at just now and stays.
    fn place(&mut self, id: &str) -> &mut Kept {
        if self.kept.len() >= MAX_KEPT && !self.kept.contains_key(id) {
            let since = self.looks.saturating_sub(MAX_KEPT / 2);
            self.kept.retain(|_, kept| kept.is_asked || kept.seen > since);
        }
        self.kept.entry(id.to_string()).or_default()
    }
}

static PIECES: LazyLock<Mutex<Pieces>> = LazyLock::new(Default::default);

/// The colours of the code that is shown as `id`, and whether more are on the way. While an answer
/// is written, what was there already keeps its own.
pub fn colors_of(id: &str, code: &SharedString, lang: &str, dark: bool) -> (Arc<Marks>, bool) {
    let mut pieces = PIECES.lock();
    pieces.looks += 1;
    let seen = pieces.looks;
    let place = pieces.place(id);
    place.seen = seen;
    if let Some(marks) = place.colors(code, lang, dark) {
        return (marks, false);
    }
    let was_asked = std::mem::replace(&mut place.is_asked, true);
    let begins = place.lang == lang && place.dark == dark && code.starts_with(&*place.code);
    let marks = if begins { place.marks.clone() } else { Default::default() };
    drop(pieces);
    if was_asked {
        return (marks, true);
    }
    let is_short = code.len() <= SHORT_BYTES;
    let job = (id.to_string(), code.clone(), lang.to_string());
    aside(is_short, move || {
        let (id, code, lang) = job;
        let marks = if is_short {
            highlight_code_syntect_cached(&code, &lang, dark)
        } else {
            Arc::new(highlight_code_syntect(&code, &lang, dark))
        };
        let mut pieces = PIECES.lock();
        let seen = pieces.looks;
        *pieces.place(&id) = Kept { code, lang, dark, marks, is_asked: false, seen };
    });
    match PIECES.lock().place(id).colors(code, lang, dark) {
        Some(marks) => (marks, false),
        None => (marks, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(id: &str, code: &SharedString) -> Arc<Marks> {
        let start = Instant::now();
        loop {
            let (marks, unfinished) = colors_of(id, code, "ts", true);
            if !unfinished {
                return marks;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "it never got its colours");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// What shows of long code at first, and in the end.
    fn wait(id: &str, code: &SharedString) -> (Arc<Marks>, Arc<Marks>) {
        let (first, unfinished) = colors_of(id, code, "ts", true);
        assert!(unfinished);
        (first, settled(id, code))
    }

    #[test]
    fn long_code_gets_its_colours_later_and_keeps_them_while_it_grows() {
        let code = SharedString::from("export const a: string = 'b'\n".repeat(60));
        let (first, marks) = wait("grows", &code);
        assert!(first.is_empty() && !marks.is_empty());
        let longer = SharedString::from(format!("{code}export const c = 1\n"));
        let (first, all) = wait("grows", &longer);
        assert_eq!(first, marks);
        assert!(all.len() > marks.len());
    }

    #[test]
    fn code_that_outgrows_what_is_coloured_at_once_keeps_its_colours() {
        let short = SharedString::from("export const a: string = 'b'\n".repeat(30));
        let marks = settled("outgrows", &short);
        assert!(!marks.is_empty());
        let (first, _) = wait("outgrows", &SharedString::from(short.repeat(2)));
        assert_eq!(first, marks);
    }

    #[test]
    fn what_is_on_screen_keeps_its_colours_however_much_goes_by() {
        let code = SharedString::from("export const d: string = 'b'\n".repeat(60));
        let (_, marks) = wait("stays", &code);
        for n in 0..MAX_KEPT * 2 {
            PIECES.lock().place(&format!("goes-by-{n}"));
            assert_eq!(colors_of("stays", &code, "ts", true), (marks.clone(), false));
        }
        assert!(PIECES.lock().kept.len() <= MAX_KEPT);
    }

    /// The first use of a grammar takes a quarter of a second, however short the code is.
    #[test]
    fn a_frame_waits_only_so_long_for_colours() {
        let (done, end) = mpsc::channel();
        let start = Instant::now();
        for _ in 0..THREADS {
            let done = done.clone();
            aside(true, move || {
                std::thread::sleep(Duration::from_secs(2));
                done.send(()).unwrap();
            });
        }
        assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
        end.recv_timeout(Duration::from_secs(20)).expect("it is done all the same");
    }
}
