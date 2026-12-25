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
 * Exact `flx-design.html` geometric vector icons (`navIcon` + `settingsTabIcon`).
 * Secondary icons live in `FlxIconsExtra` to stay strictly under 400 lines.
 */
public final class FlxIcons {
    public enum Kind {
        HOME, NODES, MESH, FEEDBACK, SETTINGS,
        SLIDERS, TERMINAL, SHIELD, LOG, CODE, INFO,
        POWER, CHECK, SCAN, PLUS, SPEED, REFRESH, MORE, PIN,
        CHEVRON_RIGHT, CHEVRON_DOWN, BACK, SEARCH,
        PHONE, LAPTOP, WIFI, BATTERY_BG, CAMERA, BELL,
        CLOSE, COPY, USER, AI_SPARK, WARN,
        CLIPBOARD, IMAGE, HISTORY, FLASHLIGHT, FLASHLIGHT_ON,
        PROBE, SET_EXIT, EDIT, SHARE, HELP
    }

    public static Drawable create(Kind kind, int color, int sizePx) {
        return new IconDrawable(kind, color, sizePx);
    }

    private static final class IconDrawable extends Drawable {
        private final Kind kind;
        private final int sizePx;
        private final Paint stroke = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);

        IconDrawable(Kind kind, int color, int sizePx) {
            this.kind = kind;
            this.sizePx = sizePx;
            stroke.setColor(color);
            stroke.setStyle(Paint.Style.STROKE);
            stroke.setStrokeCap(Paint.Cap.ROUND);
            stroke.setStrokeJoin(Paint.Join.ROUND);
            fill.setColor(color);
            fill.setStyle(Paint.Style.FILL);
        }

        @Override public int getIntrinsicWidth() { return sizePx; }
        @Override public int getIntrinsicHeight() { return sizePx; }

        @Override
        public void draw(Canvas c) {
            float w = getBounds().width();
            float h = getBounds().height();
            float s = Math.min(w, h);
            float ox = getBounds().left + (w - s) * 0.5f;
            float oy = getBounds().top + (h - s) * 0.5f;
            stroke.setStrokeWidth(Math.max(1.35f, (s / 24f) * 1.32f));

            switch (kind) {
                case HOME: drawHome(c, ox, oy, s); break;
                case NODES: drawGlobe(c, ox, oy, s); break;
                case MESH: drawMesh(c, ox, oy, s); break;
                case FEEDBACK: drawFeedback(c, ox, oy, s); break;
                case SETTINGS: drawGear(c, ox, oy, s); break;
                case SLIDERS: drawSliders(c, ox, oy, s); break;
                case TERMINAL: drawBareTerminal(c, ox, oy, s); break;
                case SHIELD: drawShield(c, ox, oy, s); break;
                case LOG: drawLogLines(c, ox, oy, s); break;
                case CODE: drawCodeBrackets(c, ox, oy, s); break;
                case INFO: drawInfo(c, ox, oy, s); break;
                default: FlxIconsExtra.drawExtra(kind, c, stroke, fill, ox, oy, s); break;
            }
        }

        private void drawHome(Canvas c, float ox, float oy, float s) {
            Path roof = new Path();
            roof.moveTo(ox + s * 0.17f, oy + s * 0.45f);
            roof.lineTo(ox + s * 0.50f, oy + s * 0.175f);
            roof.lineTo(ox + s * 0.83f, oy + s * 0.45f);
            c.drawPath(roof, stroke);
            Path wall = new Path();
            wall.moveTo(ox + s * 0.25f, oy + s * 0.40f);
            wall.lineTo(ox + s * 0.25f, oy + s * 0.84f);
            wall.lineTo(ox + s * 0.75f, oy + s * 0.84f);
            wall.lineTo(ox + s * 0.75f, oy + s * 0.40f);
            c.drawPath(wall, stroke);
            Path door = new Path();
            door.moveTo(ox + s * 0.42f, oy + s * 0.84f);
            door.lineTo(ox + s * 0.42f, oy + s * 0.61f);
            door.lineTo(ox + s * 0.58f, oy + s * 0.61f);
            door.lineTo(ox + s * 0.58f, oy + s * 0.84f);
            c.drawPath(door, stroke);
        }

