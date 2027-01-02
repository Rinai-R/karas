//! Notes on the page in the browser as a part of what is being written. The browser has them while
//! they are made; the draft of the composer has them all along, as pictures of the page.

use gpui::{Context, Entity, Focusable, Window};
use karas_core::review::review_drafts::{NotedPicture, numbers};

use super::KarasApp;
use crate::chat::header::ActiveSurface;
use crate::inspector::browser::BrowserPane;
use crate::inspector::page_notes::PageEvent;
use crate::picture::notes;

impl KarasApp {
    pub(super) fn hear_browser(
        &mut self,
        browser: &Entity<BrowserPane>,
        event: &PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PageEvent::Begin => {
                // One whose picture can't be read stays as it is.
                let of_pages = self.notes.here.iter().filter(|picture| picture.page.is_some());
                let pictures = of_pages.filter_map(|picture| {
                    let item = self.notes.items.get(&picture.id).cloned().or_else(|| notes::item_of(picture))?;
                    Some((picture.clone(), item))
                });
                let pictures: Vec<_> = pictures.collect();
                self.page_notes = pictures.iter().map(|(picture, _)| picture.clone()).collect();
                browser.update(cx, |browser, cx| browser.begin_noting(pictures, cx));
            }
            PageEvent::Marked => self.keep_page_marks(browser, cx),
            PageEvent::Done => {
                if self.shown_surface() == ActiveSurface::Terminal {
                    self.switch_surface(ActiveSurface::Chat, window, cx);
                }
                let composer = self.composer_input.read(cx).focus_handle(cx);
                window.focus(&composer, cx);
            }
        }
    }

    /// Puts the marks as they are now into the draft, in place of those that it had.
    fn keep_page_marks(&mut self, browser: &Entity<BrowserPane>, cx: &mut Context<Self>) {
        let noted = browser.read(cx).noted();
        let now: Vec<NotedPicture> = noted.iter().map(|(picture, _)| picture.clone()).collect();
        let before = std::mem::replace(&mut self.page_notes, now.clone());
        let is_ours = |picture: &NotedPicture, all: &[NotedPicture]| all.iter().any(|ours| ours.id == picture.id);
        let here = &mut self.notes.here;
        let at = here.iter().position(|picture| is_ours(picture, &before)).unwrap_or(here.len());
        here.retain(|picture| !is_ours(picture, &before));
        let at = at.min(here.len());
        here.splice(at..at, now.iter().cloned());

        let used = self.notes.follows.as_ref().map_or(0, |base| base.used);
        let marks = || here.iter().flat_map(|picture| picture.marks.iter().map(move |mark| (picture, mark)));
        let all = numbers(marks().map(|(_, mark)| mark.number).collect::<Vec<_>>(), used);
        let ours = marks().zip(all).filter(|((picture, _), _)| is_ours(picture, &now));
        let ours = ours.map(|(_, number)| number).collect();
        browser.update(cx, |browser, cx| browser.set_numbers(ours, cx));
        for (picture, item) in noted {
            if !self.notes.items.contains_key(&picture.id) {
                self.keep_copy(picture, item, cx);
            }
        }
        cx.notify();
    }

    /// Ends the notes on the page once they were sent, removed or changed elsewhere, or nobody sees
    /// it any more. They are in the draft as they are.
    pub(super) fn sync_page_notes(&mut self, browser: &Entity<BrowserPane>, is_shown: bool, cx: &mut Context<Self>) {
        let has_composer = self.active_pane().is_none_or(|pane| pane.has_agent());
        let desk = self.composer_key().filter(|_| has_composer);
        if browser.read(cx).desk() != desk.as_deref() {
            browser.update(cx, |browser, cx| browser.set_desk(desk, cx));
        }
        if !browser.read(cx).is_noting() {
            return;
        }
        let of_pages = |picture: &&NotedPicture| self.page_notes.iter().any(|ours| ours.id == picture.id);
        let is_same = self.notes.here.iter().filter(of_pages).eq(&self.page_notes);
        if !is_shown || !is_same {
            browser.update(cx, |browser, cx| browser.end_noting(cx));
        }
    }
}
