//! The `WKWebView` of the browser: where it goes, what runs in it, what it says and how it looks.
//! WebKit only works on the main thread, so the tests of the app have a stand-in, see `stand_in`.
//! There is none on Linux and Windows, where GPUI can't show the view of another program.

use std::sync::{Arc, LazyLock};

use futures::channel::mpsc::UnboundedReceiver;
use gpui::{Context, NativeView, RenderImage, Window};

#[cfg(all(not(test), not(target_os = "macos")))]
use none as web;
#[cfg(all(not(test), target_os = "macos"))]
use real as web;
#[cfg(test)]
pub use stand_in as web;
pub use web::WebPage;

/// Whether pages can be shown here. Elsewhere links open in the user's own browser.
pub const IS_THERE: bool = cfg!(target_os = "macos");

/// What the page last reported.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageState {
    pub url: String,
    pub title: String,
    /// There is a page, and not only an address.
    pub is_there: bool,
    pub loading: bool,
    pub progress: f64,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// A web page with what it says while it is marked up.
pub struct Opened {
    pub page: WebPage,
    pub view: Option<NativeView>,
    pub said: UnboundedReceiver<String>,
}

/// What runs in a page while it is marked up, the same as on the phone.
pub static MARKUP: LazyLock<&str> = LazyLock::new(|| {
    let file = include_str!("../../../../../mobile/src/desk/markup-page.ts");
    let (_, from) = file.split_once("String.raw`").expect("the script of pages");
    from.split_once("`\n").expect("its end").0
});

/// A call of it. Strings go in as JSON, so nothing in them ends it.
pub fn call(what: &str) -> String {
    format!("window.__karasMarkup?.{what}; true")
}

/// A picture as GPUI has them, whose pixels begin with blue.
pub fn decoded(file: &[u8]) -> Option<Arc<RenderImage>> {
    let mut picture = image::load_from_memory(file).ok()?.into_rgba8();
    picture.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    Some(Arc::new(RenderImage::new([image::Frame::new(picture)])))
}

#[cfg(all(not(test), target_os = "macos"))]
mod real {
    use std::ffi::c_void;
    use std::ptr::{self, NonNull};

    use block2::RcBlock;
    use futures::channel::{mpsc, oneshot};
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{AllocAnyThread, DefinedClass, class, define_class, msg_send};
    use objc2_app_kit::{NSApplication, NSEventType};
    use objc2_foundation::{MainThreadMarker, NSData, NSString};

    use super::*;

    #[link(name = "WebKit", kind = "framework")]
    unsafe extern "C" {}

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and there is no Drop.
        #[unsafe(super(NSObject))]
        #[name = "KarasWebDelegate"]
        #[ivars = mpsc::UnboundedSender<String>]
        struct WebDelegate;

        impl WebDelegate {
            /// A link that wants a new window opens in this one.
            #[unsafe(method(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
            fn new_window(
                &self,
                web: &AnyObject,
                _configuration: &AnyObject,
                action: &AnyObject,
                _features: &AnyObject,
            ) -> *mut AnyObject {
                // SAFETY: WebKit calls this on the main thread with a WKWebView and a WKNavigationAction.
                unsafe {
                    let request: *mut AnyObject = msg_send![action, request];
                    let _: *mut AnyObject = msg_send![web, loadRequest: request];
                }
                ptr::null_mut()
            }

