//! A web page beside the conversation: a `WKWebView` under GPUI's own toolbar.

use std::ffi::c_void;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::ptr::{self, NonNull};
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, Context, CursorStyle, Entity, Focusable as _, NativeView, SharedString,
    SpringAnimation, Task, Window, div, prelude::*, px, relative,
};
use karas_core::system::i18n::{Lang, tr};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, class, define_class, msg_send};
use objc2_foundation::NSString;

use crate::inspector::files_panel::{empty_state, icon_btn};
use crate::platform::opening::{self, Kind};
use crate::ui::components::{InputEvent, KarasTextInput, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::HDS_SPRING;
use crate::ui::theme::{KarasTheme, with_alpha};

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and there is no Drop.
    #[unsafe(super(NSObject))]
    #[name = "KarasWebDelegate"]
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
    }
);

/// What the page last reported.
#[derive(Debug, Clone, Default, PartialEq)]
struct PageState {
    url: String,
    loading: bool,
    progress: f64,
    can_go_back: bool,
    can_go_forward: bool,
}

/// Ports development servers listen on by default.
const DEV_PORTS: [u16; 10] = [3000, 3001, 4173, 4200, 4321, 5173, 5174, 8000, 8080, 8888];

pub struct BrowserPane {
    theme: KarasTheme,
    lang: Lang,
    view: Option<NativeView>,
    web: Retained<AnyObject>,
    /// The web view only holds it weakly.
    _delegate: Retained<WebDelegate>,
    address: Entity<KarasTextInput>,
    page: PageState,
    /// Development servers found running.
    servers: Vec<u16>,
    _watch: Task<()>,
}

