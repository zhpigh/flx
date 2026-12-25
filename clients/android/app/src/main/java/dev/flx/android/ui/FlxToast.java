// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.content.ContextWrapper;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.widget.FrameLayout;
import android.widget.TextView;
import java.lang.ref.WeakReference;

/**
 * Logo-free sleek monochrome capsule / rounded in-app Toast overlay (`FlxToast`):
 * - Replaces Android 12+ system `Toast.makeText(...)` which injects the app launcher icon.
 * - Single-line text: full capsule (`radius = 999dp`, compact ~34dp, padding `14dp x 7dp`, `12.5sp` medium).
 * - Multi-line text (`lineCount > 1`): rounded rectangle (`radius = 14dp`, padding `14dp x 9dp`, `maxWidth = 84%`).
 * - Monochrome high-contrast (Light `#1A1A1A` fill + `#F5F5F5` text; Dark `#262626` fill + `#F5F5F5` text + `1px` border).
 * - Centered above the 4-tab bar + 3-button nav bar (`WindowInsets` safe); 140ms fade+slide-up enter, 160ms fade-out after 2s.
 */
public final class FlxToast {
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static WeakReference<View> activeToastRef = new WeakReference<>(null);
    private static Runnable activeDismissTask;

    private FlxToast() { }

    public static void show(Context ctx, String message) {
        show(null, ctx, message);
    }

    public static void show(Dialog anchorDialog, Context ctx, String message) {
        if (ctx == null || message == null || message.trim().isEmpty()) return;
        final String text = message.trim();
        Runnable task = () -> showOnMain(anchorDialog, ctx, text);
        if (Looper.myLooper() == Looper.getMainLooper()) {
            task.run();
        } else {
            MAIN.post(task);
        }
    }

    private static void showOnMain(Dialog anchorDialog, Context ctx, String text) {
        Activity act = unwrapActivity(ctx);
        ViewGroup host = resolveHostContainer(anchorDialog, act);
        if (host == null) return;

        dismissImmediate();

        boolean isDark = (ctx.getResources().getConfiguration().uiMode
            & android.content.res.Configuration.UI_MODE_NIGHT_MASK)
            == android.content.res.Configuration.UI_MODE_NIGHT_YES;
        if (act != null && act.getWindow() != null) {
            int bgColor = 0;
            if (host.getBackground() instanceof android.graphics.drawable.ColorDrawable) {
                bgColor = ((android.graphics.drawable.ColorDrawable) host.getBackground()).getColor();
            }
            if (bgColor != 0) {
                int lum = (Color.red(bgColor) * 299 + Color.green(bgColor) * 587 + Color.blue(bgColor) * 114) / 1000;
                isDark = lum < 128;
            }
        }

        int screenW = ctx.getResources().getDisplayMetrics().widthPixels;
        int maxW = Math.max(FlxUiKit.dp(ctx, 180), (int) (screenW * 0.84f));
        int padH = FlxUiKit.dp(ctx, 14);
        int padV1 = FlxUiKit.dp(ctx, 7);
        int padV2 = FlxUiKit.dp(ctx, 9);

        final TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(0xFFF5F5F5);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
        tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        tv.setGravity(Gravity.CENTER);
        tv.setMaxWidth(maxW);
        tv.setMinHeight(FlxUiKit.dp(ctx, 34));
        tv.setPadding(padH, padV1, padH, padV1);
        tv.setElevation(FlxUiKit.dp(ctx, 6));
        tv.setClickable(false);
        tv.setFocusable(false);
        tv.setContentDescription("flx_toast_overlay");

        final boolean darkStyle = isDark;
        tv.setBackground(buildBackground(ctx, darkStyle, false));

        int navInset = resolveBottomNavInsetPx(host, ctx);
        boolean inDialog = anchorDialog != null && anchorDialog.isShowing();
        int bottomMargin = FlxUiKit.dp(ctx, inDialog ? 28 : 82) + navInset;

        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.WRAP_CONTENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL
        );
        lp.bottomMargin = bottomMargin;
        lp.leftMargin = FlxUiKit.dp(ctx, 16);
        lp.rightMargin = FlxUiKit.dp(ctx, 16);
        tv.setLayoutParams(lp);

