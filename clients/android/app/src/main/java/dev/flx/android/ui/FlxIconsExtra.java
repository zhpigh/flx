// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;

/**
 * Secondary geometric vector icon draw helpers split from `FlxIcons`
 * to keep every source file strictly under the 400-line ceiling.
 */
final class FlxIconsExtra {
    private FlxIconsExtra() { }

    static void drawExtra(FlxIcons.Kind kind, Canvas c, Paint stroke, Paint fill, float ox, float oy, float s) {
        switch (kind) {
            case POWER: drawPower(c, stroke, ox, oy, s); break;
            case CHECK: drawCheck(c, stroke, ox, oy, s); break;
            case SCAN: drawScan(c, stroke, ox, oy, s); break;
            case PLUS: drawPlus(c, stroke, ox, oy, s); break;
            case SPEED: drawSpeed(c, stroke, ox, oy, s); break;
            case REFRESH: drawRefresh(c, stroke, ox, oy, s); break;
            case MORE: drawMore(c, fill, ox, oy, s); break;
            case PIN: drawPin(c, stroke, ox, oy, s); break;
            case CHEVRON_RIGHT: drawChevronRight(c, stroke, ox, oy, s); break;
            case CHEVRON_DOWN: drawChevronDown(c, stroke, ox, oy, s); break;
            case BACK: drawBack(c, stroke, ox, oy, s); break;
            case SEARCH: drawSearch(c, stroke, ox, oy, s); break;
            case PHONE: drawPhone(c, stroke, ox, oy, s); break;
            case LAPTOP: drawLaptop(c, stroke, ox, oy, s); break;
            case WIFI: drawWifi(c, stroke, fill, ox, oy, s); break;
            case BATTERY_BG: drawBatteryBg(c, stroke, ox, oy, s); break;
            case CAMERA: drawCamera(c, stroke, ox, oy, s); break;
            case BELL: drawBell(c, stroke, ox, oy, s); break;
            case CLOSE: drawClose(c, stroke, ox, oy, s); break;
            case COPY: drawCopy(c, stroke, ox, oy, s); break;
            case USER: drawUser(c, stroke, ox, oy, s); break;
            case AI_SPARK: drawSpark(c, stroke, ox, oy, s); break;
            case WARN: drawWarn(c, stroke, fill, ox, oy, s); break;
            case CLIPBOARD: drawClipboard(c, stroke, ox, oy, s); break;
            case IMAGE: drawImage(c, stroke, fill, ox, oy, s); break;
            case HISTORY: drawHistory(c, stroke, ox, oy, s); break;
            case FLASHLIGHT: drawFlashlight(c, stroke, fill, ox, oy, s, false); break;
            case FLASHLIGHT_ON: drawFlashlight(c, stroke, fill, ox, oy, s, true); break;
            case PROBE: drawProbe(c, stroke, ox, oy, s); break;
            case SET_EXIT: drawSetExit(c, stroke, ox, oy, s); break;
            case EDIT: drawEdit(c, stroke, ox, oy, s); break;
            case SHARE: drawShareUp(c, stroke, ox, oy, s); break;
            case HELP: drawHelpCircle(c, stroke, fill, ox, oy, s); break;
            default: break;
        }
    }

    private static void drawShareUp(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        c.drawLine(ox + 12f * u, oy + 4f * u, ox + 12f * u, oy + 16f * u, stroke);
        Path head = new Path();
        head.moveTo(ox + 7.5f * u, oy + 8.5f * u);
        head.lineTo(ox + 12f * u, oy + 4f * u);
        head.lineTo(ox + 16.5f * u, oy + 8.5f * u);
        c.drawPath(head, stroke);
        Path tray = new Path();
        tray.moveTo(ox + 5f * u, oy + 15.5f * u);
        tray.lineTo(ox + 5f * u, oy + 19f * u);
        tray.lineTo(ox + 19f * u, oy + 19f * u);
        tray.lineTo(ox + 19f * u, oy + 15.5f * u);
        c.drawPath(tray, stroke);
    }

    private static void drawHelpCircle(Canvas c, Paint stroke, Paint fill, float ox, float oy, float s) {
        float u = s / 24f;
        c.drawCircle(ox + 12f * u, oy + 12f * u, 9f * u, stroke);
        c.drawArc(new RectF(ox + 9f * u, oy + 7.5f * u, ox + 15f * u, oy + 12.5f * u), 185f, 225f, false, stroke);
        c.drawLine(ox + 12f * u, oy + 12.2f * u, ox + 12f * u, oy + 13.8f * u, stroke);
        c.drawCircle(ox + 12f * u, oy + 16.6f * u, Math.max(1.1f, 1.1f * u), fill);
    }

