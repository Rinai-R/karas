//! When code gets its colours. Reading a grammar takes about 10 ms for each kilobyte of TypeScript,
//! so only a little is coloured while a frame is drawn. The rest shows plain and gets its colours
//! from the background.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui::{IntoElement, SharedString, Styled, canvas};
use parking_lot::Mutex;

use crate::files_panel::Marks;
use crate::markdown::{highlight_code_syntect, highlight_code_syntect_cached};

/// Code longer than this is never coloured while a frame is drawn.
const AT_ONCE_BYTES: usize = 1024;
/// What colouring may take of the time in which frames are drawn: so much of every so long.
const SHARE: Duration = Duration::from_millis(8);
const EVERY: Duration = Duration::from_millis(100);
const THREADS: usize = 2;
const MAX_KEPT: usize = 512;

thread_local! {
    static SPENT: Cell<Option<(Instant, Duration)>> = const { Cell::new(None) };
}

/// Colours something, unless what was coloured just before took all the time there is for that.
pub fn at_once<T>(work: impl FnOnce() -> T) -> Option<T> {
    let now = Instant::now();
    let (since, spent) =
        SPENT.get().filter(|(since, _)| now - *since < EVERY).unwrap_or((now, Duration::ZERO));
    if spent >= SHARE {
        return None;
    }
    let done = work();
    SPENT.set(Some((since, spent + now.elapsed())));
    Some(done)
}

/// Has the next frame drawn, for colours that are on the way.
pub fn look_again() -> impl IntoElement {
    canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| {}).size_0()
}

struct Job {
    id: String,
    code: SharedString,
    lang: String,
    dark: bool,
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
    waiting: Vec<Job>,
    threads: usize,
    looks: usize,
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
    let mut is_asked = false;
    let mut marks = None;
    if let Some(kept) = pieces.kept.get_mut(id) {
        kept.seen = seen;
        is_asked = kept.is_asked;
        if kept.lang == lang && kept.dark == dark {
            if kept.code == *code {
                return (kept.marks.clone(), false);
            }
            marks = code.starts_with(&*kept.code).then(|| kept.marks.clone());
        }
    }
    if !is_asked && code.len() <= AT_ONCE_BYTES {
        let known = at_once(|| highlight_code_syntect_cached(code, lang, dark));
        if let Some(marks) = known {
            let (code, lang) = (code.clone(), lang.to_string());
            *pieces.place(id) = Kept { code, lang, dark, marks: marks.clone(), is_asked, seen };
            return (marks, false);
        }
    }
    if !is_asked {
        let place = pieces.place(id);
        (place.is_asked, place.seen) = (true, seen);
        let job = Job { id: id.to_string(), code: code.clone(), lang: lang.to_string(), dark };
        pieces.waiting.push(job);
        if pieces.threads < THREADS {
            pieces.threads += 1;
            std::thread::spawn(color_waiting);
        }
    }
    (marks.unwrap_or_default(), true)
}

fn color_waiting() {
    loop {
        let job = {
            let mut pieces = PIECES.lock();
            // What came into view last comes first.
            let Some(job) = pieces.waiting.pop() else {
                pieces.threads -= 1;
                return;
            };
            job
        };
        let marks = Arc::new(highlight_code_syntect(&job.code, &job.lang, job.dark));
        let Job { id, code, lang, dark } = job;
        let mut pieces = PIECES.lock();
        let seen = pieces.looks;
        *pieces.place(&id) = Kept { code, lang, dark, marks, is_asked: false, seen };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Colours it for as long as that takes, and tells what showed until then.
    fn wait(id: &str, code: &SharedString) -> (Arc<Marks>, Arc<Marks>) {
        let (first, unfinished) = colors_of(id, code, "ts", true);
        assert!(unfinished);
        let start = Instant::now();
        loop {
            let (marks, unfinished) = colors_of(id, code, "ts", true);
            if !unfinished {
                return (first, marks);
            }
            assert!(start.elapsed() < Duration::from_secs(60), "it never got its colours");
            std::thread::sleep(Duration::from_millis(5));
        }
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
        let (marks, unfinished) = colors_of("outgrows", &short, "ts", true);
        assert!(!unfinished && !marks.is_empty());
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

    #[test]
    fn only_so_much_is_coloured_at_once() {
        assert_eq!(at_once(|| std::thread::sleep(SHARE)), Some(()));
        assert_eq!(at_once(|| ()), None);
        std::thread::sleep(EVERY);
        assert_eq!(at_once(|| ()), Some(()));
    }
}