        private void drawGlobe(Canvas c, float ox, float oy, float s) {
            c.drawCircle(ox + s * 0.50f, oy + s * 0.50f, s * 0.33f, stroke);
            c.drawOval(new RectF(ox + s * 0.35f, oy + s * 0.17f, ox + s * 0.65f, oy + s * 0.83f), stroke);
            c.drawLine(ox + s * 0.18f, oy + s * 0.50f, ox + s * 0.82f, oy + s * 0.50f, stroke);
        }

        /** Exact `navIcon('mesh')`: 3-node top-apex triangle. */
        private void drawMesh(Canvas c, float ox, float oy, float s) {
            float tx = ox + s * 0.50f, ty = oy + s * 0.25f;
            float lx = ox + s * 0.25f, ly = oy + s * 0.72f;
            float rx = ox + s * 0.75f, ry = oy + s * 0.72f;
            float r = s * 0.095f;
            c.drawLine(tx - s * 0.05f, ty + s * 0.085f, lx + s * 0.05f, ly - s * 0.085f, stroke);
            c.drawLine(tx + s * 0.05f, ty + s * 0.085f, rx - s * 0.05f, ry - s * 0.085f, stroke);
            c.drawLine(lx + r, ly, rx - r, ry, stroke);
            c.drawCircle(tx, ty, r, stroke);
            c.drawCircle(lx, ly, r, stroke);
            c.drawCircle(rx, ry, r, stroke);
        }