    private static void drawPower(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawArc(new RectF(ox + s * 0.18f, oy + s * 0.20f, ox + s * 0.82f, oy + s * 0.84f), -52f, 284f, false, stroke);
        c.drawLine(ox + s * 0.50f, oy + s * 0.14f, ox + s * 0.50f, oy + s * 0.48f, stroke);
    }

    private static void drawCheck(Canvas c, Paint stroke, float ox, float oy, float s) {
        Path p = new Path();
        p.moveTo(ox + s * 0.20f, oy + s * 0.52f);
        p.lineTo(ox + s * 0.41f, oy + s * 0.72f);
        p.lineTo(ox + s * 0.80f, oy + s * 0.28f);
        c.drawPath(p, stroke);
    }

    private static void drawScan(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawLine(ox + s * 0.18f, oy + s * 0.34f, ox + s * 0.18f, oy + s * 0.20f, stroke);
        c.drawLine(ox + s * 0.18f, oy + s * 0.20f, ox + s * 0.34f, oy + s * 0.20f, stroke);
        c.drawLine(ox + s * 0.66f, oy + s * 0.20f, ox + s * 0.82f, oy + s * 0.20f, stroke);
        c.drawLine(ox + s * 0.82f, oy + s * 0.20f, ox + s * 0.82f, oy + s * 0.34f, stroke);
        c.drawLine(ox + s * 0.82f, oy + s * 0.66f, ox + s * 0.82f, oy + s * 0.80f, stroke);
        c.drawLine(ox + s * 0.82f, oy + s * 0.80f, ox + s * 0.66f, oy + s * 0.80f, stroke);
        c.drawLine(ox + s * 0.34f, oy + s * 0.80f, ox + s * 0.18f, oy + s * 0.80f, stroke);
        c.drawLine(ox + s * 0.18f, oy + s * 0.80f, ox + s * 0.18f, oy + s * 0.66f, stroke);
        c.drawLine(ox + s * 0.29f, oy + s * 0.50f, ox + s * 0.71f, oy + s * 0.50f, stroke);
    }

    private static void drawPlus(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        c.drawLine(ox + 12f * u, oy + 5f * u, ox + 12f * u, oy + 19f * u, stroke);
        c.drawLine(ox + 5f * u, oy + 12f * u, ox + 19f * u, oy + 12f * u, stroke);
    }

    private static void drawSpeed(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        Path p = new Path();
        p.moveTo(ox + 13f * u, oy + 3f * u);
        p.lineTo(ox + 4f * u, oy + 13.5f * u);
        p.lineTo(ox + 11.8f * u, oy + 13.5f * u);
        p.lineTo(ox + 11f * u, oy + 21f * u);
        p.lineTo(ox + 20f * u, oy + 10.5f * u);
        p.lineTo(ox + 12.2f * u, oy + 10.5f * u);
        p.close();
        c.drawPath(p, stroke);
    }

    private static void drawRefresh(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        c.drawArc(new RectF(ox + 3.8f * u, oy + 3.8f * u, ox + 20.2f * u, oy + 20.2f * u), 0f, 315f, false, stroke);
        Path head = new Path();
        head.moveTo(ox + 20.2f * u, oy + 3.8f * u);
        head.lineTo(ox + 20.2f * u, oy + 9.2f * u);
        head.lineTo(ox + 14.8f * u, oy + 9.2f * u);
        c.drawPath(head, stroke);
    }

    private static void drawMore(Canvas c, Paint fill, float ox, float oy, float s) {
        float u = s / 24f;
        float r = Math.max(1.5f, 1.5f * u);
        c.drawCircle(ox + 5f * u, oy + 12f * u, r, fill);
        c.drawCircle(ox + 12f * u, oy + 12f * u, r, fill);
        c.drawCircle(ox + 19f * u, oy + 12f * u, r, fill);
    }

    private static void drawPin(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        c.drawLine(ox + 12f * u, oy + 4f * u, ox + 12f * u, oy + 15f * u, stroke);
        Path v = new Path();
        v.moveTo(ox + 7.5f * u, oy + 10.5f * u);
        v.lineTo(ox + 12f * u, oy + 15f * u);
        v.lineTo(ox + 16.5f * u, oy + 10.5f * u);
        c.drawPath(v, stroke);
        c.drawLine(ox + 5f * u, oy + 20f * u, ox + 19f * u, oy + 20f * u, stroke);
    }

