// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.view.MotionEvent;

/**
 * In-app left-edge & right-edge swipe-back detector for Android 3-button navigation devices
 * (e.g. ColorOS/MIUI/HarmonyOS where system edge gestures are disabled).
 */
public final class FlxEdgeSwipeBack {
    private final int edgeZonePx;
    private final int triggerDxPx;
    private float downX;
    private float downY;
    private int edgeMode; // 0 = none, 1 = left edge -> swipe right, 2 = right edge -> swipe left
    private boolean consumed;

    FlxEdgeSwipeBack(Context ctx) {
        this.edgeZonePx = FlxUiKit.dp(ctx, 32);
        this.triggerDxPx = FlxUiKit.dp(ctx, 64);
    }

    /**
     * Call from `Activity.dispatchTouchEvent` or `Dialog.dispatchTouchEvent`.
     * Returns true when an edge swipe-back gesture has fired and the event should be consumed.
     */
    boolean onTouchEvent(MotionEvent ev, int screenWidthPx, boolean canGoBack, Runnable onBack) {
        if (ev == null) return false;
        int action = ev.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            consumed = false;
            edgeMode = 0;
            if (!canGoBack || screenWidthPx <= 0) return false;
            downX = ev.getRawX();
            downY = ev.getRawY();
            if (downX <= edgeZonePx) edgeMode = 1;
            else if (downX >= screenWidthPx - edgeZonePx) edgeMode = 2;
            return false;
        }
        if (consumed) {
            if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                consumed = false;
                edgeMode = 0;
            }
            return true;
        }
        if (edgeMode == 0) return false;

        if (action == MotionEvent.ACTION_MOVE) {
            float dx = ev.getRawX() - downX;
            float dy = Math.abs(ev.getRawY() - downY);
            boolean hitLeft = edgeMode == 1 && dx > triggerDxPx && dx > dy * 1.4f;
            boolean hitRight = edgeMode == 2 && dx < -triggerDxPx && (-dx) > dy * 1.4f;
            if (hitLeft || hitRight) {
                consumed = true;
                edgeMode = 0;
                if (onBack != null) onBack.run();
                return true;
            }
        } else if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
            edgeMode = 0;
        }
        return false;
    }

    public static boolean shouldTriggerForTest(float startX, float endX, float startY, float endY, int screenW, int edgePx, int triggerPx) {
        float dx = endX - startX;
        float dy = Math.abs(endY - startY);
        if (startX <= edgePx && dx > triggerPx && dx > dy * 1.4f) return true;
        return startX >= screenW - edgePx && dx < -triggerPx && (-dx) > dy * 1.4f;
    }
}
