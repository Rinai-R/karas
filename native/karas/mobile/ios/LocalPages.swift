import Foundation

// WKWebView reserves the HTTPS scheme, so both documents carry their own signed bundle resources.
struct LocalPages {
    static let home = URL(string: "https://karas.local/index.html")!
    private let nonce = UUID().uuidString

    func document(_ page: String) throws -> String {
        let root = Bundle.main.resourceURL!.appendingPathComponent("web", isDirectory: true)
        let source = try String(contentsOf: root.appendingPathComponent(page), encoding: .utf8)
        #if DEBUG
        let sockets = "wss: ws://localhost:* ws://127.0.0.1:*"
        #else
        let sockets = "wss:"
        #endif
        let policy = page == "mermaid.html"
            ? "default-src 'none'; script-src 'nonce-\(nonce)'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"
            : "default-src 'none'; script-src 'nonce-\(nonce)'; style-src 'unsafe-inline' data:; "
            + "font-src data:; img-src data: blob:; media-src blob:; frame-src 'self'; base-uri 'none'; "
            + "form-action 'none'; connect-src \(sockets)"
        let tag = try NSRegularExpression(pattern: #"<script src="([\w.-]+\.js)"></script>|<link rel="stylesheet" href="([\w.-]+\.css)">|<meta http-equiv="Content-Security-Policy" content="[^"]*">"#)
        let text = source as NSString
        var result = ""
        var cursor = 0
        for match in tag.matches(in: source, range: NSRange(location: 0, length: text.length)) {
            result += text.substring(with: NSRange(location: cursor, length: match.range.location - cursor))
            cursor = NSMaxRange(match.range)
            let script = match.range(at: 1).location != NSNotFound
            let path = match.range(at: script ? 1 : 2)
            guard path.location != NSNotFound else {
                result += "<meta http-equiv=\"Content-Security-Policy\" content=\"\(policy)\">"
                continue
            }
            let file = root.appendingPathComponent(text.substring(with: path))
            let payload = try Data(contentsOf: file).base64EncodedString()
            if script {
                result += "<script nonce=\"\(nonce)\" src=\"data:text/javascript;charset=utf-8;base64,\(payload)\"></script>"
            } else {
                result += "<link rel=\"stylesheet\" href=\"data:text/css;charset=utf-8;base64,\(payload)\">"
            }
        }
        guard result.contains(policy) else { throw CocoaError(.fileReadCorruptFile) }
        result += text.substring(from: cursor)
        return result
    }
}