    private static void drawProbe(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        c.drawCircle(ox + 10.5f * u, oy + 10.5f * u, 8f * u, stroke);
        c.drawLine(ox + 21f * u, oy + 21f * u, ox + 16.4f * u, oy + 16.4f * u, stroke);
        Path chk = new Path();
        chk.moveTo(ox + 7.5f * u, oy + 10.5f * u);
        chk.lineTo(ox + 9.8f * u, oy + 12.8f * u);
        chk.lineTo(ox + 13.8f * u, oy + 8.5f * u);
        c.drawPath(chk, stroke);
    }

    private static void drawSetExit(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        Path p = new Path();
        p.moveTo(ox + 3f * u, oy + 11.2f * u);
        p.lineTo(ox + 21f * u, oy + 3f * u);
        p.lineTo(ox + 12.8f * u, oy + 21f * u);
        p.lineTo(ox + 10.6f * u, oy + 13.4f * u);
        p.close();
        c.drawPath(p, stroke);
    }

    private static void drawChevronRight(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        Path p = new Path();
        p.moveTo(ox + 9f * u, oy + 6f * u);
        p.lineTo(ox + 15f * u, oy + 12f * u);
        p.lineTo(ox + 9f * u, oy + 18f * u);
        c.drawPath(p, stroke);
    }

    private static void drawChevronDown(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        Path p = new Path();
        p.moveTo(ox + 6f * u, oy + 9f * u);
        p.lineTo(ox + 12f * u, oy + 15f * u);
        p.lineTo(ox + 18f * u, oy + 9f * u);
        c.drawPath(p, stroke);
    }

    private static void drawBack(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        Path p = new Path();
        p.moveTo(ox + 15f * u, oy + 6f * u);
        p.lineTo(ox + 9f * u, oy + 12f * u);
        p.lineTo(ox + 15f * u, oy + 18f * u);
        c.drawPath(p, stroke);
    }

    private static void drawSearch(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawCircle(ox + s * 0.44f, oy + s * 0.44f, s * 0.24f, stroke);
        c.drawLine(ox + s * 0.62f, oy + s * 0.62f, ox + s * 0.82f, oy + s * 0.82f, stroke);
    }

    private static void drawPhone(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawRoundRect(new RectF(ox + s * 0.28f, oy + s * 0.14f, ox + s * 0.72f, oy + s * 0.86f), s * 0.10f, s * 0.10f, stroke);
        c.drawLine(ox + s * 0.44f, oy + s * 0.74f, ox + s * 0.56f, oy + s * 0.74f, stroke);
    }

    private static void drawLaptop(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawRoundRect(new RectF(ox + s * 0.22f, oy + s * 0.22f, ox + s * 0.78f, oy + s * 0.64f), s * 0.06f, s * 0.06f, stroke);
        c.drawLine(ox + s * 0.14f, oy + s * 0.76f, ox + s * 0.86f, oy + s * 0.76f, stroke);
    }

    private static void drawWifi(Canvas c, Paint stroke, Paint fill, float ox, float oy, float s) {
        c.drawArc(new RectF(ox + s * 0.14f, oy + s * 0.28f, ox + s * 0.86f, oy + s * 0.96f), -135f, 90f, false, stroke);
        c.drawArc(new RectF(ox + s * 0.28f, oy + s * 0.44f, ox + s * 0.72f, oy + s * 0.88f), -135f, 90f, false, stroke);
        c.drawCircle(ox + s * 0.50f, oy + s * 0.76f, Math.max(2f, s * 0.045f), fill);
    }

    private static void drawBatteryBg(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawLine(ox + s * 0.32f, oy + s * 0.20f, ox + s * 0.68f, oy + s * 0.20f, stroke);
        c.drawRoundRect(new RectF(ox + s * 0.19f, oy + s * 0.32f, ox + s * 0.81f, oy + s * 0.84f), s * 0.12f, s * 0.12f, stroke);
        c.drawArc(new RectF(ox + s * 0.38f, oy + s * 0.46f, ox + s * 0.62f, oy + s * 0.70f), 20f, 280f, false, stroke);
    }

