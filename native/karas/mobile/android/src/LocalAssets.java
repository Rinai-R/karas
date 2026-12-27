package cn.rinai.karas.mygo;

import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.res.AssetManager;
import android.net.Uri;
import android.webkit.MimeTypeMap;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import java.io.IOException;
import java.io.InputStream;
import java.util.HashMap;
import java.util.Map;
import java.util.regex.Pattern;

final class LocalAssets extends WebViewClient {
    static final String HOME = "https://karas.local/index.html";
    private static final Pattern PATH = Pattern.compile("(/[a-zA-Z0-9_-][a-zA-Z0-9._@+-]*)+");
    private final AssetManager assets;
    private final Map<String, String> headers = new HashMap<>();

    LocalAssets(AssetManager assets, boolean debug) {
        this.assets = assets;
        String sockets = debug ? " ws://127.0.0.1:* ws://localhost:* ws://10.0.2.2:*" : "";
        headers.put("Content-Security-Policy", "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; "
                + "style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; "
                + "media-src blob:; frame-src https://karas.local/settings.html https://karas.local/mermaid.html; frame-ancestors 'self'; "
                + "worker-src 'none'; base-uri 'none'; form-action 'none'; connect-src 'self' wss:" + sockets);
        headers.put("Cache-Control", "no-store");
        headers.put("Referrer-Policy", "no-referrer");
        headers.put("X-Content-Type-Options", "nosniff");
        headers.put("Permissions-Policy", "camera=(self), microphone=(), geolocation=()");
    }

    static boolean local(Uri url) {
        return url != null && "https".equals(url.getScheme()) && "karas.local".equals(url.getEncodedAuthority());
    }

    @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
        Uri url = request.getUrl();
        if (request.isForMainFrame() && request.hasGesture() && !request.isRedirect() && !local(url)
                && ("https".equals(url.getScheme()) || "http".equals(url.getScheme()))
                && url.getHost() != null && url.getUserInfo() == null) {
            try {
                view.getContext().startActivity(new Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE));
            } catch (ActivityNotFoundException missing) {
                android.widget.Toast.makeText(view.getContext(), "No browser available", android.widget.Toast.LENGTH_SHORT).show();
            }
            return true;
        }
        String path = url.getEncodedPath();
        boolean allowed = request.isForMainFrame() ? "/index.html".equals(path)
                : "/settings.html".equals(path) || "/mermaid.html".equals(path);
        return !local(url) || !allowed || !"GET".equals(request.getMethod());
    }

    @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
        Uri url = request.getUrl();
        String path = url.getEncodedPath();
        if (local(url) && "GET".equals(request.getMethod()) && path != null && PATH.matcher(path).matches()
                && (!request.isForMainFrame() || path.equals("/index.html"))) {
            try {
                InputStream body = assets.open("web" + path);
                return new WebResourceResponse(mime(path), null, 200, "OK", headers, body);
            } catch (IOException missing) {
                // A missing asset must never fall through to the network.
            }
        }
        return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found", headers, null);
    }

    private static String mime(String path) {
        String extension = path.substring(path.lastIndexOf('.') + 1);
        switch (extension) {
            case "js": case "mjs": return "text/javascript";
            case "css": return "text/css";
            case "html": return "text/html";
            case "wasm": return "application/wasm";
            case "woff2": return "font/woff2";
            case "svg": return "image/svg+xml";
            case "json": return "application/json";
            default:
                String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
                return type == null ? "application/octet-stream" : type;
        }
    }
}
