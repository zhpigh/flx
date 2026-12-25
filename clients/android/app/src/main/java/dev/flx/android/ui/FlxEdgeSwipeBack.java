// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.view.MotionEvent;
import android.view.VelocityTracker;

/**
 * iOS `UINavigationController`-grade interactive follow-finger edge swipe-back detector
 * supporting both left-edge (swipe right) and right-edge (swipe left in 3-button nav mode):
 * - 1:1 follow-finger drag progress `p = clamp(|dx| / screenW, 0..1)`
 * - Parallax underlay `-0.28 * screenW * (1 - p)` and dynamic dim scrim `0.22 * (1 - p)`
 * - Commit pop on release iff `p >= 0.35f || flingVelocity >= 1100 px/s`; otherwise spring back.
 */
public final class FlxEdgeSwipeBack {
    public static final float COMMIT_PROGRESS_THRESHOLD = 0.35f;
    public static final float COMMIT_VELOCITY_PX_PER_SEC = 1100f;
    public static final float UNDERLAY_PARALLAX_FACTOR = 0.28f;
    public static final float MAX_SCRIM_ALPHA = 0.22f;

    private final int edgeZonePx;
    private final int touchSlopPx;
    private final int triggerDxPx;
    private float downX;
    private float downY;
    private int edgeMode; // 0 = none, 1 = left edge -> swipe right, 2 = right edge -> swipe left
    private boolean dragging;
    private boolean consumed;
    private VelocityTracker velocityTracker;

    FlxEdgeSwipeBack(Context ctx) {
        this.edgeZonePx = FlxUiKit.dp(ctx, 32);
        this.touchSlopPx = FlxUiKit.dp(ctx, 8);
        this.triggerDxPx = FlxUiKit.dp(ctx, 64);
    }

    boolean isDragging() { return dragging; }

    /** Dispatches interactive swipe-back from `Activity.dispatchTouchEvent`, sending one ACTION_CANCEL on drag lock. */
    boolean dispatchActivityTouch(
        MotionEvent ev, int screenWidthPx, boolean canGoBack, FlxNavTransitionHost host,
        Runnable onCommit, java.util.function.Consumer<MotionEvent> sendCancel
    ) {
        if (host == null) return false;
        boolean was = dragging;
        boolean handled = onInteractiveTouchEvent(ev, screenWidthPx, canGoBack, host, onCommit);
        if (!was && dragging && sendCancel != null) {
            MotionEvent c = MotionEvent.obtain(ev);
            c.setAction(MotionEvent.ACTION_CANCEL);
            sendCancel.accept(c);
            c.recycle();
        }
        return handled;
    }

    /**
     * Interactive 1:1 follow-finger swipe-back hook for pushed subpages / activities.
     * Returns true when the touch stream is claimed by the interactive swipe-back gesture.
     */
    boolean onInteractiveTouchEvent(
        MotionEvent ev, int screenWidthPx, boolean canGoBack, FlxNavTransitionHost host, Runnable onCommit
    ) {
        if (ev == null || host == null) return false;
        int action = ev.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            resetTracking();
            if (!canGoBack || screenWidthPx <= 0 || host.isAnimating()) return false;
            downX = ev.getRawX();
            downY = ev.getRawY();
            if (downX <= edgeZonePx) edgeMode = 1;
            else if (downX >= screenWidthPx - edgeZonePx) edgeMode = 2;
            if (edgeMode != 0) {
                velocityTracker = VelocityTracker.obtain();
                addRawVelocityEvent(ev);
            }
            return false;
        }
        if (edgeMode == 0) return false;
        addRawVelocityEvent(ev);

        if (action == MotionEvent.ACTION_MOVE) {
            float dx = ev.getRawX() - downX;
            float dy = Math.abs(ev.getRawY() - downY);
            float inwardDx = edgeMode == 1 ? dx : -dx;
            if (!dragging) {
                if (dy > touchSlopPx * 1.6f && dy > Math.abs(inwardDx)) {
                    resetTracking();
                    return false;
                }
                if (inwardDx > touchSlopPx && inwardDx > dy * 1.15f) {
                    dragging = true;
                    host.beginInteractiveDrag();
                } else {
                    return false;
                }
            }
            float p = computeProgress(inwardDx, screenWidthPx);
            host.applyProgress(p);
            return true;
        }

        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
            boolean wasDragging = dragging;
            float inwardDx = edgeMode == 1 ? (ev.getRawX() - downX) : (downX - ev.getRawX());
            float p = computeProgress(inwardDx, screenWidthPx);
            float vPop = 0f;
            if (velocityTracker != null) {
                velocityTracker.computeCurrentVelocity(1000);
                float vx = velocityTracker.getXVelocity();
                vPop = edgeMode == 1 ? vx : -vx;
            }
            resetTracking();
            if (wasDragging) {
                boolean commit = action == MotionEvent.ACTION_UP && shouldCommitPop(p, vPop);
                host.animateSettle(commit, onCommit);
                return true;
            }
            return false;
        }
        return dragging;
    }

    /** Threshold fallback for simple modal dialogs (`FlxUiBars`). */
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

    private void addRawVelocityEvent(MotionEvent ev) {
        if (velocityTracker == null) return;
        MotionEvent copy = MotionEvent.obtain(ev);
        copy.setLocation(ev.getRawX(), ev.getRawY());
        velocityTracker.addMovement(copy);
        copy.recycle();
    }

    private void resetTracking() {
        edgeMode = 0;
        dragging = false;
        if (velocityTracker != null) {
            velocityTracker.recycle();
            velocityTracker = null;
        }
    }

    public static float clampProgress(float raw) {
        return Math.max(0f, Math.min(1f, raw));
    }

    public static float computeProgress(float inwardDxPx, int screenWidthPx) {
        if (screenWidthPx <= 0) return 0f;
        return clampProgress(inwardDxPx / (float) screenWidthPx);
    }

    public static float computeUnderlayTranslationX(float progress, int screenWidthPx) {
        float p = clampProgress(progress);
        return -UNDERLAY_PARALLAX_FACTOR * screenWidthPx * (1f - p);
    }

    public static float computeScrimAlpha(float progress) {
        float p = clampProgress(progress);
        return MAX_SCRIM_ALPHA * (1f - p);
    }

    public static boolean shouldCommitPop(float progress, float inwardVelocityPxPerSec) {
        return progress >= COMMIT_PROGRESS_THRESHOLD || inwardVelocityPxPerSec >= COMMIT_VELOCITY_PX_PER_SEC;
    }

    public static boolean shouldTriggerForTest(float startX, float endX, float startY, float endY, int screenW, int edgePx, int triggerPx) {
        float dx = endX - startX;
        float dy = Math.abs(endY - startY);
        if (startX <= edgePx && dx > triggerPx && dx > dy * 1.4f) return true;
        return startX >= screenW - edgePx && dx < -triggerPx && (-dx) > dy * 1.4f;
    }
}
