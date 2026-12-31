//! What is being written: drafts, attachments, mentions, slash commands and dictation.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{Context, Entity, Focusable};
use karas_core::config::save_state;
use karas_core::i18n::tr;
use karas_core::message::is_media;
use karas_core::outbox::Attachment;

use super::topics::draft_key;
use super::{DRAFTS_FILE, KarasApp, MAX_ATTACHMENTS};
use crate::composer_extras::{ComposerDraft, extract_at_mention_query, matching_workspace_files};
use crate::dictation::{self, DictationEvent};
use crate::picture_viewer::PictureViewer;
use crate::picture_viewer::notes::{Desk, Notes};

fn to_png(picture: &[u8]) -> Option<Vec<u8>> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::load_from_memory(picture).ok()?.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// Dictating into the composer. The session is there once access has been granted.
pub(super) struct DictationRun {
    session: Option<dictation::Session>,
    _listen: gpui::Task<()>,
    /// Ends it when no last result comes after listening stopped.
    _give_up: Option<gpui::Task<()>>,
}

impl KarasApp {
    /// Puts what is being written away with the open session.
    pub(super) fn stash_draft(&mut self, cx: &mut Context<Self>) {
        self.dictation = None;
        if let Some(key) = self.composer_key() {
            let text = self.composer_input.read(cx).text().to_string();
            let attachments = std::mem::take(&mut self.attachments);
            self.composer_mem.save_draft(&key, text, attachments);
        }
    }

    /// Writes down what is written but not sent, if it changed. What waits in the queue is kept
    /// there.
    pub(super) fn persist_drafts(&mut self, cx: &mut Context<Self>) {
        self.reviews.persist();
        let mut drafts: HashMap<String, ComposerDraft> = self
            .composer_mem
            .drafts()
            .keys()
            .chain(self.queue_edits.keys())
            .cloned()
            .chain(self.composer_key())
            .map(|key| {
                let written = self.written(&key, cx);
                (key, written)
            })
            .collect();
        if let Some(id) = &self.topics.open {
            let draft = drafts.entry(draft_key(id)).or_default();
            draft.append(self.topics.input.read(cx).text(), &[]);
        }
        drafts.retain(|_, draft| !draft.is_empty());
        if drafts == self.saved_drafts {
            return;
        }
        match save_state(DRAFTS_FILE, &drafts) {
            Ok(()) => self.saved_drafts = drafts,
            // Logged where it is written, and tried again soon.
            Err(_) => {}
        }
    }

    pub(super) fn handle_pasted_image(&mut self, format: &str, bytes: &[u8], cx: &mut Context<Self>) {
        if bytes.is_empty() {
            return;
        }
        // Agents don't read the TIFF that some apps copy pictures as.
        let png = (!is_media(&format!("a.{format}"))).then(|| to_png(bytes)).flatten();
        let (ext, bytes) = png.as_deref().map_or((format, bytes), |png| ("png", png));
        let fname = format!("clipboard-{}.{ext}", &uuid::Uuid::new_v4().to_string()[..8]);
        let local_path = std::env::temp_dir().join(&fname);
        if std::fs::write(&local_path, bytes).is_err() {
            return;
        }
        let attach_path = if let (Some(c), Some(p)) = (self.herdr.clone(), self.active_pane().cloned())
            && let Ok(remote) = c.put_file(&p.address, &fname, bytes)
        {
            remote
        } else {
            local_path.to_string_lossy().to_string()
        };
        self.attachments.push(Attachment {
            name: fname,
            path: attach_path,
        });
        let attached = tr(self.lang, "Attached clipboard image", "已粘贴剪贴板图片");
        self.flash_banner(attached.to_string(), cx);
    }