            /// Any page can call this at any time, and so can what is embedded in it.
            #[unsafe(method(userContentController:didReceiveScriptMessage:))]
            fn said(&self, _: &AnyObject, message: &AnyObject) {
                // SAFETY: WebKit calls this on the main thread with a WKScriptMessage.
                unsafe {
                    let frame: Option<Retained<AnyObject>> = msg_send![message, frameInfo];
                    let is_main = frame.is_some_and(|frame| msg_send![&*frame, isMainFrame]);
                    let body: Option<Retained<AnyObject>> = msg_send![message, body];
                    let body = body.and_then(|body| body.downcast::<NSString>().ok());
                    if let Some(body) = body.filter(|_| is_main) {
                        let _ = self.ivars().unbounded_send(body.to_string());
                    }
                }
            }
        }
    );

    impl WebDelegate {
        fn new(said: mpsc::UnboundedSender<String>) -> Retained<Self> {
            let this = Self::alloc().set_ivars(said);
            // SAFETY: The designated initializer of NSObject.
            unsafe { msg_send![super(this), init] }
        }
    }

    #[derive(Clone)]
    pub struct WebPage {
        web: Retained<AnyObject>,
        /// The web view only holds it weakly.
        _delegate: Retained<WebDelegate>,
    }

    impl WebPage {
        pub fn open<T>(window: &mut Window, cx: &mut Context<T>) -> Opened {
            let (tell, said) = mpsc::unbounded();
            // SAFETY: WebKit classes used as documented, on the main thread.
            let (web, delegate) = unsafe {
                let config: Retained<AnyObject> = msg_send![class!(WKWebViewConfiguration), new];
                // Without a Safari version, sites take the bare web view for an unknown browser.
                let agent = NSString::from_str("Version/18.5 Safari/605.1.15");
                let _: () = msg_send![&*config, setApplicationNameForUserAgent: &*agent];
                let delegate = WebDelegate::new(tell);
                let scripts: Retained<AnyObject> = msg_send![&*config, userContentController];
                let name = NSString::from_str("karasMarkup");
                let _: () = msg_send![&*scripts, addScriptMessageHandler: &*delegate, name: &*name];
                let web: Allocated<AnyObject> = msg_send![class!(WKWebView), alloc];
                let frame = objc2_foundation::NSRect::default();
                let web: Retained<AnyObject> =
                    msg_send![web, initWithFrame: frame, configuration: &*config];
                let _: () = msg_send![&*web, setAllowsBackForwardNavigationGestures: true];
                let _: () = msg_send![&*web, setUIDelegate: &*delegate];
                // The card around it doesn't clip a native view: round the corners at its bottom.
                let _: () = msg_send![&*web, setWantsLayer: true];
                let layer: Option<Retained<AnyObject>> = msg_send![&*web, layer];
                if let Some(layer) = layer {
                    // kCALayerMinXMaxYCorner | kCALayerMaxXMaxYCorner
                    let _: () = msg_send![&*layer, setMaskedCorners: 12usize];
                    let _: () = msg_send![&*layer, setCornerRadius: 9.0f64];
                    let _: () = msg_send![&*layer, setMasksToBounds: true];
                }
                (web, delegate)
            };
            // SAFETY: The pointer is the live web view, which is in no view hierarchy.
            let view =
                unsafe { NativeView::new(NonNull::from(&*web).cast::<c_void>(), window, cx) }.ok();
            Opened { page: Self { web, _delegate: delegate }, view, said }
        }

        pub fn go(&self, url: &str) -> bool {
            // SAFETY: Foundation and WebKit calls on the main thread; a URL that doesn't parse is null
            // and goes no further.
            unsafe {
                let text = NSString::from_str(url);
                let ns_url: Option<Retained<AnyObject>> =
                    msg_send![class!(NSURL), URLWithString: &*text];
                let Some(ns_url) = ns_url else {
                    return false;
                };
                let request: Retained<AnyObject> =
                    msg_send![class!(NSURLRequest), requestWithURL: &*ns_url];
                let _: *mut AnyObject = msg_send![&*self.web, loadRequest: &*request];
            }
            true
        }

        pub fn back(&self) {
            // SAFETY: A WKWebView on the main thread.
            let _: *mut AnyObject = unsafe { msg_send![&*self.web, goBack] };
        }

        pub fn forward(&self) {
            // SAFETY: A WKWebView on the main thread.
            let _: *mut AnyObject = unsafe { msg_send![&*self.web, goForward] };
        }

        pub fn reload(&self) {
            // SAFETY: A WKWebView on the main thread.
            let _: *mut AnyObject = unsafe { msg_send![&*self.web, reload] };
        }

        pub fn stop(&self) {
            // SAFETY: A WKWebView on the main thread.
            let _: () = unsafe { msg_send![&*self.web, stopLoading] };
        }

        /// `before` is the address as it was.
        pub fn state(&self, before: &str) -> PageState {
            // SAFETY: Properties of a WKWebView read on the main thread.
            unsafe {
                let url: Option<Retained<AnyObject>> = msg_send![&*self.web, URL];
                let url: Option<Retained<NSString>> =
                    url.and_then(|u| msg_send![&*u, absoluteString]);
                let title: Option<Retained<NSString>> = msg_send![&*self.web, title];
                PageState {
                    is_there: url.is_some(),
                    // Null until the first response, also when the page can't be reached.
                    url: url.map_or_else(|| before.to_string(), |s| s.to_string()),
                    title: title.map(|title| title.to_string()).unwrap_or_default(),
                    loading: msg_send![&*self.web, isLoading],
                    progress: msg_send![&*self.web, estimatedProgress],
                    can_go_back: msg_send![&*self.web, canGoBack],
                    can_go_forward: msg_send![&*self.web, canGoForward],
                }
            }
        }

        pub fn run(&self, script: &str) {
            let script = NSString::from_str(script);
            let none: Option<&block2::Block<dyn Fn(*mut AnyObject, *mut AnyObject)>> = None;
            // SAFETY: A WKWebView on the main thread. Nobody waits for the result.
            let _: () = unsafe {
                msg_send![&*self.web, evaluateJavaScript: &*script, completionHandler: none]
            };
        }

        /// What is seen of the page right now, as a file. Nothing of Karas that lies over it is in there.
        pub fn picture(&self) -> oneshot::Receiver<Vec<u8>> {
            let (tell, told) = oneshot::channel();
            let tell = std::cell::Cell::new(Some(tell));
            let taken = RcBlock::new(move |picture: *mut AnyObject, _: *mut AnyObject| {
                // SAFETY: WebKit calls this on the main thread with an NSImage, or null if it failed.
                let data: Option<Retained<NSData>> = unsafe {
                    picture.as_ref().and_then(|picture| msg_send![picture, TIFFRepresentation])
                };
                if let (Some(data), Some(tell)) = (data, tell.take()) {
                    let _ = tell.send(data.to_vec());
                }
            });
            let whole: *const AnyObject = ptr::null();
            // SAFETY: A WKWebView on the main thread, which copies the block.
            let _: () = unsafe {
                msg_send![&*self.web, takeSnapshotWithConfiguration: whole, completionHandler: &*taken]
            };
            told
        }

        /// Scrolls the page by the event that is being handled, as if it had got that itself.
        pub fn hand_on_scroll(&self) {
            let Some(main) = MainThreadMarker::new() else { return };
            let event = NSApplication::sharedApplication(main).currentEvent();
            if let Some(event) = event.filter(|event| event.r#type() == NSEventType::ScrollWheel) {
                // SAFETY: An NSView on the main thread gets an event of its window.
                let _: () = unsafe { msg_send![&*self.web, scrollWheel: &*event] };
            }
        }
    }
}