    private static void drawCamera(Canvas c, Paint stroke, float ox, float oy, float s) {
        Path p = new Path();
        p.moveTo(ox + s * 0.17f, oy + s * 0.35f);
        p.lineTo(ox + s * 0.32f, oy + s * 0.35f);
        p.lineTo(ox + s * 0.39f, oy + s * 0.23f);
        p.lineTo(ox + s * 0.61f, oy + s * 0.23f);
        p.lineTo(ox + s * 0.68f, oy + s * 0.35f);
        p.lineTo(ox + s * 0.83f, oy + s * 0.35f);
        p.lineTo(ox + s * 0.83f, oy + s * 0.77f);
        p.lineTo(ox + s * 0.17f, oy + s * 0.77f);
        p.close();
        c.drawPath(p, stroke);
        c.drawCircle(ox + s * 0.50f, oy + s * 0.55f, s * 0.13f, stroke);
    }

    private static void drawBell(Canvas c, Paint stroke, float ox, float oy, float s) {
        Path p = new Path();
        p.moveTo(ox + s * 0.25f, oy + s * 0.66f);
        p.lineTo(ox + s * 0.25f, oy + s * 0.44f);
        p.arcTo(new RectF(ox + s * 0.25f, oy + s * 0.18f, ox + s * 0.75f, oy + s * 0.68f), 180f, 180f, false);
        p.lineTo(ox + s * 0.75f, oy + s * 0.66f);
        p.lineTo(ox + s * 0.84f, oy + s * 0.74f);
        p.lineTo(ox + s * 0.16f, oy + s * 0.74f);
        p.close();
        c.drawPath(p, stroke);
        c.drawArc(new RectF(ox + s * 0.42f, oy + s * 0.74f, ox + s * 0.58f, oy + s * 0.86f), 0f, 180f, false, stroke);
    }

    private static void drawClose(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawLine(ox + s * 0.26f, oy + s * 0.26f, ox + s * 0.74f, oy + s * 0.74f, stroke);
        c.drawLine(ox + s * 0.74f, oy + s * 0.26f, ox + s * 0.26f, oy + s * 0.74f, stroke);
    }

    private static void drawCopy(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawRoundRect(new RectF(ox + s * 0.34f, oy + s * 0.34f, ox + s * 0.82f, oy + s * 0.82f), s * 0.09f, s * 0.09f, stroke);
        Path p = new Path();
        p.moveTo(ox + s * 0.34f, oy + s * 0.64f);
        p.lineTo(ox + s * 0.22f, oy + s * 0.64f);
        p.lineTo(ox + s * 0.22f, oy + s * 0.22f);
        p.lineTo(ox + s * 0.64f, oy + s * 0.22f);
        p.lineTo(ox + s * 0.64f, oy + s * 0.34f);
        c.drawPath(p, stroke);
    }

    private static void drawUser(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawCircle(ox + s * 0.50f, oy + s * 0.34f, s * 0.14f, stroke);
        c.drawArc(new RectF(ox + s * 0.20f, oy + s * 0.56f, ox + s * 0.80f, oy + s * 1.04f), 190f, 160f, false, stroke);
    }

    private static void drawSpark(Canvas c, Paint stroke, float ox, float oy, float s) {
        Path p = new Path();
        p.moveTo(ox + s * 0.50f, oy + s * 0.18f);
        p.lineTo(ox + s * 0.58f, oy + s * 0.42f);
        p.lineTo(ox + s * 0.82f, oy + s * 0.50f);
        p.lineTo(ox + s * 0.58f, oy + s * 0.58f);
        p.lineTo(ox + s * 0.50f, oy + s * 0.82f);
        p.lineTo(ox + s * 0.42f, oy + s * 0.58f);
        p.lineTo(ox + s * 0.18f, oy + s * 0.50f);
        p.lineTo(ox + s * 0.42f, oy + s * 0.42f);
        p.close();
        c.drawPath(p, stroke);
    }

    private static void drawWarn(Canvas c, Paint stroke, Paint fill, float ox, float oy, float s) {
        Path p = new Path();
        p.moveTo(ox + s * 0.50f, oy + s * 0.20f);
        p.lineTo(ox + s * 0.84f, oy + s * 0.80f);
        p.lineTo(ox + s * 0.16f, oy + s * 0.80f);
        p.close();
        c.drawPath(p, stroke);
        c.drawLine(ox + s * 0.50f, oy + s * 0.42f, ox + s * 0.50f, oy + s * 0.58f, stroke);
        c.drawCircle(ox + s * 0.50f, oy + s * 0.69f, Math.max(1.5f, s * 0.035f), fill);
    }

