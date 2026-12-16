// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.drawable.AnimatedVectorDrawable;
import android.graphics.drawable.Drawable;
import android.os.SystemClock;
import android.provider.Settings;
import android.widget.ImageView;

/**
 * SSOT §5 Youkun 420ms "Breakwater Glide" click & launch AVD micro-motion helper:
 * - Single-shot 420ms AnimatedVectorDrawable (dark & light variants).
 * - Enforces 1200ms click throttle and respects system ANIMATOR_DURATION_SCALE == 0.
 * - Zero idle CPU: returns to static drawable automatically when the AVD finishes.
 */
public final class FlxYoukunMotion {
    public static final long DURATION_MS = 420L;
    public static final long THROTTLE_MS = 1200L;

    private static long lastTriggerElapsedMs = -THROTTLE_MS;

    private FlxYoukunMotion() {}

    public static boolean isReduceMotionEnabled(Context context) {
        if (context == null) return true;
        try {
            float scale = Settings.Global.getFloat(
                context.getContentResolver(),
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1.0f
            );
            return scale <= 0.0f;
        } catch (Throwable ignored) {
            return false;
        }
    }

    public static boolean playOnce(ImageView target, boolean isDark) {
        if (target == null) return false;
        Context ctx = target.getContext();
        if (isReduceMotionEnabled(ctx)) return false;
        long now = SystemClock.elapsedRealtime();
        if (now - lastTriggerElapsedMs < THROTTLE_MS) return false;
        lastTriggerElapsedMs = now;

        String resName = isDark ? "avd_youkun_click_dark" : "avd_youkun_click_light";
        int resId = ctx.getResources().getIdentifier(resName, "drawable", ctx.getPackageName());
        if (resId == 0) return false;
        Drawable d = ctx.getDrawable(resId);
        if (d instanceof AnimatedVectorDrawable) {
            target.setImageDrawable(d);
            ((AnimatedVectorDrawable) d).start();
            return true;
        }
        return false;
    }
}