impl BrowserPane {
    pub fn new(theme: KarasTheme, lang: Lang, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // SAFETY: WebKit classes used as documented, on the main thread.
        let (web, delegate) = unsafe {
            let config: Retained<AnyObject> = msg_send![class!(WKWebViewConfiguration), new];
            // Without a Safari version, sites take the bare web view for an unknown browser.
            let agent = NSString::from_str("Version/18.5 Safari/605.1.15");
            let _: () = msg_send![&*config, setApplicationNameForUserAgent: &*agent];
            let web: Allocated<AnyObject> = msg_send![class!(WKWebView), alloc];
            let frame = objc2_foundation::NSRect::default();
            let web: Retained<AnyObject> =
                msg_send![web, initWithFrame: frame, configuration: &*config];
            let _: () = msg_send![&*web, setAllowsBackForwardNavigationGestures: true];
            let delegate: Retained<WebDelegate> = msg_send![WebDelegate::class(), new];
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
        if let Some(view) = &view {
            view.set_background(gpui::white(), cx);
        }

        let address = cx.new(|cx| {
            let mut input = KarasTextInput::new(
                cx,
                tr(lang, "Search or enter a URL", "搜索或输入网址"),
                false,
                true,
            );
            input.font_size = 12.0;
            input.apply_theme(&theme);
            input
        });
        cx.subscribe_in(&address, window, |this, _, ev, window, cx| {
            if let InputEvent::Submitted(text) = ev
                && let Some(url) = address_url(text)
            {
                this.go(&url, cx);
                if let Some(view) = &this.view {
                    window.focus(&view.focus_handle(cx), cx);
                }
            }
        })
        .detach();

        let watch = cx.spawn_in(window, async move |this, cx| {
            loop {
                let alive = this.update_in(cx, |this, window, cx| this.sync_page(window, cx));
                if alive.is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
            }
        });

        let mut pane = Self {
            theme,
            lang,
            view,
            web,
            _delegate: delegate,
            address,
            page: PageState::default(),
            servers: Vec::new(),
            _watch: watch,
        };
        pane.find_servers(cx);
        pane
    }

    pub fn apply_theme(&mut self, theme: KarasTheme, lang: Lang, cx: &mut Context<Self>) {
        self.theme = theme;
        self.lang = lang;
        self.address.update(cx, |i, _| i.apply_theme(&theme));
        cx.notify();
    }

    /// Whether what is typed goes to the page or the address bar.
    pub fn holds_keys(&self, window: &Window, cx: &gpui::App) -> bool {
        self.address.read(cx).focus_handle(cx).is_focused(window)
            || self
                .view
                .as_ref()
                .is_some_and(|v| v.focus_handle(cx).is_focused(window))
    }

    pub fn find_servers(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async {
                    DEV_PORTS
                        .into_iter()
                        .filter(|&port| {
                            let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
                            TcpStream::connect_timeout(&at, Duration::from_millis(120)).is_ok()
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.servers = found;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn go(&mut self, url: &str, cx: &mut Context<Self>) {
        // SAFETY: Foundation and WebKit calls on the main thread; a URL that doesn't parse is null
        // and goes no further.
        unsafe {
            let text = NSString::from_str(url);
            let ns_url: Option<Retained<AnyObject>> =
                msg_send![class!(NSURL), URLWithString: &*text];
            let Some(ns_url) = ns_url else {
                return;
            };
            let request: Retained<AnyObject> =
                msg_send![class!(NSURLRequest), requestWithURL: &*ns_url];
            let _: *mut AnyObject = msg_send![&*self.web, loadRequest: &*request];
        }
        self.page.url = url.to_string();
        self.page.loading = true;
        self.address.update(cx, |i, cx| i.set_text(url, cx));
        cx.notify();
    }

    fn back(&mut self) {
        // SAFETY: A WKWebView on the main thread.
        let _: *mut AnyObject = unsafe { msg_send![&*self.web, goBack] };
    }

    fn forward(&mut self) {
        // SAFETY: A WKWebView on the main thread.
        let _: *mut AnyObject = unsafe { msg_send![&*self.web, goForward] };
    }

    fn reload_or_stop(&mut self) {
        // SAFETY: A WKWebView on the main thread.
        unsafe {
            if self.page.loading {
                let _: () = msg_send![&*self.web, stopLoading];
            } else {
                let _: *mut AnyObject = msg_send![&*self.web, reload];
            }
        }
    }

    fn sync_page(&mut self, window: &Window, cx: &mut Context<Self>) {
        // SAFETY: Properties of a WKWebView read on the main thread.
        let now = unsafe {
            let url: Option<Retained<AnyObject>> = msg_send![&*self.web, URL];
            let url: Option<Retained<NSString>> =
                url.and_then(|u| msg_send![&*u, absoluteString]);
            PageState {
                // Null until the first response, also when the page can't be reached.
                url: url.map_or_else(|| self.page.url.clone(), |s| s.to_string()),
                loading: msg_send![&*self.web, isLoading],
                progress: msg_send![&*self.web, estimatedProgress],
                can_go_back: msg_send![&*self.web, canGoBack],
                can_go_forward: msg_send![&*self.web, canGoForward],
            }
        };
        if now == self.page {
            return;
        }
        if now.url != self.page.url
            && !self.address.read(cx).focus_handle(cx).is_focused(window)
        {
            let url = now.url.clone();
            self.address.update(cx, |i, cx| i.set_text(url, cx));
        }
        self.page = now;
        cx.notify();
    }

    fn render_start(&self, cx: &mut Context<Self>) -> AnyElement {
        let (th, lang) = (self.theme, self.lang);
        let servers = self.servers.iter().map(|&port| {
            div()
                .key(("browser-port", usize::from(port)))
                .h(px(32.0))
                .px(px(12.0))
                .rounded(px(8.0))
                .bg(with_alpha(th.fg, 0.05))
                .flex()
                .items_center()
                .gap(px(8.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.76))
                .text_size(px(12.0))
                .text_color(th.fg)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.go(&format!("http://localhost:{port}"), cx);
                }))
                .child(svg_icon("icons/globe.svg", 13.0, th.muted_fg))
                .child(format!("localhost:{port}"))
        });
        div()
            .size_full()
            .pb(px(60.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.0))
            .child(if self.servers.is_empty() {
                empty_state(
                    "icons/globe.svg",
                    tr(lang, "Nothing open", "还没有打开网页"),
                    tr(
                        lang,
                        "Enter an address above. Local dev servers are listed here while they run.",
                        "在上方输入网址。本机开发服务运行时会列在这里。",
                    ),
                    th,
                )
            } else {
                empty_state(
                    "icons/globe.svg",
                    tr(lang, "Running on this Mac", "本机正在运行"),
                    tr(lang, "Open one, or enter an address above.", "打开其中一个，或在上方输入网址。"),
                    th,
                )
            })
            .child(div().flex().flex_col().gap(px(6.0)).children(servers))
            .into_any_element()
    }
}

/// Where the address bar's text leads: a URL as it is, a host with a scheme, or a search.
fn address_url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.contains("://") || text.starts_with("about:") {
        return Some(text.to_string());
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    let has_port = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    let local = name == "localhost" || name.parse::<Ipv4Addr>().is_ok();
    if text.contains(char::is_whitespace) || !(local || has_port || name.contains('.')) {
        let query: String = text
            .bytes()
            .map(|b| match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                    char::from(b).to_string()
                }
                b' ' => "+".to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect();
        return Some(format!("https://www.google.com/search?q={query}"));
    }
    let scheme = if local || !name.contains('.') { "http" } else { "https" };
    Some(format!("{scheme}://{text}"))
}

impl Render for BrowserPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (th, lang) = (self.theme, self.lang);
        let entity = cx.entity().downgrade();
        let act = |f: fn(&mut Self)| {
            let (entity, acx) = (entity.clone(), cx.to_async());
            move || {
                let entity = entity.clone();
                acx.spawn(async move |cx| {
                    let _ = entity.update(cx, |this, _| f(this));
                })
                .detach();
            }
        };
        let dim = |on: bool, button: AnyElement| {
            div()
                .flex_shrink_0()
                .when(!on, |d| d.opacity(0.35))
                .child(button)
        };
        let has_page = !self.page.url.is_empty();
        let opened = self.page.url.clone();
        let bar = div()
            .h(px(38.0))
            .flex_shrink_0()
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(dim(
                self.page.can_go_back,
                icon_btn(
                    "browser-back",
                    "icons/chevron-left.svg",
                    tr(lang, "Back", "后退"),
                    None,
                    th,
                    act(Self::back),
                ),
            ))
            .child(dim(
                self.page.can_go_forward,
                icon_btn(
                    "browser-forward",
                    "icons/chevron-right.svg",
                    tr(lang, "Forward", "前进"),
                    None,
                    th,
                    act(Self::forward),
                ),
            ))
            .child(dim(
                has_page,
                icon_btn(
                    "browser-reload",
                    if self.page.loading {
                        "icons/x.svg"
                    } else {
                        "icons/refresh-cw.svg"
                    },
                    if self.page.loading {
                        tr(lang, "Stop loading", "停止加载")
                    } else {
                        tr(lang, "Reload", "重新加载")
                    },
                    None,
                    th,
                    act(Self::reload_or_stop),
                ),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(26.0))
                    .mx(px(4.0))
                    .px(px(9.0))
                    .rounded(px(7.0))
                    .bg(with_alpha(th.fg, 0.06))
                    .flex()
                    .items_center()
                    .child(div().flex_1().min_w_0().child(self.address.clone())),
            )
            .child(dim(
                has_page,
                icon_btn(
                    "browser-external",
                    "icons/external-link.svg",
                    tr(lang, "Open in default browser", "用默认浏览器打开"),
                    None,
                    th,
                    move || {
                        if !opened.is_empty() {
                            opening::open(Kind::Link, &opened);
                        }
                    },
                ),
            ));
        let target = if self.page.loading {
            self.page.progress.clamp(0.08, 1.0) as f32
        } else {
            0.0
        };
        let progress = div()
            .h(px(2.0))
            .w_full()
            .flex_shrink_0()
            .child(
                div()
                    .h_full()
                    .bg(th.primary)
                    .when(!self.page.loading, |d| d.opacity(0.0))
                    .with_spring(
                        SharedString::new_static("browser-progress"),
                        SpringAnimation::new(HDS_SPRING).to(target).with_epsilon(0.002),
                        |el, t| el.w(relative(t.clamp(0.0, 1.0))),
                    ),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(progress)
            .child(div().flex_1().min_h_0().w_full().child(match &self.view {
                Some(view) if has_page => view.clone().into_any_element(),
                _ => self.render_start(cx),
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::address_url;

    #[test]
    fn address_bar_tells_urls_hosts_and_searches_apart() {
        let url = |text| address_url(text).unwrap_or_default();
        assert_eq!(url(""), "");
        assert_eq!(url("https://a.b/c d"), "https://a.b/c d");
        assert_eq!(url("alma.now/docs"), "https://alma.now/docs");
        assert_eq!(url("localhost:5173/x"), "http://localhost:5173/x");
        assert_eq!(url("192.168.1.4"), "http://192.168.1.4");
        assert_eq!(url("nas:5000"), "http://nas:5000");
        assert_eq!(url("什么 a.b"), "https://www.google.com/search?q=%E4%BB%80%E4%B9%88+a.b");
        assert_eq!(url("gpui"), "https://www.google.com/search?q=gpui");
    }
}
