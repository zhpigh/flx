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
 * Minimalist 1.5dp geometric Canvas vector icons aligned with `flx-design.html`
 * (zero emoji, zero external icon libraries, zero raw trash can icons).
 */
public final class FlxIcons {
    public enum Kind {
        HOME,
        NODES,
        MESH,
        FEEDBACK,
        SETTINGS,
        POWER,
        CHECK,
        SCAN,
        PLUS,
        SPEED,
        REFRESH,
        CHEVRON_RIGHT,
        CHEVRON_DOWN,
        BACK,
        SEARCH,
        PHONE,
        LAPTOP,
        SHIELD,
        TERMINAL,
        LOG,
        SLIDERS,
        INFO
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
            stroke.setStrokeWidth(Math.max(2f, s * 0.082f));

            switch (kind) {
                case HOME: drawHome(c, ox, oy, s); break;
                case NODES: drawProxy(c, ox, oy, s); break;
                case MESH: drawMesh(c, ox, oy, s); break;
                case FEEDBACK: drawFeedback(c, ox, oy, s); break;
                case SETTINGS: drawSettings(c, ox, oy, s); break;
                case POWER: drawPower(c, ox, oy, s); break;
                case CHECK: drawCheck(c, ox, oy, s); break;
                case SCAN: drawScan(c, ox, oy, s); break;
                case PLUS: drawPlus(c, ox, oy, s); break;
                case SPEED: drawSpeed(c, ox, oy, s); break;
                case REFRESH: drawRefresh(c, ox, oy, s); break;
                case CHEVRON_RIGHT: drawChevronRight(c, ox, oy, s); break;
                case CHEVRON_DOWN: drawChevronDown(c, ox, oy, s); break;
                case BACK: drawBack(c, ox, oy, s); break;
                case SEARCH: drawSearch(c, ox, oy, s); break;
                case PHONE: drawPhone(c, ox, oy, s); break;
                case LAPTOP: drawLaptop(c, ox, oy, s); break;
                case SHIELD: drawShield(c, ox, oy, s); break;
                case TERMINAL: drawTerminal(c, ox, oy, s); break;
                case LOG: drawLog(c, ox, oy, s); break;
                case SLIDERS: drawSettings(c, ox, oy, s); break;
                case INFO: drawInfo(c, ox, oy, s); break;
            }
        }

        private void drawHome(Canvas c, float ox, float oy, float s) {
            Path roof = new Path();
            roof.moveTo(ox + s * 0.16f, oy + s * 0.48f);
            roof.lineTo(ox + s * 0.50f, oy + s * 0.18f);
            roof.lineTo(ox + s * 0.84f, oy + s * 0.48f);
            c.drawPath(roof, stroke);
            Path wall = new Path();
            wall.moveTo(ox + s * 0.24f, oy + s * 0.44f);
            wall.lineTo(ox + s * 0.24f, oy + s * 0.82f);
            wall.lineTo(ox + s * 0.76f, oy + s * 0.82f);
            wall.lineTo(ox + s * 0.76f, oy + s * 0.44f);
            c.drawPath(wall, stroke);
        }

        private void drawProxy(Canvas c, float ox, float oy, float s) {
            c.drawCircle(ox + s * 0.50f, oy + s * 0.50f, s * 0.34f, stroke);
            RectF mer = new RectF(ox + s * 0.34f, oy + s * 0.16f, ox + s * 0.66f, oy + s * 0.84f);
            c.drawOval(mer, stroke);
            c.drawLine(ox + s * 0.17f, oy + s * 0.50f, ox + s * 0.83f, oy + s * 0.50f, stroke);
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

        private void drawPower(Canvas c, float ox, float oy, float s) {
            RectF arc = new RectF(ox + s * 0.18f, oy + s * 0.20f, ox + s * 0.82f, oy + s * 0.84f);
            c.drawArc(arc, -52f, 284f, false, stroke);
            c.drawLine(ox + s * 0.50f, oy + s * 0.14f, ox + s * 0.50f, oy + s * 0.48f, stroke);
        }

        private void drawCheck(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.22f, oy + s * 0.52f);
            p.lineTo(ox + s * 0.42f, oy + s * 0.72f);
            p.lineTo(ox + s * 0.80f, oy + s * 0.30f);
            c.drawPath(p, stroke);
        }