/// Where there are no pages, nothing ever opens one: the panel has no tab for it.
#[cfg(all(not(test), not(target_os = "macos")))]
mod none {
    use futures::channel::oneshot;

    use super::*;

    #[derive(Clone)]
    pub enum WebPage {}

    impl WebPage {
        pub fn open<T>(_: &mut Window, _: &mut Context<T>) -> Opened {
            unreachable!("there is no tab for pages here")
        }

        pub fn go(&self, _: &str) -> bool {
            match *self {}
        }

        pub fn back(&self) {
            match *self {}
        }

        pub fn forward(&self) {
            match *self {}
        }

        pub fn reload(&self) {
            match *self {}
        }

        pub fn stop(&self) {
            match *self {}
        }

        pub fn state(&self, _: &str) -> PageState {
            match *self {}
        }

        pub fn run(&self, _: &str) {
            match *self {}
        }

        pub fn picture(&self) -> oneshot::Receiver<Vec<u8>> {
            match *self {}
        }

        pub fn hand_on_scroll(&self) {
            match *self {}
        }
    }
}

/// A page that the tests speak for: they see what ran in it, and say what it answers.
#[cfg(test)]
pub mod stand_in {
    use std::cell::RefCell;
    use std::ptr::NonNull;
    use std::rc::Rc;

    use futures::channel::{mpsc, oneshot};

    use super::*;

    #[derive(Default)]
    pub struct Inside {
        pub state: PageState,
        /// The calls since the tests last looked.
        pub ran: Vec<String>,
        pub scrolled: usize,
        /// As a file.
        pub picture: Vec<u8>,
        pub tell: Option<mpsc::UnboundedSender<String>>,
    }

    #[derive(Clone, Default)]
    pub struct WebPage(pub Rc<RefCell<Inside>>);

    impl WebPage {
        pub fn open<T>(window: &mut Window, cx: &mut Context<T>) -> Opened {
            let (tell, said) = mpsc::unbounded();
            let page = Self::default();
            page.0.borrow_mut().tell = Some(tell);
            // SAFETY: The window of the tests never looks at the view it is given.
            let view = unsafe { NativeView::new(NonNull::dangling(), window, cx) }.ok();
            Opened { page, view, said }
        }

        pub fn go(&self, url: &str) -> bool {
            let mut inside = self.0.borrow_mut();
            (inside.state.url, inside.state.is_there) = (url.to_string(), true);
            true
        }

        pub fn back(&self) {
            self.run("back");
        }

        pub fn forward(&self) {
            self.run("forward");
        }

        pub fn reload(&self) {
            self.run("reload");
        }

        pub fn stop(&self) {
            self.run("stop");
        }

        pub fn state(&self, _: &str) -> PageState {
            self.0.borrow().state.clone()
        }

        pub fn run(&self, script: &str) {
            self.0.borrow_mut().ran.push(script.to_string());
        }

        pub fn picture(&self) -> oneshot::Receiver<Vec<u8>> {
            let (tell, told) = oneshot::channel();
            let _ = tell.send(self.0.borrow().picture.clone());
            told
        }

        pub fn hand_on_scroll(&self) {
            self.0.borrow_mut().scrolled += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_of_the_phone_is_taken_as_a_whole() {
        assert!(MARKUP.starts_with("(() => {") && MARKUP.ends_with("})(); true"), "{}", &MARKUP[MARKUP.len() - 40..]);
        for what in ["at(ask, id, x, y)", "over(ask, id, box)", "point(x, y)", "step(way)", "take(ask, id)", "watch(marks)", "show(id)", "off()"] {
            assert!(MARKUP.contains(what), "{what}");
        }
        // It is raw in there, so nothing in it may mean something else here.
        assert!(!MARKUP.contains("${") && !MARKUP.contains('`'));
    }
}
