// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.animation.Animator;
import android.animation.AnimatorListenerAdapter;
import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.view.View;
import android.view.animation.PathInterpolator;
import android.widget.FrameLayout;

/**
 * iOS `UINavigationController`-grade interactive transition host:
 * - Renders `underlayView` behind `foregroundView` with `-0.28 * screenW * (1 - p)` parallax
 * - Dynamic dim scrim over underlay (`alpha = 0.22 * (1 - p)`)
 * - Crisp `16dp` soft drop-shadow strip tracking the left edge of `foregroundView`
 * - Smooth `220ms` push/pop & `180ms` spring-back animations using `PathInterpolator(0.22, 1, 0.36, 1)`.
 */
final class FlxNavTransitionHost extends FrameLayout {
    static final float PARALLAX_RATIO = 0.28f;
    static final float MAX_SCRIM_ALPHA = 0.22f;
    static final long PUSH_POP_MS = 220L;
    static final long CANCEL_MS = 180L;
    private static final PathInterpolator EASE_OUT = new PathInterpolator(0.22f, 1f, 0.36f, 1f);

    private final View underlayView;
    private final View scrimView;
    private final View shadowView;
    private final View foregroundView;
    private final int shadowWidthPx;
    private ValueAnimator activeAnim;
    private float progress = 0f;
    private boolean transitionActive = false;

    FlxNavTransitionHost(Context ctx, View underlayView, View foregroundView, int fgBgColor) {
        super(ctx);
        this.underlayView = underlayView;
        this.foregroundView = foregroundView;
        this.shadowWidthPx = FlxUiKit.dp(ctx, 16);
        setClipChildren(false);
        setClipToPadding(false);

        if (underlayView != null) {
            underlayView.setVisibility(View.INVISIBLE);
            addView(underlayView, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT));
        }

        scrimView = new View(ctx);
        scrimView.setBackgroundColor(Color.BLACK);
        scrimView.setAlpha(0f);
        scrimView.setVisibility(View.INVISIBLE);
        addView(scrimView, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT));

        if (fgBgColor != Color.TRANSPARENT) {
            foregroundView.setBackgroundColor(fgBgColor);
        }
        addView(foregroundView, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT));

        shadowView = new View(ctx);
        GradientDrawable grad = new GradientDrawable(
            GradientDrawable.Orientation.LEFT_RIGHT,
            new int[]{0x00000000, 0x10000000, 0x28000000}
        );
        shadowView.setBackground(grad);
        shadowView.setVisibility(View.INVISIBLE);
        addView(shadowView, new LayoutParams(shadowWidthPx, LayoutParams.MATCH_PARENT));
    }

    boolean isAnimating() { return activeAnim != null && activeAnim.isRunning(); }
    float getProgress() { return progress; }

    void beginInteractiveDrag() {
        cancelAnimation();
        transitionActive = true;
        showTransitionLayers(true);
        applyProgress(progress);
    }

    void applyProgress(float rawP) {
        float p = FlxEdgeSwipeBack.clampProgress(rawP);
        progress = p;
        int w = resolveWidthPx();
        foregroundView.setTranslationX(p * w);
        shadowView.setTranslationX(p * w - shadowWidthPx);
        shadowView.setAlpha(Math.max(0f, 1f - p));
        if (underlayView != null) {
            underlayView.setTranslationX(FlxEdgeSwipeBack.computeUnderlayTranslationX(p, w));
        }
        scrimView.setAlpha(FlxEdgeSwipeBack.computeScrimAlpha(p));
    }

    void animatePush() {
        cancelAnimation();
        transitionActive = true;
        showTransitionLayers(true);
        applyProgress(1f);
        post(() -> {
            applyProgress(1f);
            runAnimator(1f, 0f, PUSH_POP_MS, () -> {
                transitionActive = false;
                applyProgress(0f);
                showTransitionLayers(false);
            });
        });
    }

    void animatePop(Runnable onCommitted) {
        if (isAnimating()) return;
        transitionActive = true;
        showTransitionLayers(true);
        float startP = progress;
        applyProgress(startP);
        runAnimator(startP, 1f, PUSH_POP_MS, () -> {
            transitionActive = false;
            if (onCommitted != null) onCommitted.run();
        });
    }

    void animateSettle(boolean commitPop, Runnable onCommitted) {
        cancelAnimation();
        transitionActive = true;
        showTransitionLayers(true);
        if (commitPop) {
            runAnimator(progress, 1f, PUSH_POP_MS, () -> {
                transitionActive = false;
                if (onCommitted != null) onCommitted.run();
            });
        } else {
            runAnimator(progress, 0f, CANCEL_MS, () -> {
                transitionActive = false;
                applyProgress(0f);
                showTransitionLayers(false);
            });
        }
    }

    void cancelAnimation() {
        if (activeAnim != null) {
            activeAnim.cancel();
            activeAnim = null;
        }
    }

    private void runAnimator(float from, float to, long durationMs, Runnable onEnd) {
        ValueAnimator anim = ValueAnimator.ofFloat(from, to);
        anim.setDuration(durationMs);
        anim.setInterpolator(EASE_OUT);
        anim.addUpdateListener(a -> applyProgress((Float) a.getAnimatedValue()));
        anim.addListener(new AnimatorListenerAdapter() {
            private boolean cancelled;
            @Override public void onAnimationCancel(Animator animation) { cancelled = true; }
            @Override public void onAnimationEnd(Animator animation) {
                if (activeAnim == anim) activeAnim = null;
                if (!cancelled && onEnd != null) onEnd.run();
            }
        });
        activeAnim = anim;
        anim.start();
    }

    private void showTransitionLayers(boolean show) {
        int vis = show ? View.VISIBLE : View.INVISIBLE;
        if (underlayView != null) underlayView.setVisibility(vis);
        scrimView.setVisibility(vis);
        shadowView.setVisibility(vis);
        if (!show) {
            foregroundView.setTranslationX(0f);
            if (underlayView != null) underlayView.setTranslationX(0f);
            scrimView.setAlpha(0f);
            shadowView.setAlpha(0f);
        }
    }

    private int resolveWidthPx() {
        int w = getWidth();
        if (w > 0) return w;
        return Math.max(1, getResources().getDisplayMetrics().widthPixels);
    }

    @Override
    protected void onDetachedFromWindow() {
        cancelAnimation();
        super.onDetachedFromWindow();
    }
}
