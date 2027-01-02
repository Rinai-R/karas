//! Voice dictation with macOS's own speech recognition.
//!
//! [`request_access`] asks for the two permissions, then [`Session::begin`] listens until
//! [`Session::finish`] or until it is dropped. Both report through a [`DictationEvent`] channel.

use std::sync::mpsc::Sender;

use karas_core::system::i18n::{Lang, tr};

/// Whether there is any here. It goes through the speech recognition of macOS.
pub const IS_THERE: bool = cfg!(target_os = "macos");

#[derive(Debug)]
pub enum DictationEvent {
    /// Speech recognition and the microphone may be used.
    Allowed,
    /// Everything heard so far.
    Heard(String),
    /// Nothing more will come.
    Done,
    Failed(DictationError),
}

#[derive(Debug)]
pub enum DictationError {
    NotPackaged,
    SpeechDenied,
    MicrophoneDenied,
    NoMicrophone,
    Unavailable,
    System(String),
}

impl DictationError {
    pub fn message(&self, lang: Lang) -> String {
        match self {
            Self::NotPackaged => tr(
                lang,
                "Dictation needs the packaged Karas.app",
                "语音听写需要使用打包后的 Karas.app",
            ),
            Self::SpeechDenied => tr(
                lang,
                "Allow Karas under System Settings › Privacy › Speech Recognition",
                "请在 系统设置 › 隐私与安全性 › 语音识别 中允许 Karas",
            ),
            Self::MicrophoneDenied => tr(
                lang,
                "Allow Karas under System Settings › Privacy › Microphone",
                "请在 系统设置 › 隐私与安全性 › 麦克风 中允许 Karas",
            ),
            Self::NoMicrophone => tr(lang, "No microphone found", "没有找到麦克风"),
            Self::Unavailable => tr(
                lang,
                "Speech recognition isn't available for this language right now",
                "当前无法识别这种语言",
            ),
            Self::System(text) => return text.clone(),
        }
        .to_string()
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::AnyThread;
    use objc2::rc::Retained;
    use objc2::runtime::Bool;
    use objc2_avf_audio::{AVAudioApplication, AVAudioEngine, AVAudioPCMBuffer, AVAudioTime};
    use objc2_foundation::{NSBundle, NSError, NSLocale, NSString};
    use objc2_speech::{
        SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
        SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
    };

    use super::{DictationError, DictationEvent, Sender};

    /// macOS ends a process that asks without having said why in its Info.plist.
    fn declares_usage() -> bool {
        let bundle = NSBundle::mainBundle();
        ["NSSpeechRecognitionUsageDescription", "NSMicrophoneUsageDescription"]
            .iter()
            .all(|key| bundle.objectForInfoDictionaryKey(&NSString::from_str(key)).is_some())
    }

    pub fn request_access(events: Sender<DictationEvent>) {
        if !declares_usage() {
            let _ = events.send(DictationEvent::Failed(DictationError::NotPackaged));
            return;
        }
        let on_speech = RcBlock::new(move |status: SFSpeechRecognizerAuthorizationStatus| {
            if status != SFSpeechRecognizerAuthorizationStatus::Authorized {
                let _ = events.send(DictationEvent::Failed(DictationError::SpeechDenied));
                return;
            }
            let events = events.clone();
            let on_microphone = RcBlock::new(move |granted: Bool| {
                let _ = events.send(if granted.as_bool() {
                    DictationEvent::Allowed
                } else {
                    DictationEvent::Failed(DictationError::MicrophoneDenied)
                });
            });
            // SAFETY: The block only sends on a channel, which any thread may do.
            unsafe {
                AVAudioApplication::requestRecordPermissionWithCompletionHandler(&on_microphone);
            }
        });
        // SAFETY: As above.
        unsafe { SFSpeechRecognizer::requestAuthorization(&on_speech) };
    }

    pub struct Session {
        engine: Retained<AVAudioEngine>,
        request: Retained<SFSpeechAudioBufferRecognitionRequest>,
        task: Retained<SFSpeechRecognitionTask>,
        listening: bool,
    }

    impl Session {
        /// Listens for `language`, e.g. `zh-CN`. Access must have been granted.
        pub fn begin(
            language: &str,
            events: Sender<DictationEvent>,
        ) -> Result<Self, DictationError> {
            let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str(language));
            // SAFETY: Plain framework calls on the main thread. The blocks capture a channel and
            // the retained request, whose `appendAudioPCMBuffer:` is made for the audio thread.
            unsafe {
                let recognizer =
                    SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
                        .filter(|r| r.isAvailable())
                        .ok_or(DictationError::Unavailable)?;
                let engine = AVAudioEngine::new();
                let input = engine.inputNode();
                let format = input.outputFormatForBus(0);
                // Tapping an input without channels raises an exception.
                if format.channelCount() == 0 || format.sampleRate() <= 0.0 {
                    return Err(DictationError::NoMicrophone);
                }

                let request = SFSpeechAudioBufferRecognitionRequest::new();
                request.setShouldReportPartialResults(true);
                request.setAddsPunctuation(true);
                // Keeps what is said on this Mac where it can be.
                request.setRequiresOnDeviceRecognition(recognizer.supportsOnDeviceRecognition());

                let sink = request.clone();
                let tap = RcBlock::new(
                    move |buffer: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| {
                        sink.appendAudioPCMBuffer(buffer.as_ref());
                    },
                );
                input.installTapOnBus_bufferSize_format_block(
                    0,
                    1024,
                    Some(&format),
                    RcBlock::as_ptr(&tap),
                );
                engine.prepare();
                if let Err(err) = engine.startAndReturnError() {
                    input.removeTapOnBus(0);
                    return Err(DictationError::System(err.localizedDescription().to_string()));
                }

                let on_result = RcBlock::new(
                    move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                        if let Some(result) = result.as_ref() {
                            let text = result.bestTranscription().formattedString().to_string();
                            if !text.is_empty() {
                                let _ = events.send(DictationEvent::Heard(text));
                            }
                            if result.isFinal() {
                                let _ = events.send(DictationEvent::Done);
                            }
                        } else if !error.is_null() {
                            // Also how it reports that nothing was said.
                            let _ = events.send(DictationEvent::Done);
                        }
                    },
                );
                let task = recognizer.recognitionTaskWithRequest_resultHandler(&request, &on_result);
                Ok(Self { engine, request, task, listening: true })
            }
        }

        /// Stops listening. What was said last is still recognised and reported.
        pub fn finish(&mut self) {
            if std::mem::take(&mut self.listening) {
                // SAFETY: Undoes what `begin` set up, on the same thread.
                unsafe {
                    self.engine.stop();
                    self.engine.inputNode().removeTapOnBus(0);
                    self.request.endAudio();
                }
            }
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            self.finish();
            // SAFETY: Cancelling a finished task does nothing.
            unsafe { self.task.cancel() };
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::{DictationError, DictationEvent, Sender};

    pub fn request_access(events: Sender<DictationEvent>) {
        let _ = events.send(DictationEvent::Failed(DictationError::Unavailable));
    }

    pub struct Session;

    impl Session {
        pub fn begin(_: &str, _: Sender<DictationEvent>) -> Result<Self, DictationError> {
            Err(DictationError::Unavailable)
        }

        pub fn finish(&mut self) {}
    }
}

pub use imp::{Session, request_access};
