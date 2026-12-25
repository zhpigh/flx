// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.RectF;
import android.view.View;
import android.view.animation.LinearInterpolator;

/**
 * Sleek dark monochrome viewfinder overlay for `FlxQrScannerActivity` with
 * centered square scan frame, crisp white corner brackets, and animated scan beam.
 */
final class FlxQrOverlayView extends View {
    private final Paint maskPaint = new Paint();
    private final Paint borderPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint cornerPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint beamPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF frame = new RectF();
    private float beamProgress = 0.5f;
    private ValueAnimator animator;

    FlxQrOverlayView(Context ctx) {
        super(ctx);
        maskPaint.setColor(0xA6000000);
        borderPaint.setColor(0x40FFFFFF);
        borderPaint.setStyle(Paint.Style.STROKE);
        borderPaint.setStrokeWidth(1f);
        cornerPaint.setColor(Color.WHITE);
        cornerPaint.setStyle(Paint.Style.STROKE);
        cornerPaint.setStrokeWidth(FlxUiKit.dp(ctx, 3));
        cornerPaint.setStrokeCap(Paint.Cap.ROUND);
        beamPaint.setColor(0xE0FFFFFF);
        beamPaint.setStyle(Paint.Style.STROKE);
        beamPaint.setStrokeWidth(FlxUiKit.dp(ctx, 2));
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        if (animator == null) {
            animator = ValueAnimator.ofFloat(0.06f, 0.94f);
            animator.setDuration(2200);
            animator.setRepeatCount(ValueAnimator.INFINITE);
            animator.setRepeatMode(ValueAnimator.REVERSE);
            animator.setInterpolator(new LinearInterpolator());
            animator.addUpdateListener(a -> {
                beamProgress = (float) a.getAnimatedValue();
                invalidate();
            });
            animator.start();
        }
    }

    @Override
    protected void onDetachedFromWindow() {
        if (animator != null) {
            animator.cancel();
            animator = null;
        }
        super.onDetachedFromWindow();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        int w = getWidth();
        int h = getHeight();
        if (w <= 0 || h <= 0) return;

        float boxSize = Math.min(w, h) * 0.68f;
        float left = (w - boxSize) * 0.5f;
        float top = (h - boxSize) * 0.44f;
        float right = left + boxSize;
        float bottom = top + boxSize;
        frame.set(left, top, right, bottom);

        // Dark translucent mask outside scan window
        canvas.drawRect(0, 0, w, top, maskPaint);
        canvas.drawRect(0, bottom, w, h, maskPaint);
        canvas.drawRect(0, top, left, bottom, maskPaint);
        canvas.drawRect(right, top, w, bottom, maskPaint);

        // Subtle inner frame hairline
        canvas.drawRect(frame, borderPaint);

        // Four crisp corner brackets
        float cl = boxSize * 0.11f;
        canvas.drawLine(left, top + cl, left, top, cornerPaint);
        canvas.drawLine(left, top, left + cl, top, cornerPaint);

        canvas.drawLine(right - cl, top, right, top, cornerPaint);
        canvas.drawLine(right, top, right, top + cl, cornerPaint);

        canvas.drawLine(left, bottom - cl, left, bottom, cornerPaint);
        canvas.drawLine(left, bottom, left + cl, bottom, cornerPaint);

        canvas.drawLine(right - cl, bottom, right, bottom, cornerPaint);
        canvas.drawLine(right, bottom, right, bottom - cl, cornerPaint);

        // Animated horizontal scan beam
        float beamY = top + boxSize * beamProgress;
        float inset = FlxUiKit.dp(getContext(), 10);
        canvas.drawLine(left + inset, beamY, right - inset, beamY, beamPaint);
    }
}
