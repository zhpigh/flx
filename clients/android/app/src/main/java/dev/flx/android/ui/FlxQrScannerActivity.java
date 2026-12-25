// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.SurfaceTexture;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.TextureView;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.window.OnBackInvokedDispatcher;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.qr.FlxQrDecoder;
import java.io.InputStream;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Built-in native Android QR scanner activity (pure Apache-2.0 Camera2 + `FlxQrDecoder`).
 * Supports live camera preview decoding, flashlight toggle, and gallery QR image decoding.
 */
public final class FlxQrScannerActivity extends Activity {
    public static final String EXTRA_MODE = "flx_scan_mode";       // "any" | "proxy" | "pair"
    public static final String EXTRA_RESULT = "SCAN_RESULT";
    private static final int REQ_CAMERA = 2001;
    private static final int REQ_GALLERY = 2002;

    private TextureView previewView;
    private View permissionOverlay;
    private FrameLayout torchBtn;
    private ImageView torchIcon;
    private FlxQrCameraController cameraController;
    private FlxEdgeSwipeBack swipeBack;
    private FlxNavTransitionHost navHost;
    private String scanMode = "any";
    private FlxStrings strings;
    private final AtomicBoolean delivered = new AtomicBoolean(false);

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        FlxStateStore store = new FlxStateStore(this);
        strings = FlxStrings.resolve(store.getLocaleId());
        String m = getIntent() != null ? getIntent().getStringExtra(EXTRA_MODE) : null;
        if (m != null && !m.isEmpty()) scanMode = m;