        tv.setAlpha(0f);
        tv.setTranslationY(FlxUiKit.dp(ctx, 8));
        host.addView(tv);
        activeToastRef = new WeakReference<>(tv);

        // Adapt radius & padding after layout if wrapped to > 1 line
        tv.post(() -> {
            if (tv.getLineCount() > 1) {
                tv.setPadding(padH, padV2, padH, padV2);
                tv.setBackground(buildBackground(ctx, darkStyle, true));
            }
        });

        tv.animate().alpha(1f).translationY(0f).setDuration(140L).start();

        activeDismissTask = () -> {
            if (activeToastRef.get() != tv) return;
            tv.animate().alpha(0f).setDuration(160L).withEndAction(() -> removeFromParent(tv)).start();
        };
        MAIN.postDelayed(activeDismissTask, 2000L);
    }

    private static GradientDrawable buildBackground(Context ctx, boolean isDark, boolean multiLine) {
        GradientDrawable gd = new GradientDrawable();
        gd.setShape(GradientDrawable.RECTANGLE);
        gd.setColor(isDark ? 0xFF262626 : 0xFF1A1A1A);
        gd.setCornerRadius(FlxUiKit.dp(ctx, multiLine ? 14 : 999));
        if (isDark) {
            gd.setStroke(Math.max(1, FlxUiKit.dp(ctx, 1)), 0x29FFFFFF);
        }
        return gd;
    }

    private static ViewGroup resolveHostContainer(Dialog anchorDialog, Activity act) {
        if (anchorDialog != null && anchorDialog.isShowing() && anchorDialog.getWindow() != null) {
            View decor = anchorDialog.getWindow().getDecorView();
            if (decor instanceof ViewGroup) return (ViewGroup) decor;
        }
        Dialog activeSheet = FlxSheets.activeDialogWindow();
        if (activeSheet != null && activeSheet.isShowing() && activeSheet.getWindow() != null) {
            View decor = activeSheet.getWindow().getDecorView();
            if (decor instanceof ViewGroup) return (ViewGroup) decor;
        }
        if (act != null && !act.isFinishing() && act.getWindow() != null) {
            View decor = act.getWindow().getDecorView();
            if (decor instanceof ViewGroup) return (ViewGroup) decor;
        }
        return null;
    }

    private static int resolveBottomNavInsetPx(View host, Context ctx) {
        try {
            if (Build.VERSION.SDK_INT >= 30 && host.getRootWindowInsets() != null) {
                int nav = host.getRootWindowInsets().getInsets(WindowInsets.Type.navigationBars()).bottom;
                if (nav > 0) return nav;
            }
        } catch (Throwable ignored) { }
        int resId = ctx.getResources().getIdentifier("navigation_bar_height", "dimen", "android");
        return resId > 0 ? ctx.getResources().getDimensionPixelSize(resId) : 0;
    }

    private static Activity unwrapActivity(Context ctx) {
        Context cur = ctx;
        int guard = 0;
        while (cur instanceof ContextWrapper && guard++ < 8) {
            if (cur instanceof Activity) return (Activity) cur;
            cur = ((ContextWrapper) cur).getBaseContext();
        }
        return cur instanceof Activity ? (Activity) cur : null;
    }

    private static void dismissImmediate() {
        if (activeDismissTask != null) {
            MAIN.removeCallbacks(activeDismissTask);
            activeDismissTask = null;
        }
        View prev = activeToastRef.get();
        activeToastRef.clear();
        if (prev != null) {
            prev.animate().cancel();
            removeFromParent(prev);
        }
    }

    private static void removeFromParent(View v) {
        if (v != null && v.getParent() instanceof ViewGroup) {
            ((ViewGroup) v.getParent()).removeView(v);
        }
    }
}