        private void drawScan(Canvas c, float ox, float oy, float s) {
            c.drawLine(ox + s * 0.18f, oy + s * 0.34f, ox + s * 0.18f, oy + s * 0.20f, stroke);
            c.drawLine(ox + s * 0.18f, oy + s * 0.20f, ox + s * 0.34f, oy + s * 0.20f, stroke);
            c.drawLine(ox + s * 0.66f, oy + s * 0.20f, ox + s * 0.82f, oy + s * 0.20f, stroke);
            c.drawLine(ox + s * 0.82f, oy + s * 0.20f, ox + s * 0.82f, oy + s * 0.34f, stroke);
            c.drawLine(ox + s * 0.82f, oy + s * 0.66f, ox + s * 0.82f, oy + s * 0.80f, stroke);
            c.drawLine(ox + s * 0.82f, oy + s * 0.80f, ox + s * 0.66f, oy + s * 0.80f, stroke);
            c.drawLine(ox + s * 0.34f, oy + s * 0.80f, ox + s * 0.18f, oy + s * 0.80f, stroke);
            c.drawLine(ox + s * 0.18f, oy + s * 0.80f, ox + s * 0.18f, oy + s * 0.66f, stroke);
            c.drawLine(ox + s * 0.28f, oy + s * 0.50f, ox + s * 0.72f, oy + s * 0.50f, stroke);
        }

        private void drawPlus(Canvas c, float ox, float oy, float s) {
            c.drawLine(ox + s * 0.50f, oy + s * 0.22f, ox + s * 0.50f, oy + s * 0.78f, stroke);
            c.drawLine(ox + s * 0.22f, oy + s * 0.50f, ox + s * 0.78f, oy + s * 0.50f, stroke);
        }

