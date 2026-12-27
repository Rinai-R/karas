import UIKit
import WebKit

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = SceneDelegate.self
        return configuration
    }
}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        window = UIWindow(windowScene: scene)
        window?.rootViewController = KarasController()
        window?.makeKeyAndVisible()
    }
}

final class KarasController: UIViewController, WKNavigationDelegate, WKUIDelegate {
    private let pages = LocalPages()
    private let relay = Relay()
    private var web: WKWebView!
    private var loadingLocalPage = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.allowsInlineMediaPlayback = true
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        let scripts = config.userContentController
        scripts.addScriptMessageHandler(relay, contentWorld: .page, name: "karas")
        scripts.addUserScript(WKUserScript(source: Self.bridge, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        web = WKWebView(frame: .zero, configuration: config)
        web.uiDelegate = self
        web.navigationDelegate = self
        web.isOpaque = false
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.scrollView.bounces = false
        web.translatesAutoresizingMaskIntoConstraints = false
        #if DEBUG
        web.isInspectable = true
        #endif
        view.addSubview(web)
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            web.leadingAnchor.constraint(equalTo: safe.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
            web.topAnchor.constraint(equalTo: safe.topAnchor),
            web.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor)
        ])
        let back = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(backGesture(_:)))
        back.edges = .left
        web.addGestureRecognizer(back)
        relay.controller = self
        relay.web = web
        loadHome()
    }

    private func loadHome() {
        do {
            let html = try pages.document("index.html")
            loadingLocalPage = true
            web.loadHTMLString(html, baseURL: LocalPages.home)
        } catch {
            let message = UILabel(frame: view.bounds)
            message.textAlignment = .center
            message.textColor = .white
            message.text = "Karas could not open the bundled interface."
            view.addSubview(message)
        }
    }

    @objc private func backGesture(_ sender: UIScreenEdgePanGestureRecognizer) {
        if sender.state == .ended && sender.translation(in: web).x > 44 {
            web.evaluateJavaScript("window.dispatchEvent(new Event('karasback',{cancelable:true}))")
        }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let url = action.request.url
        let main = action.targetFrame?.isMainFrame == true
        if main, action.navigationType == .linkActivated, action.sourceFrame.isMainFrame,
           Self.local(action.sourceFrame.securityOrigin), let url, let host = url.host, host != "karas.local",
           ["https", "http"].contains(url.scheme?.lowercased() ?? ""), url.user == nil, url.password == nil {
            decisionHandler(.cancel)
            UIApplication.shared.open(url)
            return
        }
        let local = loadingLocalPage && main && (url == LocalPages.home || url?.absoluteString == "about:blank")
        if local { loadingLocalPage = false }
        let frame = action.targetFrame?.isMainFrame == false && ["about:srcdoc", "about:blank"].contains(url?.absoluteString ?? "")
        decisionHandler(local || frame ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
                 defaultText: String?, initiatedByFrame frame: WKFrameInfo,
                 completionHandler: @escaping (String?) -> Void) {
        guard ["karas.settings", "karas.mermaid"].contains(prompt), frame.isMainFrame, Self.local(frame.securityOrigin) else {
            completionHandler(nil)
            return
        }
        completionHandler(try? pages.document(prompt == "karas.settings" ? "settings.html" : "mermaid.html"))
    }

    static func local(_ origin: WKSecurityOrigin) -> Bool {
        origin.protocol == "https" && origin.host == "karas.local" && (origin.port == 0 || origin.port == 443)
    }

    func webView(_ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
                 initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
                 decisionHandler: @escaping (WKPermissionDecision) -> Void) {
        decisionHandler(Self.local(origin) && frame.isMainFrame && type == .camera ? .prompt : .deny)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        relay.reset()
        loadHome()
    }

    deinit { relay.stop() }

    private static let bridge = """
        (() => {
          const send = (...args) => window.webkit.messageHandlers.karas.postMessage(args)
          const mobile = { settingsHTML: () => window.prompt('karas.settings'), mermaidHTML: () => window.prompt('karas.mermaid') }
          for (const name of ['get','put','remove','fetch','abort','wsOpen','wsSend','wsSendBinary','wsClose']) {
            mobile[name] = (...args) => send(name, ...args)
          }
          Object.defineProperty(window, 'KarasMobile', { value: Object.freeze(mobile) })
          const media = navigator.mediaDevices
          if (media) {
            const capture = media.getUserMedia.bind(media)
            media.getUserMedia = constraints => {
              if (!navigator.userActivation.isActive || constraints.audio || !constraints.video) {
                return Promise.reject(new DOMException('Camera requires a gesture', 'NotAllowedError'))
              }
              return capture(constraints)
            }
          }
        })()
        """
}
