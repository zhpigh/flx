// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.RectF;
import android.graphics.drawable.Drawable;

/**
 * Minimalist geometric Canvas vector icons (zero emoji, zero external icon libraries,
 * zero raw trash can icons).
 */
public final class FlxIcons {
    public enum Kind {
        HOME,
        NODES,
        MESH,
        FEEDBACK,
        SETTINGS,
        POWER,
        CHECK
    }

    public static Drawable create(Kind kind, int color, int sizePx) {
        return new IconDrawable(kind, color, sizePx);
    }

    private static final class IconDrawable extends Drawable {
        private final Kind kind;
        private final int sizePx;
        private final Paint stroke = new Paint(Paint.ANTI_ALIAS_FLAG);

        IconDrawable(Kind kind, int color, int sizePx) {
            this.kind = kind;
            this.sizePx = sizePx;
            stroke.setColor(color);
            stroke.setStyle(Paint.Style.STROKE);
            stroke.setStrokeCap(Paint.Cap.ROUND);
            stroke.setStrokeJoin(Paint.Join.ROUND);
        }

        @Override
        public int getIntrinsicWidth() {
            return sizePx;
        }

        @Override
        public int getIntrinsicHeight() {
            return sizePx;
        }

        @Override
        public void draw(Canvas c) {
            float w = getBounds().width();
            float h = getBounds().height();
            float s = Math.min(w, h);
            float ox = getBounds().left + (w - s) * 0.5f;
            float oy = getBounds().top + (h - s) * 0.5f;
            stroke.setStrokeWidth(Math.max(2f, s * 0.085f));

            switch (kind) {
                case HOME:
                    drawPower(c, ox, oy, s);
                    break;
                case NODES:
                    drawNodes(c, ox, oy, s);
                    break;
                case MESH:
                    drawMesh(c, ox, oy, s);
                    break;
                case FEEDBACK:
                    drawFeedback(c, ox, oy, s);
                    break;
                case SETTINGS:
                    drawSettings(c, ox, oy, s);
                    break;
                case POWER:
                    drawPower(c, ox, oy, s);
                    break;
                case CHECK:
                    drawCheck(c, ox, oy, s);
                    break;
            }
        }

        private void drawPower(Canvas c, float ox, float oy, float s) {
            RectF arc = new RectF(ox + s * 0.18f, oy + s * 0.20f, ox + s * 0.82f, oy + s * 0.84f);
            c.drawArc(arc, -52f, 284f, false, stroke);
            c.drawLine(ox + s * 0.5f, oy + s * 0.14f, ox + s * 0.5f, oy + s * 0.48f, stroke);
        }

        private void drawNodes(Canvas c, float ox, float oy, float s) {
            c.drawCircle(ox + s * 0.24f, oy + s * 0.28f, s * 0.06f, stroke);
            c.drawCircle(ox + s * 0.24f, oy + s * 0.50f, s * 0.06f, stroke);
            c.drawCircle(ox + s * 0.24f, oy + s * 0.72f, s * 0.06f, stroke);
            c.drawLine(ox + s * 0.40f, oy + s * 0.28f, ox + s * 0.82f, oy + s * 0.28f, stroke);
            c.drawLine(ox + s * 0.40f, oy + s * 0.50f, ox + s * 0.82f, oy + s * 0.50f, stroke);
            c.drawLine(ox + s * 0.40f, oy + s * 0.72f, ox + s * 0.82f, oy + s * 0.72f, stroke);
        }

        private void drawMesh(Canvas c, float ox, float oy, float s) {
            float x1 = ox + s * 0.24f, y1 = oy + s * 0.28f;
            float x2 = ox + s * 0.76f, y2 = oy + s * 0.28f;
            float x3 = ox + s * 0.50f, y3 = oy + s * 0.76f;
            c.drawLine(x1 + s * 0.10f, y1, x2 - s * 0.10f, y2, stroke);
            c.drawLine(x1 + s * 0.05f, y1 + s * 0.09f, x3 - s * 0.06f, y3 - s * 0.09f, stroke);
            c.drawLine(x2 - s * 0.05f, y2 + s * 0.09f, x3 + s * 0.06f, y3 - s * 0.09f, stroke);
            c.drawCircle(x1, y1, s * 0.10f, stroke);
            c.drawCircle(x2, y2, s * 0.10f, stroke);
            c.drawCircle(x3, y3, s * 0.10f, stroke);
        }

        private void drawFeedback(Canvas c, float ox, float oy, float s) {
            RectF box = new RectF(ox + s * 0.16f, oy + s * 0.20f, ox + s * 0.84f, oy + s * 0.72f);
            c.drawRoundRect(box, s * 0.12f, s * 0.12f, stroke);
            c.drawLine(ox + s * 0.30f, oy + s * 0.72f, ox + s * 0.22f, oy + s * 0.86f, stroke);
        }

        private void drawSettings(Canvas c, float ox, float oy, float s) {
            c.drawLine(ox + s * 0.16f, oy + s * 0.32f, ox + s * 0.84f, oy + s * 0.32f, stroke);
            c.drawLine(ox + s * 0.16f, oy + s * 0.68f, ox + s * 0.84f, oy + s * 0.68f, stroke);
            c.drawCircle(ox + s * 0.36f, oy + s * 0.32f, s * 0.09f, stroke);
            c.drawCircle(ox + s * 0.64f, oy + s * 0.68f, s * 0.09f, stroke);
        }

        private void drawCheck(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.22f, oy + s * 0.52f);
            p.lineTo(ox + s * 0.42f, oy + s * 0.72f);
            p.lineTo(ox + s * 0.80f, oy + s * 0.30f);
            c.drawPath(p, stroke);
        }

        @Override
        public void setAlpha(int alpha) {
            stroke.setAlpha(alpha);
        }

        @Override
        public void setColorFilter(ColorFilter colorFilter) {
            stroke.setColorFilter(colorFilter);
        }

        @Override
        public int getOpacity() {
            return PixelFormat.TRANSLUCENT;
        }
    }
}