    private static void drawClipboard(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawRoundRect(new RectF(ox + s * 0.22f, oy + s * 0.22f, ox + s * 0.78f, oy + s * 0.86f), s * 0.08f, s * 0.08f, stroke);
        c.drawRoundRect(new RectF(ox + s * 0.36f, oy + s * 0.14f, ox + s * 0.64f, oy + s * 0.28f), s * 0.05f, s * 0.05f, stroke);
    }

    private static void drawImage(Canvas c, Paint stroke, Paint fill, float ox, float oy, float s) {
        c.drawRoundRect(new RectF(ox + s * 0.16f, oy + s * 0.20f, ox + s * 0.84f, oy + s * 0.80f), s * 0.09f, s * 0.09f, stroke);
        c.drawCircle(ox + s * 0.36f, oy + s * 0.38f, Math.max(2f, s * 0.055f), fill);
        Path m = new Path();
        m.moveTo(ox + s * 0.22f, oy + s * 0.72f);
        m.lineTo(ox + s * 0.46f, oy + s * 0.48f);
        m.lineTo(ox + s * 0.60f, oy + s * 0.62f);
        m.lineTo(ox + s * 0.70f, oy + s * 0.52f);
        m.lineTo(ox + s * 0.80f, oy + s * 0.72f);
        c.drawPath(m, stroke);
    }

    private static void drawHistory(Canvas c, Paint stroke, float ox, float oy, float s) {
        c.drawArc(new RectF(ox + s * 0.18f, oy + s * 0.18f, ox + s * 0.82f, oy + s * 0.82f), -135f, 300f, false, stroke);
        c.drawLine(ox + s * 0.18f, oy + s * 0.22f, ox + s * 0.18f, oy + s * 0.42f, stroke);
        c.drawLine(ox + s * 0.18f, oy + s * 0.42f, ox + s * 0.38f, oy + s * 0.42f, stroke);
        c.drawLine(ox + s * 0.50f, oy + s * 0.34f, ox + s * 0.50f, oy + s * 0.52f, stroke);
        c.drawLine(ox + s * 0.50f, oy + s * 0.52f, ox + s * 0.64f, oy + s * 0.60f, stroke);
    }

    private static void drawFlashlight(Canvas c, Paint stroke, Paint fill, float ox, float oy, float s, boolean rays) {
        if (rays) {
            c.drawLine(ox + s * 0.50f, oy + s * 0.12f, ox + s * 0.50f, oy + s * 0.21f, stroke);
            c.drawLine(ox + s * 0.30f, oy + s * 0.17f, ox + s * 0.36f, oy + s * 0.24f, stroke);
            c.drawLine(ox + s * 0.70f, oy + s * 0.17f, ox + s * 0.64f, oy + s * 0.24f, stroke);
        }
        float topY = rays ? 0.30f : 0.22f;
        float neckY = rays ? 0.46f : 0.40f;
        float botY = 0.84f;
        Path p = new Path();
        p.moveTo(ox + s * 0.32f, oy + s * topY);
        p.lineTo(ox + s * 0.68f, oy + s * topY);
        p.lineTo(ox + s * 0.68f, oy + s * (topY + 0.08f));
        p.lineTo(ox + s * 0.59f, oy + s * neckY);
        p.lineTo(ox + s * 0.59f, oy + s * botY);
        p.lineTo(ox + s * 0.41f, oy + s * botY);
        p.lineTo(ox + s * 0.41f, oy + s * neckY);
        p.lineTo(ox + s * 0.32f, oy + s * (topY + 0.08f));
        p.close();
        c.drawPath(p, stroke);
        c.drawCircle(ox + s * 0.50f, oy + s * (neckY + 0.12f), Math.max(1.8f, s * 0.036f), fill);
    }

    private static void drawEdit(Canvas c, Paint stroke, float ox, float oy, float s) {
        float u = s / 24f;
        Path p = new Path();
        p.moveTo(ox + 16.5f * u, oy + 3.5f * u);
        p.lineTo(ox + 20.5f * u, oy + 7.5f * u);
        p.lineTo(ox + 8.5f * u, oy + 19.5f * u);
        p.lineTo(ox + 4.0f * u, oy + 20.0f * u);
        p.lineTo(ox + 4.5f * u, oy + 15.5f * u);
        p.close();
        c.drawPath(p, stroke);
        c.drawLine(ox + 13.5f * u, oy + 6.5f * u, ox + 17.5f * u, oy + 10.5f * u, stroke);
    }
}
