package cn.rinai.karas.mygo;

import android.app.Activity;
import android.app.AlertDialog;
import android.webkit.JavascriptInterface;
import android.webkit.WebView;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.net.URI;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.Iterator;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;

import okhttp3.Call;
import okhttp3.Callback;
import okhttp3.HttpUrl;
import okhttp3.OkHttpClient;
import okhttp3.Request;
import okhttp3.RequestBody;
import okhttp3.Response;
import okhttp3.WebSocket;
import okhttp3.WebSocketListener;
import okio.ByteString;

public final class KarasMobile {
    private static final long MAX_RESPONSE = 8 * 1024 * 1024;
    private final Activity activity;
    private final WebView web;
    private final boolean debug;
    private final Bindings bindings;
    private final OkHttpClient client = new OkHttpClient.Builder()
            .followRedirects(false).followSslRedirects(false).retryOnConnectionFailure(false)
            .readTimeout(120, TimeUnit.SECONDS).pingInterval(30, TimeUnit.SECONDS).build();
    private final ConcurrentHashMap<String, Transfer> active = new ConcurrentHashMap<>();
    private final Set<String> approved = new HashSet<>();
    private final ArrayList<Transfer> waiting = new ArrayList<>();
    private AlertDialog dialog;
    private volatile boolean closed;

    KarasMobile(Activity activity, WebView web, boolean debug) {
        this.activity = activity;
        this.web = web;
        this.debug = debug;
        this.bindings = new Bindings(activity);
    }

    @JavascriptInterface public String get(String name) { return bindings.get(name); }
    @JavascriptInterface public boolean put(String name, String value) { return bindings.put(name, value); }
    @JavascriptInterface public boolean remove(String name) { return bindings.remove(name); }

    @JavascriptInterface public void fetch(String id, String url, String method, String headersJSON, String body) {
        try {
            if (method == null || headersJSON == null) throw new IllegalArgumentException();
            Request.Builder request = endpoint(url, false);
            JSONObject headers = new JSONObject(headersJSON);
            for (Iterator<String> names = headers.keys(); names.hasNext();) {
                String key = names.next();
                String name = key.toLowerCase(Locale.ROOT);
                if (!name.equals("authorization") && !name.equals("content-type") && !name.equals("accept")
                        && !name.startsWith("x-dsh-") && !name.startsWith("x-karas-")) {
                    throw new IllegalArgumentException();
                }
                request.header(name, headers.getString(key));
            }
            switch (method) {
                case "GET": case "HEAD": request.method(method, null); break;
                case "POST": case "PUT": case "PATCH": case "DELETE":
                    request.method(method, RequestBody.create(body == null ? "" : body, null));
                    break;
                default: throw new IllegalArgumentException();
            }
            start(new Transfer(id, request.build(), false));
        } catch (JSONException | IllegalArgumentException e) {
            httpResult(id, 0, "{}", "", "Invalid relay request");
        }
    }

    @JavascriptInterface public void abort(String id) {
        Transfer pending = active.get("http:" + id);
        if (pending != null) pending.fail("Aborted");
    }

    @JavascriptInterface public void wsOpen(String id, String url) {
        try {
            start(new Transfer(id, endpoint(url, true).build(), true));
        } catch (IllegalArgumentException e) {
            socketFailure(id, "Invalid relay URL");
        }
    }

    @JavascriptInterface public void wsSend(String id, String text) {
        Transfer pending = active.get("ws:" + id);
        if (pending != null && (pending.socket == null || text == null || !pending.socket.send(text))) {
            pending.fail("Socket unavailable");
        }
    }

    @JavascriptInterface public void wsSendBinary(String id, String base64) {
        Transfer pending = active.get("ws:" + id);
        if (pending == null) return;
        ByteString bytes = base64 == null ? null : ByteString.decodeBase64(base64);
        if (pending.socket == null || bytes == null || !pending.socket.send(bytes)) pending.fail("Socket unavailable");
    }

    @JavascriptInterface public void wsClose(String id, int code, String reason) {
        Transfer pending = active.get("ws:" + id);
        if (pending == null) return;
        try {
            if (pending.socket != null) {
                pending.socket.close(code == 0 ? 1000 : code, reason);
            } else {
                pending.fail("Cancelled");
            }
        } catch (IllegalArgumentException invalid) {
            pending.fail("Invalid close frame");
        }
    }

    private Request.Builder endpoint(String input, boolean socket) {
        if (input == null) throw new IllegalArgumentException();
        URI uri = URI.create(input);
        boolean secure = (socket ? "wss" : "https").equals(uri.getScheme());
        boolean local = debug && (socket ? "ws" : "http").equals(uri.getScheme())
                && ("localhost".equals(uri.getHost()) || "127.0.0.1".equals(uri.getHost()) || "10.0.2.2".equals(uri.getHost()));
        if ((!secure && !local) || uri.getHost() == null || "karas.local".equalsIgnoreCase(uri.getHost())
                || uri.getRawUserInfo() != null || uri.getRawFragment() != null) throw new IllegalArgumentException();
        return new Request.Builder().url(input);
    }