    pub(super) fn handle_pasted_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        for local_path in paths {
            let name = local_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".to_string());
            let attach_path = if let (Some(c), Some(p)) = (self.herdr.clone(), self.active_pane().cloned())
                && let Ok(bytes) = std::fs::read(local_path)
                && let Ok(remote) = c.put_file(&p.address, &name, &bytes)
            {
                remote
            } else {
                local_path.to_string_lossy().to_string()
            };
            self.attachments.push(Attachment {
                name,
                path: attach_path,
            });
        }
        cx.notify();
    }

    /// Attaches these files, once they are on the machine of the open session.
    pub(super) fn attach_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.attach_files_for(self.composer_key(), paths, cx);
    }

    fn attach_files_for(&mut self, key: Option<String>, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let client = self.herdr.clone();
        let panes = &self.sessions.snapshot().panes;
        let pane = panes.iter().find(|p| Some(&p.id) == key.as_ref() && p.away.is_empty());
        let address = pane.map(|p| p.address.clone());
        let edited = key.as_ref().and_then(|key| self.queue_edits.get(key)).map(|edit| edit.id.clone());
        cx.spawn(async move |this, cx| {
            let upload = move |local: PathBuf| {
                let name = local
                    .file_name()
                    .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
                let remote = client.as_ref().zip(address.as_ref()).and_then(|(client, address)| {
                    let bytes = std::fs::read(&local).ok()?;
                    client.put_file(address, &name, &bytes).ok()
                });
                let path = remote.unwrap_or_else(|| local.to_string_lossy().into_owned());
                Attachment { name, path }
            };
            let uploaded: Vec<_> = cx
                .background_executor()
                .spawn(async move { paths.into_iter().take(MAX_ATTACHMENTS).map(upload).collect() })
                .await;
            let _ = this.update(cx, |app, cx| {
                let attachments = app.attachments_of(key.as_deref(), edited.as_deref());
                let room = MAX_ATTACHMENTS.saturating_sub(attachments.len());
                attachments.extend(uploaded.into_iter().take(room));
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts notes on a picture where that was opened, below what is written there, and closes the
    /// viewer. The user sends them.
    pub(super) fn put_notes(
        &mut self,
        viewer: &Entity<PictureViewer>,
        notes: &Notes,
        cx: &mut Context<Self>,
    ) {
        // Closed meanwhile, it is only still seen going. The marks stay with the picture.
        if self.viewer.as_ref() != Some(viewer) {
            return;
        }
        let desk = viewer.read(cx).desk.clone();
        let panes = &self.sessions.snapshot().panes;
        let is_there = |key: &String| panes.iter().any(|p| p.id == *key && p.ended.is_none());
        // Only the composer takes files.
        let (input, text) = match &desk {
            Desk::Composer(key) if *key == self.composer_key() => {
                (Some(self.composer_input.clone()), &notes.text)
            }
            // It has been left meanwhile, and finds them when it is opened again.
            Desk::Composer(Some(key)) if is_there(key) => (None, &notes.text),
            Desk::Side(main) if *main == self.active_pane_id && self.side_open => {
                (Some(self.side_input.clone()), &notes.with_path)
            }
            Desk::Topic(id) if self.topics.open.as_ref() == Some(id) => {
                (Some(self.topics.input.clone()), &notes.with_path)
            }
            _ => {
                let gone = tr(
                    self.lang,
                    "That conversation isn't open anymore. Copy still works.",
                    "那个会话已经不在了，仍可以复制。",
                );
                return viewer.update(cx, |viewer, cx| viewer.say(gone, cx));
            }
        };
        if let Desk::Composer(key) = &desk {
            let edited = key.as_ref().and_then(|key| self.queue_edits.get(key)).map(|edit| edit.id.clone());
            if self.attachments_of(key.as_deref(), edited.as_deref()).len() >= MAX_ATTACHMENTS {
                let full = tr(
                    self.lang,
                    "The message can't take another file. Copy still works.",
                    "消息里放不下更多文件了，仍可以复制。",
                );
                return viewer.update(cx, |viewer, cx| viewer.say(full, cx));
            }
        }
        if let Some(input) = input {
            let mut draft = ComposerDraft::default();
            draft.append(input.read(cx).text().trim_end(), &[]);
            draft.append(text, &[]);
            self.focus_before_viewer = Some(input.read(cx).focus_handle(cx));
            input.update(cx, |input, cx| input.set_text(draft.text, cx));
        } else if let Desk::Composer(Some(key)) = &desk {
            let mut draft = self.composer_mem.take_draft(key);
            draft.append(text, &[]);
            self.composer_mem.save_draft(key, draft.text, draft.attachments);
        }
        if let Desk::Composer(key) = desk {
            self.attach_files_for(key, vec![notes.picture.clone()], cx);
        }
        viewer.update(cx, |viewer, cx| viewer.forget(cx));
        self.viewer = None;
        cx.notify();
    }

    pub(super) fn active_file_mentions(&self, input: &str) -> Vec<String> {
        let Some((_, query)) = extract_at_mention_query(input) else {
            return Vec::new();
        };
        let folder = match self.active_pane() {
            Some(pane) => pane.local_folder().map(str::to_string),
            None => Some(self.start_folder()),
        };
        folder.map(|cwd| matching_workspace_files(&cwd, query, 8)).unwrap_or_default()
    }

    pub(super) fn insert_file_mention(&mut self, rel_path: &str, cx: &mut Context<Self>) {
        let cur = self.composer_input.read(cx).text().to_string();
        let next = if let Some((at_idx, _)) = extract_at_mention_query(&cur) {
            format!("{}@{rel_path} ", &cur[..at_idx])
        } else {
            format!("{cur}@{rel_path} ")
        };
        self.composer_input.update(cx, |inp, cx| inp.set_text(next, cx));
        self.file_mention_idx = 0;
        cx.notify();
    }

    /// Dictates into the composer after what it already says.
    pub(super) fn start_dictation(&mut self, cx: &mut Context<Self>) {
        if self.dictation.is_some() {
            return;
        }
        let (events, heard) = std::sync::mpsc::channel();
        dictation::request_access(events.clone());
        let mut before = self.composer_input.read(cx).text().to_string();
        if before.ends_with(|c: char| c.is_ascii() && !c.is_whitespace()) {
            before.push(' ');
        }
        let listen = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let going = this.update(cx, |app, cx| {
                    while let Ok(event) = heard.try_recv() {
                        let failed = match event {
                            DictationEvent::Allowed => {
                                let begun =
                                    dictation::Session::begin(&app.cfg.voice.language, events.clone());
                                match (begun, &mut app.dictation) {
                                    (Ok(session), Some(run)) => {
                                        run.session = Some(session);
                                        continue;
                                    }
                                    (Ok(_), None) => return false,
                                    (Err(err), _) => Some(err),
                                }
                            }
                            DictationEvent::Heard(text) => {
                                let text = format!("{before}{text}");
                                app.composer_input.update(cx, |i, cx| i.set_text(text, cx));
                                continue;
                            }
                            DictationEvent::Done => None,
                            DictationEvent::Failed(err) => Some(err),
                        };
                        if let Some(err) = failed {
                            app.flash_error(err.message(app.lang), cx);
                        }
                        app.dictation = None;
                        cx.notify();
                        return false;
                    }
                    true
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        });
        self.dictation = Some(DictationRun { session: None, _listen: listen, _give_up: None });
        cx.notify();
    }

    pub(super) fn stop_dictation(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.dictation else {
            return;
        };
        cx.notify();
        let Some(session) = &mut run.session else {
            // Let go before it could listen, e.g. to answer the permission question.
            self.dictation = None;
            return;
        };
        session.finish();
        run._give_up = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |app, cx| {
                app.dictation = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn send_slash_command(&mut self, cmd: String, cx: &mut Context<Self>) {
        if !self.is_awake(cx) {
            return;
        }
        let Some(pane) = self.active_pane().cloned() else {
            return;
        };
        let Some(client) = self.herdr.clone() else {
            return;
        };
        let addr = pane.address.clone();
        let toast = cmd.clone();
        self.status_banner = Some(format!("→ {toast}"));
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { client.send_text(&addr, &cmd) })
                .await;
            cx.background_executor()
                .timer(Duration::from_secs(2))
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Err(err) = res {
                    let failed = tr(app.lang, "Command failed", "命令执行失败");
                    app.show_error(failed, &err, cx);
                } else if app.status_banner.as_deref() == Some(&format!("→ {toast}")) {
                    app.status_banner = None;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
