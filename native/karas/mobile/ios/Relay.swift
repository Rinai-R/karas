import Foundation
import UIKit
import WebKit

final class Relay: NSObject, WKScriptMessageHandlerWithReply, URLSessionDataDelegate, URLSessionWebSocketDelegate {
    weak var web: WKWebView?
    weak var controller: UIViewController?
    private var active: [String: URLSessionTask] = [:]
    private var buffers: [String: Data] = [:]
    private var approved = Set<String>()
    private var pending: [(String, URLSessionTask)] = []
    private weak var alert: UIAlertController?
    private lazy var session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpShouldSetCookies = false
        config.httpCookieStorage = nil
        config.urlCredentialStorage = nil
        config.urlCache = nil
        config.timeoutIntervalForRequest = 120
        return URLSession(configuration: config, delegate: self, delegateQueue: .main)
    }()

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage,
                               replyHandler: @escaping (Any?, String?) -> Void) {
        guard message.frameInfo.isMainFrame, KarasController.local(message.frameInfo.securityOrigin),
              let args = message.body as? [Any], args.count >= 2,
              let action = args[0] as? String, let id = args[1] as? String else {
            replyHandler(nil, "Invalid Karas request")
            return
        }
        switch action {
        case "get": replyHandler(Bindings.get(id), nil); return
        case "put":
            guard args.count == 3, let value = args[2] as? String else { replyHandler(false, nil); return }
            replyHandler(Bindings.put(id, value: value), nil)
            return
        case "remove": replyHandler(Bindings.remove(id), nil); return
        case "fetch", "wsOpen":
            let socket = action == "wsOpen"
            if !start(id, args: args, socket: socket) { failure(id, socket: socket, message: "Invalid relay request") }
        case "abort": active[id]?.cancel()
        case "wsSend", "wsSendBinary":
            if let task = active[id] as? URLSessionWebSocketTask, args.count == 3, let body = args[2] as? String {
                let frame: URLSessionWebSocketTask.Message
                if action == "wsSend" { frame = .string(body) }
                else if let data = Data(base64Encoded: body) { frame = .data(data) }
                else { task.cancel(); replyHandler(nil, nil); return }
                task.send(frame) { error in if error != nil { task.cancel() } }
            }
        case "wsClose":
            if let task = active[id] as? URLSessionWebSocketTask {
                let code = args.count > 2 ? args[2] as? Int : nil
                let reason = args.count > 3 ? args[3] as? String : nil
                let bytes = Data((reason ?? "").utf8)
                if task.state == .suspended || bytes.count > 123 { task.cancel() }
                else { task.cancel(with: .init(rawValue: code ?? 1000) ?? .normalClosure, reason: bytes) }
            }
        default: replyHandler(nil, "Unknown Karas request"); return
        }
        replyHandler(nil, nil)
    }

    private func start(_ id: String, args: [Any], socket: Bool) -> Bool {
        guard active[id] == nil, args.count >= 3, let raw = args[2] as? String, !raw.contains("\\"),
              let parts = URLComponents(string: raw), let url = parts.url, let host = url.host?.lowercased(),
              !host.isEmpty, host != "karas.local", parts.user == nil, parts.password == nil, parts.fragment == nil,
              (1...65535).contains(parts.port ?? 443) else { return false }
        let secure = parts.scheme == (socket ? "wss" : "https")
        #if DEBUG
        let local = parts.scheme == (socket ? "ws" : "http") && ["127.0.0.1", "localhost"].contains(host)
        #else
        let local = false
        #endif
        guard secure || local else { return false }
        let task: URLSessionTask
        if socket {
            let ws = session.webSocketTask(with: url)
            ws.maximumMessageSize = 16 * 1024 * 1024
            task = ws
        } else {
            guard args.count == 6, let method = args[3] as? String,
                  ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"].contains(method),
                  let json = args[4] as? String,
                  let headers = try? JSONDecoder().decode([String: String].self, from: Data(json.utf8)) else { return false }
            var request = URLRequest(url: url)
            request.httpMethod = method
            for (name, value) in headers {
                let key = name.lowercased()
                guard ["authorization", "content-type", "accept"].contains(key) || key.hasPrefix("x-dsh-") || key.hasPrefix("x-karas-"),
                      key.range(of: "^[a-z0-9-]+$", options: .regularExpression) != nil,
                      value.rangeOfCharacter(from: .controlCharacters) == nil else { return false }
                request.setValue(value, forHTTPHeaderField: key)
            }
            if method != "GET" && method != "HEAD", let body = args[5] as? String { request.httpBody = Data(body.utf8) }
            task = session.dataTask(with: request)
            buffers[id] = Data()
        }
        active[id] = task
        task.taskDescription = id
        let origin = "https://\(host):\(parts.port ?? 443)"
        if local || approved.contains(origin) { task.resume() }
        else { pending.append((origin, task)); prompt() }
        return true
    }

    private func prompt() {
        pending.removeAll { $0.1.state != .suspended }
        guard alert == nil, let (origin, _) = pending.first, let controller else { return }
        let sheet = UIAlertController(title: "Allow relay connection?", message: "\(origin)\n\nAllow Karas to use this relay for this session only if you recognize its address.", preferredStyle: .alert)
        alert = sheet
        for allow in [false, true] {
            sheet.addAction(UIAlertAction(title: allow ? "Allow" : "Cancel", style: allow ? .default : .cancel) { [weak self] _ in
                guard let self else { return }
                self.alert = nil
                if allow { self.approved.insert(origin) }
                for (target, task) in self.pending where origin == target {
                    if allow { task.resume() } else { task.cancel() }
                }
                self.pending.removeAll { $0.0 == origin }
                self.prompt()
            })
        }
        controller.present(sheet, animated: true)
    }

    private func callback(_ name: String, _ args: [Any]) {
        web?.callAsyncJavaScript("window[fn](...args)", arguments: ["fn": name, "args": args], in: nil, in: .page, completionHandler: nil)
    }

    private func failure(_ id: String, socket: Bool, message: String) {
        if socket {
            callback("karasSocketEvent", [id, "error", message, 0])
            callback("karasSocketEvent", [id, "close", "", 1006])
        } else { callback("karasFetchResult", [id, 0, "{}", "", message]) }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard let id = dataTask.taskDescription, active[id] === dataTask else { return }
        if (buffers[id]?.count ?? 0) + data.count > 8 * 1024 * 1024 { dataTask.cancel() }
        else { buffers[id]?.append(data) }
    }

    func urlSession(_ session: URLSession, webSocketTask task: URLSessionWebSocketTask, didOpenWithProtocol selectedProtocol: String?) {
        guard let id = task.taskDescription, active[id] === task else { return }
        callback("karasSocketEvent", [id, "open", "", 0])
        receive(task, id: id)
    }

    private func receive(_ task: URLSessionWebSocketTask, id: String) {
        task.receive { [weak self] result in
            guard let self, self.active[id] === task, case let .success(message) = result else { return }
            switch message {
            case let .string(text): self.callback("karasSocketEvent", [id, "message", text, 0])
            case let .data(bytes): self.callback("karasSocketEvent", [id, "binary", bytes.base64EncodedString(), 0])
            @unknown default: task.cancel(); return
            }
            self.receive(task, id: id)
        }
    }

    func urlSession(_ session: URLSession, webSocketTask task: URLSessionWebSocketTask,
                    didCloseWith code: URLSessionWebSocketTask.CloseCode, reason: Data?) {
        guard let id = task.taskDescription, active[id] === task else { return }
        active.removeValue(forKey: id)
        callback("karasSocketEvent", [id, "close", String(decoding: reason ?? Data(), as: UTF8.self), code.rawValue])
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let id = task.taskDescription, active[id] === task else { return }
        active.removeValue(forKey: id)
        let body = buffers.removeValue(forKey: id)
        if let ws = task as? URLSessionWebSocketTask {
            if ws.closeCode == .invalid { failure(id, socket: true, message: "WebSocket connection failed") }
            else { callback("karasSocketEvent", [id, "close", "", ws.closeCode.rawValue]) }
            return
        }
        guard error == nil, let response = task.response as? HTTPURLResponse,
              !(300...399).contains(response.statusCode), let body else {
            failure(id, socket: false, message: "Relay request failed")
            return
        }
        var fields: [String: String] = [:]
        for (key, value) in response.allHeaderFields {
            if let name = key as? String, name.lowercased() != "set-cookie" { fields[name] = value as? String }
        }
        let headers = (try? JSONEncoder().encode(fields)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
        callback("karasFetchResult", [id, response.statusCode, headers, String(decoding: body, as: UTF8.self), ""])
    }

    func reset() {
        for task in active.values { task.cancel() }
        active.removeAll()
        buffers.removeAll()
        pending.removeAll()
        alert?.dismiss(animated: false)
        alert = nil
    }

    func stop() {
        reset()
        session.invalidateAndCancel()
    }
}