        private void drawSpeed(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.54f, oy + s * 0.16f);
            p.lineTo(ox + s * 0.24f, oy + s * 0.54f);
            p.lineTo(ox + s * 0.50f, oy + s * 0.54f);
            p.lineTo(ox + s * 0.44f, oy + s * 0.84f);
            p.lineTo(ox + s * 0.76f, oy + s * 0.46f);
            p.lineTo(ox + s * 0.50f, oy + s * 0.46f);
            p.close();
            c.drawPath(p, stroke);
        }

        private void drawRefresh(Canvas c, float ox, float oy, float s) {
            RectF r = new RectF(ox + s * 0.20f, oy + s * 0.20f, ox + s * 0.80f, oy + s * 0.80f);
            c.drawArc(r, -40f, 290f, false, stroke);
            c.drawLine(ox + s * 0.72f, oy + s * 0.18f, ox + s * 0.78f, oy + s * 0.34f, stroke);
            c.drawLine(ox + s * 0.78f, oy + s * 0.34f, ox + s * 0.62f, oy + s * 0.34f, stroke);
        }

        private void drawChevronRight(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.38f, oy + s * 0.24f);
            p.lineTo(ox + s * 0.64f, oy + s * 0.50f);
            p.lineTo(ox + s * 0.38f, oy + s * 0.76f);
            c.drawPath(p, stroke);
        }

        private void drawChevronDown(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.24f, oy + s * 0.38f);
            p.lineTo(ox + s * 0.50f, oy + s * 0.64f);
            p.lineTo(ox + s * 0.76f, oy + s * 0.38f);
            c.drawPath(p, stroke);
        }

        private void drawBack(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.62f, oy + s * 0.24f);
            p.lineTo(ox + s * 0.36f, oy + s * 0.50f);
            p.lineTo(ox + s * 0.62f, oy + s * 0.76f);
            c.drawPath(p, stroke);
        }

        private void drawSearch(Canvas c, float ox, float oy, float s) {
            c.drawCircle(ox + s * 0.44f, oy + s * 0.44f, s * 0.24f, stroke);
            c.drawLine(ox + s * 0.62f, oy + s * 0.62f, ox + s * 0.82f, oy + s * 0.82f, stroke);
        }

        private void drawPhone(Canvas c, float ox, float oy, float s) {
            RectF r = new RectF(ox + s * 0.28f, oy + s * 0.14f, ox + s * 0.72f, oy + s * 0.86f);
            c.drawRoundRect(r, s * 0.10f, s * 0.10f, stroke);
            c.drawLine(ox + s * 0.44f, oy + s * 0.74f, ox + s * 0.56f, oy + s * 0.74f, stroke);
        }

        private void drawLaptop(Canvas c, float ox, float oy, float s) {
            RectF scr = new RectF(ox + s * 0.22f, oy + s * 0.22f, ox + s * 0.78f, oy + s * 0.64f);
            c.drawRoundRect(scr, s * 0.06f, s * 0.06f, stroke);
            c.drawLine(ox + s * 0.14f, oy + s * 0.76f, ox + s * 0.86f, oy + s * 0.76f, stroke);
        }

        private void drawShield(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.50f, oy + s * 0.16f);
            p.lineTo(ox + s * 0.78f, oy + s * 0.28f);
            p.lineTo(ox + s * 0.78f, oy + s * 0.52f);
            p.quadTo(ox + s * 0.78f, oy + s * 0.76f, ox + s * 0.50f, oy + s * 0.86f);
            p.quadTo(ox + s * 0.22f, oy + s * 0.76f, ox + s * 0.22f, oy + s * 0.52f);
            p.lineTo(ox + s * 0.22f, oy + s * 0.28f);
            p.close();
            c.drawPath(p, stroke);
        }

        private void drawTerminal(Canvas c, float ox, float oy, float s) {
            RectF box = new RectF(ox + s * 0.16f, oy + s * 0.22f, ox + s * 0.84f, oy + s * 0.78f);
            c.drawRoundRect(box, s * 0.10f, s * 0.10f, stroke);
            Path p = new Path();
            p.moveTo(ox + s * 0.28f, oy + s * 0.42f);
            p.lineTo(ox + s * 0.40f, oy + s * 0.52f);
            p.lineTo(ox + s * 0.28f, oy + s * 0.62f);
            c.drawPath(p, stroke);
            c.drawLine(ox + s * 0.48f, oy + s * 0.62f, ox + s * 0.68f, oy + s * 0.62f, stroke);
        }

        private void drawLog(Canvas c, float ox, float oy, float s) {
            RectF box = new RectF(ox + s * 0.22f, oy + s * 0.16f, ox + s * 0.78f, oy + s * 0.84f);
            c.drawRoundRect(box, s * 0.08f, s * 0.08f, stroke);
            c.drawLine(ox + s * 0.34f, oy + s * 0.36f, ox + s * 0.66f, oy + s * 0.36f, stroke);
            c.drawLine(ox + s * 0.34f, oy + s * 0.52f, ox + s * 0.66f, oy + s * 0.52f, stroke);
            c.drawLine(ox + s * 0.34f, oy + s * 0.68f, ox + s * 0.54f, oy + s * 0.68f, stroke);
        }

        private void drawInfo(Canvas c, float ox, float oy, float s) {
            c.drawCircle(ox + s * 0.50f, oy + s * 0.50f, s * 0.34f, stroke);
            c.drawLine(ox + s * 0.50f, oy + s * 0.46f, ox + s * 0.50f, oy + s * 0.68f, stroke);
            c.drawPoint(ox + s * 0.50f, oy + s * 0.34f, stroke);
        }

        @Override public void setAlpha(int alpha) { stroke.setAlpha(alpha); }
        @Override public void setColorFilter(ColorFilter colorFilter) { stroke.setColorFilter(colorFilter); }
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }
}