        /** Exact `navIcon('feedback')`: chat bubble + 2 lines. */
        private void drawFeedback(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.21f, oy + s * 0.25f);
            p.lineTo(ox + s * 0.79f, oy + s * 0.25f);
            p.quadTo(ox + s * 0.83f, oy + s * 0.25f, ox + s * 0.83f, oy + s * 0.31f);
            p.lineTo(ox + s * 0.83f, oy + s * 0.62f);
            p.quadTo(ox + s * 0.83f, oy + s * 0.68f, ox + s * 0.77f, oy + s * 0.68f);
            p.lineTo(ox + s * 0.41f, oy + s * 0.68f);
            p.lineTo(ox + s * 0.25f, oy + s * 0.82f);
            p.lineTo(ox + s * 0.25f, oy + s * 0.68f);
            p.lineTo(ox + s * 0.21f, oy + s * 0.68f);
            p.quadTo(ox + s * 0.17f, oy + s * 0.68f, ox + s * 0.17f, oy + s * 0.62f);
            p.lineTo(ox + s * 0.17f, oy + s * 0.31f);
            p.quadTo(ox + s * 0.17f, oy + s * 0.25f, ox + s * 0.21f, oy + s * 0.25f);
            c.drawPath(p, stroke);
            c.drawLine(ox + s * 0.36f, oy + s * 0.40f, ox + s * 0.64f, oy + s * 0.40f, stroke);
            c.drawLine(ox + s * 0.36f, oy + s * 0.53f, ox + s * 0.54f, oy + s * 0.53f, stroke);
        }

        /** Exact `navIcon('settings')`: 8-tooth gear + center circle. */
        private void drawGear(Canvas c, float ox, float oy, float s) {
            float cx = ox + s * 0.50f, cy = oy + s * 0.50f;
            float rIn = s * 0.23f, rOut = s * 0.335f;
            Path p = new Path();
            int teeth = 8;
            for (int i = 0; i < teeth; i++) {
                double a0 = (i * 2.0 * Math.PI / teeth) - Math.PI / 2.0;
                double a1 = a0 + 0.17;
                double a2 = a0 + (Math.PI / teeth) - 0.17;
                double a3 = a0 + (Math.PI / teeth);
                float x0 = (float) (cx + rOut * Math.cos(a0 - 0.15));
                float y0 = (float) (cy + rOut * Math.sin(a0 - 0.15));
                float x1 = (float) (cx + rOut * Math.cos(a1));
                float y1 = (float) (cy + rOut * Math.sin(a1));
                float x2 = (float) (cx + rIn * Math.cos(a2));
                float y2 = (float) (cy + rIn * Math.sin(a2));
                float x3 = (float) (cx + rIn * Math.cos(a3 + 0.15));
                float y3 = (float) (cy + rIn * Math.sin(a3 + 0.15));
                if (i == 0) p.moveTo(x0, y0); else p.lineTo(x0, y0);
                p.lineTo(x1, y1);
                p.lineTo(x2, y2);
                p.lineTo(x3, y3);
            }
            p.close();
            c.drawPath(p, stroke);
            c.drawCircle(cx, cy, s * 0.115f, stroke);
        }

        /** Exact `settingsTabIcon('general')`: 2 horizontal sliders. */
        private void drawSliders(Canvas c, float ox, float oy, float s) {
            float y1 = oy + s * 0.30f, y2 = oy + s * 0.70f;
            float r = s * 0.085f;
            float k1 = ox + s * 0.37f, k2 = ox + s * 0.63f;
            c.drawLine(ox + s * 0.17f, y1, k1 - r, y1, stroke);
            c.drawLine(k1 + r, y1, ox + s * 0.83f, y1, stroke);
            c.drawCircle(k1, y1, r, stroke);
            c.drawLine(ox + s * 0.17f, y2, k2 - r, y2, stroke);
            c.drawLine(k2 + r, y2, ox + s * 0.83f, y2, stroke);
            c.drawCircle(k2, y2, r, stroke);
        }

        /** Exact `settingsTabIcon('cliMcp')`: bare `>_` prompt. */
        private void drawBareTerminal(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.17f, oy + s * 0.22f);
            p.lineTo(ox + s * 0.42f, oy + s * 0.46f);
            p.lineTo(ox + s * 0.17f, oy + s * 0.70f);
            c.drawPath(p, stroke);
            c.drawLine(ox + s * 0.50f, oy + s * 0.78f, ox + s * 0.83f, oy + s * 0.78f, stroke);
        }

        private void drawShield(Canvas c, float ox, float oy, float s) {
            Path p = new Path();
            p.moveTo(ox + s * 0.50f, oy + s * 0.14f);
            p.lineTo(ox + s * 0.79f, oy + s * 0.26f);
            p.lineTo(ox + s * 0.79f, oy + s * 0.49f);
            p.quadTo(ox + s * 0.79f, oy + s * 0.75f, ox + s * 0.50f, oy + s * 0.87f);
            p.quadTo(ox + s * 0.21f, oy + s * 0.75f, ox + s * 0.21f, oy + s * 0.49f);
            p.lineTo(ox + s * 0.21f, oy + s * 0.26f);
            p.close();
            c.drawPath(p, stroke);
        }

        /** Exact `settingsTabIcon('logs')`: 3 left-aligned lines. */
        private void drawLogLines(Canvas c, float ox, float oy, float s) {
            c.drawLine(ox + s * 0.17f, oy + s * 0.26f, ox + s * 0.83f, oy + s * 0.26f, stroke);
            c.drawLine(ox + s * 0.17f, oy + s * 0.50f, ox + s * 0.83f, oy + s * 0.50f, stroke);
            c.drawLine(ox + s * 0.17f, oy + s * 0.74f, ox + s * 0.58f, oy + s * 0.74f, stroke);
        }

        /** Exact `settingsTabIcon('advanced')`: `< >` code brackets. */
        private void drawCodeBrackets(Canvas c, float ox, float oy, float s) {
            Path l = new Path();
            l.moveTo(ox + s * 0.36f, oy + s * 0.26f);
            l.lineTo(ox + s * 0.12f, oy + s * 0.50f);
            l.lineTo(ox + s * 0.36f, oy + s * 0.74f);
            c.drawPath(l, stroke);
            Path r = new Path();
            r.moveTo(ox + s * 0.64f, oy + s * 0.26f);
            r.lineTo(ox + s * 0.88f, oy + s * 0.50f);
            r.lineTo(ox + s * 0.64f, oy + s * 0.74f);
            c.drawPath(r, stroke);
        }

        private void drawInfo(Canvas c, float ox, float oy, float s) {
            c.drawCircle(ox + s * 0.50f, oy + s * 0.50f, s * 0.36f, stroke);
            c.drawLine(ox + s * 0.50f, oy + s * 0.46f, ox + s * 0.50f, oy + s * 0.68f, stroke);
            c.drawCircle(ox + s * 0.50f, oy + s * 0.33f, Math.max(1.5f, s * 0.036f), fill);
        }

        @Override public void setAlpha(int alpha) { stroke.setAlpha(alpha); fill.setAlpha(alpha); }
        @Override public void setColorFilter(ColorFilter cf) { stroke.setColorFilter(cf); fill.setColorFilter(cf); }
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }
}
