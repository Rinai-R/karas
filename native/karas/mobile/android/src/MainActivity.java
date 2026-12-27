package cn.rinai.karas.mygo;

import android.Manifest;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.webkit.CookieManager;
import android.webkit.PermissionRequest;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.widget.FrameLayout;
import android.window.OnBackInvokedDispatcher;

import java.util.ArrayList;
import java.util.List;

public final class MainActivity extends Activity {
    private static final int CAMERA = 1;
    private static final int PICK = 2;
    private WebView web;
    private KarasMobile bridge;
    private PermissionRequest camera;
    private ValueCallback<Uri[]> picker;
    private long gesture;

    @Override protected void onCreate(Bundle savedState) {
        super.onCreate(savedState);
        boolean debug = (getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        WebView.setWebContentsDebuggingEnabled(debug);
        web = new WebView(this);
        web.setBackgroundColor(Color.BLACK);
        web.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        web.setSaveEnabled(false);
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setGeolocationEnabled(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setCacheMode(WebSettings.LOAD_NO_CACHE);
        CookieManager.getInstance().setAcceptCookie(false);
        web.setWebViewClient(new LocalAssets(getAssets(), debug));
        web.setWebChromeClient(new Chrome());
        bridge = new KarasMobile(this, web, debug);
        web.addJavascriptInterface(bridge, "KarasMobile");
        FrameLayout root = new FrameLayout(this);
        root.addView(web);
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            root.setOnApplyWindowInsetsListener((view, insets) -> {
                Insets safe = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()
                        | WindowInsets.Type.ime());
                view.setPadding(safe.left, safe.top, safe.right, safe.bottom);
                return WindowInsets.CONSUMED;
            });
        }
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::dispatchBack);
        }
        setContentView(root);
        web.loadUrl(LocalAssets.HOME);
    }

    @Override public void onBackPressed() {
        dispatchBack();
    }

    private void dispatchBack() {
        web.evaluateJavascript("window.dispatchEvent(new Event('karasback',{cancelable:true}))", result -> {
            if (!"false".equals(result)) moveTaskToBack(true);
        });
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_UP) gesture = SystemClock.uptimeMillis();
        return super.dispatchTouchEvent(event);
    }

    @Override public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.getAction() == KeyEvent.ACTION_UP && (event.getKeyCode() == KeyEvent.KEYCODE_ENTER
                || event.getKeyCode() == KeyEvent.KEYCODE_DPAD_CENTER || event.getKeyCode() == KeyEvent.KEYCODE_SPACE)) {
            gesture = SystemClock.uptimeMillis();
        }
        return super.dispatchKeyEvent(event);
    }

    private final class Chrome extends WebChromeClient {
        @Override public void onPermissionRequest(PermissionRequest request) {
            String[] resources = request.getResources();
            if (camera != null || !LocalAssets.local(request.getOrigin()) || !hasWindowFocus()
                    || gesture == 0 || SystemClock.uptimeMillis() - gesture > 4000
                    || resources.length != 1 || !PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(resources[0])) {
                request.deny();
                return;
            }
            gesture = 0;
            if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                request.grant(resources);
            } else {
                camera = request;
                requestPermissions(new String[]{Manifest.permission.CAMERA}, CAMERA);
            }
        }

        @Override public void onPermissionRequestCanceled(PermissionRequest request) {
            if (request == camera) camera = null;
        }

        @Override public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
            if (picker != null || params.getMode() == FileChooserParams.MODE_SAVE) return false;
            boolean multiple = params.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE;
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple);
            List<String> types = new ArrayList<>();
            for (String accept : params.getAcceptTypes()) {
                for (String type : accept.split(",")) {
                    if (type.contains("/")) types.add(type.trim());
                }
            }
            if (!types.isEmpty()) intent.putExtra(Intent.EXTRA_MIME_TYPES, types.toArray(new String[0]));
            try {
                picker = callback;
                startActivityForResult(intent, PICK);
                return true;
            } catch (ActivityNotFoundException unavailable) {
                picker = null;
                return false;
            }
        }
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(code, permissions, grants);
        if (code == CAMERA && camera != null) {
            if (grants.length == 1 && grants[0] == PackageManager.PERMISSION_GRANTED) {
                camera.grant(new String[]{PermissionRequest.RESOURCE_VIDEO_CAPTURE});
            } else {
                camera.deny();
            }
            camera = null;
        }
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (code != PICK || picker == null) return;
        List<Uri> selection = new ArrayList<>();
        if (result == RESULT_OK && data != null) {
            ClipData items = data.getClipData();
            int count = items == null ? 1 : items.getItemCount();
            for (int i = 0; i < count; i++) {
                Uri uri = items == null ? data.getData() : items.getItemAt(i).getUri();
                if (uri != null && "content".equals(uri.getScheme())) selection.add(uri);
            }
        }
        picker.onReceiveValue(selection.isEmpty() ? null : selection.toArray(new Uri[0]));
        picker = null;
    }

    @Override protected void onPause() {
        web.onPause();
        gesture = 0;
        super.onPause();
    }

    @Override protected void onResume() {
        super.onResume();
        web.onResume();
    }

    @Override protected void onDestroy() {
        if (camera != null) camera.deny();
        if (picker != null) picker.onReceiveValue(null);
        bridge.close();
        web.removeJavascriptInterface("KarasMobile");
        ((ViewGroup) web.getParent()).removeView(web);
        web.destroy();
        super.onDestroy();
    }
}