    private void start(Transfer transfer) {
        if (active.putIfAbsent(transfer.key, transfer) != null) throw new IllegalArgumentException();
        activity.runOnUiThread(() -> {
            if (closed || !transfer.active()) return;
            if (!transfer.request.url().isHttps() || approved.contains(transfer.origin)) transfer.connect();
            else {
                waiting.add(transfer);
                prompt();
            }
        });
    }

    private void prompt() {
        if (closed || dialog != null) return;
        waiting.removeIf(t -> !t.active());
        if (waiting.isEmpty()) return;
        String origin = waiting.get(0).origin;
        dialog = new AlertDialog.Builder(activity)
                .setTitle("Allow relay connection?")
                .setMessage(origin + "\n\nAllow Karas to use this relay for this session only if you recognize its address.")
                .setPositiveButton("Allow", (d, which) -> decide(origin, true))
                .setNegativeButton(android.R.string.cancel, (d, which) -> decide(origin, false))
                .setOnCancelListener(d -> decide(origin, false)).show();
    }

    private void decide(String origin, boolean allow) {
        dialog = null;
        if (allow) approved.add(origin);
        for (Iterator<Transfer> it = waiting.iterator(); it.hasNext();) {
            Transfer t = it.next();
            if (!t.origin.equals(origin)) continue;
            it.remove();
            if (allow) t.connect();
            else t.fail("Relay permission denied");
        }
        prompt();
    }

    private void evaluate(String function, JSONArray args) {
        if (closed) return;
        String script = "window." + function + "(..." + args + ")";
        activity.runOnUiThread(() -> { if (!closed) web.evaluateJavascript(script, null); });
    }

    private void httpResult(String id, int status, String headers, String text, String error) {
        evaluate("karasFetchResult", new JSONArray().put(id).put(status).put(headers).put(text).put(error));
    }

    private void event(String id, String type, String text, int code) {
        evaluate("karasSocketEvent", new JSONArray().put(id).put(type).put(text).put(code));
    }

    private void socketFailure(String id, String error) {
        event(id, "error", error, 0);
        event(id, "close", "", 1006);
    }

    private final class Transfer extends WebSocketListener implements Callback {
        final String id, key, origin;
        final Request request;
        final boolean ws;
        volatile Call call;
        volatile WebSocket socket;

        Transfer(String id, Request request, boolean ws) {
            this.id = id;
            this.request = request;
            this.ws = ws;
            key = (ws ? "ws:" : "http:") + id;
            HttpUrl url = request.url();
            origin = url.scheme() + "://" + (url.host().contains(":") ? "[" + url.host() + "]" : url.host()) + ":" + url.port();
        }

        boolean active() { return active.get(key) == this; }

        synchronized void connect() {
            if (!active() || closed) return;
            if (ws) socket = client.newWebSocket(request, this);
            else {
                call = client.newCall(request);
                call.enqueue(this);
            }
        }

        synchronized void fail(String error) {
            if (!active.remove(key, this)) return;
            if (call != null) call.cancel();
            if (socket != null) socket.cancel();
            if (ws) socketFailure(id, error);
            else httpResult(id, 0, "{}", "", error);
        }

        @Override public void onFailure(Call call, IOException e) { fail("Relay request failed"); }

        @Override public void onResponse(Call call, Response response) {
            try (Response result = response) {
                if (result.isRedirect()) { fail("Relay redirects are blocked"); return; }
                if (result.body().source().request(MAX_RESPONSE + 1)) { fail("Relay response too large"); return; }
                JSONObject headers = new JSONObject();
                for (String name : result.headers().names()) {
                    if (!name.equalsIgnoreCase("Set-Cookie")) headers.put(name, result.header(name));
                }
                String text = result.body().string();
                if (active.remove(key, this)) httpResult(id, result.code(), headers.toString(), text, "");
            } catch (IOException | JSONException e) {
                fail("Invalid relay response");
            }
        }

        @Override public void onOpen(WebSocket ws, Response response) {
            if (active()) event(id, "open", "", 0);
        }

        @Override public void onMessage(WebSocket ws, String message) {
            if (active()) event(id, "message", message, 0);
        }

        @Override public void onMessage(WebSocket ws, ByteString bytes) {
            if (active()) event(id, "binary", bytes.base64(), 0);
        }

        @Override public void onClosing(WebSocket ws, int code, String reason) {
            ws.close(1000, null);
        }

        @Override public void onClosed(WebSocket ws, int code, String reason) {
            if (active.remove(key, this)) event(id, "close", reason, code);
        }

        @Override public void onFailure(WebSocket ws, Throwable error, Response response) {
            fail("WebSocket connection failed");
        }
    }

    void close() {
        closed = true;
        if (dialog != null) dialog.dismiss();
        waiting.clear();
        for (Transfer transfer : active.values()) transfer.fail("Closed");
        client.connectionPool().evictAll();
    }
}