        Window w = getWindow();
        if (w != null) {
            w.setStatusBarColor(Color.BLACK);
            w.setNavigationBarColor(Color.BLACK);
        }
        swipeBack = new FlxEdgeSwipeBack(this);
        if (Build.VERSION.SDK_INT >= 33) getOnBackInvokedDispatcher().registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::dismissAnimated);
        navHost = new FlxNavTransitionHost(this, null, buildContentView(), Color.BLACK);
        setContentView(navHost);
        navHost.animatePush();
        cameraController = new FlxQrCameraController(this, previewView,
            payload -> runOnUiThread(() -> deliverScanResult(payload)));

        if (hasCameraPermission()) {
            cameraController.startThread();
        } else {
            showPermissionOverlay(true);
            requestPermissions(new String[]{Manifest.permission.CAMERA}, REQ_CAMERA);
        }
    }

    private View buildContentView() {
        FlxPalette dark = FlxPalette.DARK;
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);

        previewView = new TextureView(this);
        previewView.setLayoutParams(new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT
        ));
        previewView.setSurfaceTextureListener(surfaceListener);
        root.addView(previewView);

        FlxQrOverlayView overlay = new FlxQrOverlayView(this);
        overlay.setLayoutParams(new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT
        ));
        root.addView(overlay);

        LinearLayout topBar = buildTopBar();
        int initTop = FlxUiBars.resolveStatusBarHeightPx(this);
        int initBot = FlxUiBars.resolveNavBarInsetPx(this);
        topBar.setPadding(FlxUiKit.dp(this, 12), initTop + FlxUiKit.dp(this, 10), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 10));
        root.addView(topBar);

        LinearLayout botBar = buildBottomBar();
        botBar.setPadding(FlxUiKit.dp(this, 20), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 20), initBot + FlxUiKit.dp(this, 36));
        root.addView(botBar);

        permissionOverlay = buildPermissionOverlay(dark);
        permissionOverlay.setVisibility(View.GONE);
        root.addView(permissionOverlay);

        root.setOnApplyWindowInsetsListener((v, insets) -> {
            int topInset = initTop;
            int botInset = initBot;
            if (Build.VERSION.SDK_INT >= 30) {
                topInset = Math.max(insets.getInsets(WindowInsets.Type.statusBars()).top, initTop);
                botInset = Math.max(insets.getInsets(WindowInsets.Type.navigationBars()).bottom, initBot);
            } else {
                @SuppressWarnings("deprecation") int st = insets.getSystemWindowInsetTop();
                @SuppressWarnings("deprecation") int nb = insets.getSystemWindowInsetBottom();
                topInset = Math.max(st, initTop);
                botInset = Math.max(nb, initBot);
            }
            topBar.setPadding(FlxUiKit.dp(this, 12), topInset + FlxUiKit.dp(this, 10), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 10));
            botBar.setPadding(FlxUiKit.dp(this, 20), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 20), botInset + FlxUiKit.dp(this, 36));
            return insets;
        });
        return root;
    }

    @Override public boolean dispatchTouchEvent(MotionEvent ev) {
        if (swipeBack != null && swipeBack.dispatchActivityTouch(ev, getResources().getDisplayMetrics().widthPixels, true, navHost, this::finishWithoutTransition, super::dispatchTouchEvent)) return true;
        return super.dispatchTouchEvent(ev);
    }
    @SuppressWarnings("deprecation") @Override public void onBackPressed() { dismissAnimated(); }
    private void dismissAnimated() { if (navHost != null) navHost.animatePop(this::finishWithoutTransition); else finishWithoutTransition(); }
    @SuppressWarnings("deprecation") private void finishWithoutTransition() { finish(); overridePendingTransition(0, 0); }

    private LinearLayout buildTopBar() {
        LinearLayout topBar = new LinearLayout(this);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 12));
        topBar.setLayoutParams(new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.TOP
        ));

        LinearLayout backBtn = new LinearLayout(this);
        backBtn.setOrientation(LinearLayout.HORIZONTAL);
        backBtn.setGravity(Gravity.CENTER_VERTICAL);
        backBtn.setBackground(FlxUiKit.roundedRect(this, 0x66000000, 0x33FFFFFF, 16));
        backBtn.setPadding(FlxUiKit.dp(this, 10), FlxUiKit.dp(this, 6), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 6));
        backBtn.setOnClickListener(v -> dismissAnimated());
        ImageView bIc = new ImageView(this);
        bIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.BACK, Color.WHITE, FlxUiKit.dp(this, 16)));
        bIc.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(this, 16), FlxUiKit.dp(this, 16)));
        backBtn.addView(bIc);
        TextView backTv = new TextView(this);
        backTv.setText(strings.t("common.back"));
        backTv.setTextColor(Color.WHITE);
        backTv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        backBtn.addView(backTv);
        topBar.addView(backBtn);

        TextView title = new TextView(this);
        title.setText(isZh() ? "\u626B\u63CF\u4E8C\u7EF4\u7801" : "Scan QR Code");
        title.setTextColor(Color.WHITE);
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        title.setGravity(Gravity.CENTER);
        title.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        topBar.addView(title);

        TextView albumBtn = new TextView(this);
        albumBtn.setText(isZh() ? "\u76F8\u518C" : "Album");
        albumBtn.setTextColor(Color.WHITE);
        albumBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        albumBtn.setBackground(FlxUiKit.roundedRect(this, 0x66000000, 0x33FFFFFF, 16));
        albumBtn.setPadding(FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 6), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 6));
        albumBtn.setOnClickListener(v -> openGalleryPicker());
        topBar.addView(albumBtn);
        return topBar;
    }

    private LinearLayout buildBottomBar() {
        LinearLayout botBar = new LinearLayout(this);
        botBar.setOrientation(LinearLayout.VERTICAL);
        botBar.setGravity(Gravity.CENTER_HORIZONTAL);
        botBar.setPadding(FlxUiKit.dp(this, 20), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 20), FlxUiKit.dp(this, 28));
        botBar.setLayoutParams(new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM
        ));

        TextView hint = new TextView(this);
        hint.setText(resolveScanHint());
        hint.setTextColor(0xCCFFFFFF);
        hint.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        hint.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams hLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        hLp.bottomMargin = FlxUiKit.dp(this, 16);
        hint.setLayoutParams(hLp);
        botBar.addView(hint);

        int btnSz = FlxUiKit.dp(this, 52);
        torchBtn = new FrameLayout(this);
        torchBtn.setLayoutParams(new LinearLayout.LayoutParams(btnSz, btnSz));
        torchBtn.setContentDescription(isZh() ? "\u624B\u7535\u7B52" : "Flashlight");
        torchIcon = new ImageView(this);
        int icSz = FlxUiKit.dp(this, 22);
        torchIcon.setLayoutParams(new FrameLayout.LayoutParams(icSz, icSz, Gravity.CENTER));
        torchBtn.addView(torchIcon);
        applyTorchStyle(false);
        torchBtn.setOnClickListener(v -> {
            if (cameraController == null) return;
            applyTorchStyle(cameraController.toggleTorch());
        });
        botBar.addView(torchBtn);
        return botBar;
    }

    private void applyTorchStyle(boolean on) {
        GradientDrawable circle = new GradientDrawable();
        circle.setShape(GradientDrawable.OVAL);
        circle.setColor(on ? Color.WHITE : 0x55000000);
        circle.setStroke(FlxUiKit.hairlinePx(this), on ? Color.WHITE : 0x44FFFFFF);
        torchBtn.setBackground(circle);
        torchIcon.setImageDrawable(FlxIcons.create(
            on ? FlxIcons.Kind.FLASHLIGHT_ON : FlxIcons.Kind.FLASHLIGHT,
            on ? 0xFF111111 : Color.WHITE,
            FlxUiKit.dp(this, 22)
        ));
    }

    private View buildPermissionOverlay(FlxPalette dark) {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setGravity(Gravity.CENTER);
        box.setBackgroundColor(0xE60A0A0A);
        box.setPadding(FlxUiKit.dp(this, 28), FlxUiKit.dp(this, 28), FlxUiKit.dp(this, 28), FlxUiKit.dp(this, 28));
        box.setLayoutParams(new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT
        ));

        TextView title = FlxUiKit.heading(this, dark, isZh() ? "\u9700\u8981\u76F8\u673A\u6743\u9650" : "Camera Permission Needed", 16);
        title.setGravity(Gravity.CENTER);
        box.addView(title);

        TextView desc = FlxUiKit.muted(this, dark,
            isZh() ? "\u6388\u6743\u76F8\u673A\u540E\u5373\u53EF\u76F4\u63A5\u626B\u63CF\u8BA2\u9605\u6216\u914D\u5BF9\u4E8C\u7EF4\u7801\uFF0C\u4E5F\u53EF\u76F4\u63A5\u4ECE\u76F8\u518C\u9009\u62E9\u4E8C\u7EF4\u7801\u56FE\u7247\u3002"
                : "Grant camera access to scan subscription or pairing QR codes, or choose a QR image from your album.",
            12);
        desc.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        dLp.topMargin = FlxUiKit.dp(this, 8);
        dLp.bottomMargin = FlxUiKit.dp(this, 18);
        desc.setLayoutParams(dLp);
        box.addView(desc);

        TextView grant = FlxUiKit.primaryButton(this, dark, isZh() ? "\u53BB\u7CFB\u7EDF\u8BBE\u7F6E\u6388\u6743" : "Open Settings", v -> {
            try {
                startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.fromParts("package", getPackageName(), null)));
            } catch (Exception ignored) { }
        });
        LinearLayout.LayoutParams gLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        gLp.bottomMargin = FlxUiKit.dp(this, 10);
        grant.setLayoutParams(gLp);
        box.addView(grant);

        TextView pick = FlxUiKit.secondaryButton(this, dark, isZh() ? "\u4ECE\u76F8\u518C\u9009\u62E9\u4E8C\u7EF4\u7801\u56FE\u7247" : "Choose QR Image from Album",
            v -> openGalleryPicker());
        pick.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        box.addView(pick);
        return box;
    }

    private String resolveScanHint() {
        if ("pair".equals(scanMode)) {
            return isZh() ? "\u5C06\u53E6\u4E00\u53F0\u8BBE\u5907\u7684\u914D\u5BF9\u4E8C\u7EF4\u7801\u7F6E\u4E8E\u6846\u5185\u81EA\u52A8\u8BC6\u522B"
                : "Align another device's pairing QR code inside the frame";
        }
        return isZh() ? "\u5C06\u8BA2\u9605\u6216\u914D\u5BF9\u4E8C\u7EF4\u7801\u7F6E\u4E8E\u6846\u5185\u81EA\u52A8\u8BC6\u522B"
            : "Align a subscription or pairing QR code inside the frame";
    }

    private boolean isZh() { return strings != null && strings.getLang().startsWith("zh"); }

    private boolean hasCameraPermission() {
        return checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED;
    }

    private void showPermissionOverlay(boolean show) {
        if (permissionOverlay != null) permissionOverlay.setVisibility(show ? View.VISIBLE : View.GONE);
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (hasCameraPermission()) {
            showPermissionOverlay(false);
            cameraController.startThread();
            if (previewView.isAvailable()) cameraController.openCamera();
        }
    }

    @Override
    protected void onPause() {
        if (cameraController != null) {
            cameraController.closeCamera();
            cameraController.stopThread();
        }
        super.onPause();
    }

    @Override
    public void onRequestPermissionsResult(int req, String[] perms, int[] results) {
        super.onRequestPermissionsResult(req, perms, results);
        if (req == REQ_CAMERA && results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) {
            showPermissionOverlay(false);
            cameraController.startThread();
            if (previewView.isAvailable()) cameraController.openCamera();
        } else {
            showPermissionOverlay(true);
        }
    }

    private void openGalleryPicker() {
        try {
            Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            pick.addCategory(Intent.CATEGORY_OPENABLE);
            pick.setType("image/*");
            startActivityForResult(pick, REQ_GALLERY);
        } catch (Exception ignored) { }
    }

    @Override
    protected void onActivityResult(int req, int res, Intent data) {
        super.onActivityResult(req, res, data);
        if (req == REQ_GALLERY && res == RESULT_OK && data != null && data.getData() != null) {
            decodeImageUri(data.getData());
        }
    }

    private void decodeImageUri(Uri uri) {
        new Thread(() -> {
            String result = null;
            try (InputStream is = getContentResolver().openInputStream(uri)) {
                Bitmap bmp = BitmapFactory.decodeStream(is);
                if (bmp != null) {
                    result = FlxQrDecoder.decodeBitmap(bmp);
                    bmp.recycle();
                }
            } catch (Throwable ignored) { }
            final String hit = result;
            runOnUiThread(() -> {
                if (hit != null && !hit.trim().isEmpty()) {
                    deliverScanResult(hit.trim());
                } else {
                    Toast.makeText(this,
                        isZh() ? "\u672A\u5728\u56FE\u7247\u4E2D\u8BC6\u522B\u5230\u6709\u6548\u4E8C\u7EF4\u7801" : "No valid QR code found in image",
                        Toast.LENGTH_SHORT).show();
                }
            });
        }).start();
    }

    private void deliverScanResult(String payload) {
        if (!delivered.compareAndSet(false, true)) return;
        Intent out = new Intent();
        out.putExtra(EXTRA_RESULT, payload);
        out.putExtra(EXTRA_MODE, scanMode);
        setResult(RESULT_OK, out);
        dismissAnimated();
    }

    private final TextureView.SurfaceTextureListener surfaceListener = new TextureView.SurfaceTextureListener() {
        @Override public void onSurfaceTextureAvailable(SurfaceTexture st, int w, int h) { if (hasCameraPermission() && cameraController != null) cameraController.openCamera(); }
        @Override public void onSurfaceTextureSizeChanged(SurfaceTexture st, int w, int h) { }
        @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture st) { if (cameraController != null) cameraController.closeCamera(); return true; }
        @Override public void onSurfaceTextureUpdated(SurfaceTexture st) { }
    };
}
