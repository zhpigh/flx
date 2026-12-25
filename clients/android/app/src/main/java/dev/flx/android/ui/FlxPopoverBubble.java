// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorFilter;
import android.graphics.Outline;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewOutlineProvider;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.ScrollView;

/**
 * Unified Mobile Popover Chrome matching `flx-design.html` `.pop-menu`:
 * - Single seamless Path combining rounded rect (10dp) + pointing caret triangle (7dp x 14dp),
 *   filled with `p.bgCard` and stroked with true integer 1px `p.borderStrong` (zero seam line).
 * - Genuine floating drop shadow (Light `0x2E000000`, Dark `0xB8000000`) inside transparent margin.
 * - Status-bar-safe & nav-bar-safe translucent scrim View inside the Activity/Dialog root container
 *   (NEVER uses FLAG_DIM_BEHIND, so top status bar & bottom 3-button nav bar stay 100% undimmed!).
 * - Exact trigger-centered arrow alignment, auto-flip above trigger if space below is tight,
 *   and strict clearance above Android 3-button virtual navigation bar.
 */
public final class FlxPopoverBubble {
    private static PopupWindow activePopup;
    private static View activeScrim;

    private FlxPopoverBubble() { }

    static boolean isShowing() { return activePopup != null && activePopup.isShowing(); }

    static void dismissActive() {
        removeActiveScrim(false);
        PopupWindow p = activePopup;
        activePopup = null;
        if (p != null) {
            try { if (p.isShowing()) p.dismiss(); } catch (Throwable ignored) { }
        }
    }

    static PopupWindow showAnchored(
        View anchor, FlxPalette p, View content, int bubbleWidthPx, int capBodyHeightPx, boolean alignRight
    ) {
        if (anchor == null) return null;
        dismissActive();
        Context ctx = anchor.getContext();
        int screenW = ctx.getResources().getDisplayMetrics().widthPixels;
        int sideMargin = FlxUiKit.dp(ctx, 12);
        int widthPx = Math.min(bubbleWidthPx, Math.max(FlxUiKit.dp(ctx, 140), screenW - sideMargin * 2));

        int padH = FlxUiKit.dp(ctx, 14);
        int padTop = FlxUiKit.dp(ctx, 10);
        int padBot = FlxUiKit.dp(ctx, 18);
        int arrowH = FlxUiKit.dp(ctx, 7);
        int arrowW = FlxUiKit.dp(ctx, 14);
        int cornerR = FlxUiKit.dp(ctx, 10);
        int innerPad = FlxUiKit.dp(ctx, 5);

        final PopupWindow pop = new PopupWindow(widthPx + padH * 2, ViewGroup.LayoutParams.WRAP_CONTENT);
        pop.setFocusable(true);
        pop.setOutsideTouchable(true);
        pop.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
        pop.setClippingEnabled(false);
        ImageView caret = anchor.getTag() instanceof ImageView ? (ImageView) anchor.getTag() : null;
        float closedRot = anchor.getLayoutDirection() == View.LAYOUT_DIRECTION_RTL ? 180f : 0f;
        final View[] ownScrim = new View[1];
        pop.setOnDismissListener(() -> {
            if (activePopup == pop) activePopup = null;
            if (ownScrim[0] != null) { detachScrimView(ownScrim[0], true); ownScrim[0] = null; }
            if (caret != null) caret.animate().rotation(closedRot).setDuration(140).start();
        });
        activePopup = pop;

        Runnable showNow = () -> {
            Activity act = resolveActivity(ctx);
            if (act != null && (act.isFinishing() || act.isDestroyed())) return;
            if (!anchor.isAttachedToWindow() || anchor.getWindowToken() == null) return;

            int[] loc = new int[2];
            anchor.getLocationOnScreen(loc);
            int anchorLeft = loc[0];
            int anchorTop = loc[1];
            int anchorW = Math.max(1, anchor.getWidth());
            int anchorH = Math.max(1, anchor.getHeight());
            int anchorBot = anchorTop + anchorH;

            int screenH = act != null ? FlxUiBars.computeVisibleHeightPx(act)
                : ctx.getResources().getDisplayMetrics().heightPixels;
            int statusH = act != null ? FlxUiBars.resolveStatusBarHeightPx(act) : FlxUiKit.dp(ctx, 28);
            int navH = act != null ? FlxUiBars.resolveNavBarInsetPx(act) : FlxUiKit.dp(ctx, 44);
            int safeBottomY = screenH - navH - FlxUiKit.dp(ctx, 12);
            int safeTopY = statusH + FlxUiKit.dp(ctx, 8);
            int gap = FlxUiKit.dp(ctx, 2);

            int desiredLeft = alignRight ? (anchorLeft + anchorW - widthPx) : anchorLeft;
            int bubbleLeft = Math.max(sideMargin, Math.min(desiredLeft, screenW - sideMargin - widthPx));
            int arrowTipX = computeArrowTipX(anchorLeft, anchorW, bubbleLeft, widthPx, FlxUiKit.dp(ctx, 16));

            content.measure(
                View.MeasureSpec.makeMeasureSpec(Math.max(1, widthPx - 2 - innerPad * 2), View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(capBodyHeightPx, View.MeasureSpec.AT_MOST)
            );
            int desiredBodyH = Math.min(capBodyHeightPx, Math.max(FlxUiKit.dp(ctx, 40), content.getMeasuredHeight()));
            int desiredBubbleH = desiredBodyH + arrowH + innerPad * 2 + 2;

            int spaceBelow = safeBottomY - (anchorBot + gap);
            int spaceAbove = (anchorTop - gap) - safeTopY;
            boolean arrowOnTop = (spaceBelow >= Math.min(desiredBubbleH, FlxUiKit.dp(ctx, 148))) || (spaceBelow >= spaceAbove);
            int availBodyH = Math.max(FlxUiKit.dp(ctx, 88), (arrowOnTop ? spaceBelow : spaceAbove) - arrowH - innerPad * 2 - 4);
            int maxBodyH = Math.min(capBodyHeightPx, availBodyH);

            FrameLayout host = new FrameLayout(ctx);
            host.setLayerType(View.LAYER_TYPE_SOFTWARE, null);
            host.setClipChildren(false);
            host.setClipToPadding(false);
            host.setBackground(new BubbleDrawable(
                ctx, p, padH, padTop, padBot, cornerR, arrowW, arrowH, arrowTipX, arrowOnTop
            ));

            FrameLayout clipBox = new FrameLayout(ctx);
            clipBox.setOutlineProvider(new ViewOutlineProvider() {
                @Override public void getOutline(View v, Outline o) {
                    o.setRoundRect(0, 0, v.getWidth(), v.getHeight(), Math.max(1, cornerR - 1));
                }
            });
            clipBox.setClipToOutline(true);
            clipBox.setPadding(innerPad, innerPad, innerPad, innerPad);

            CappedScrollView sv = new CappedScrollView(ctx, maxBodyH);
            sv.setVerticalScrollBarEnabled(false);
            if (content.getParent() instanceof ViewGroup) ((ViewGroup) content.getParent()).removeView(content);
            sv.addView(content, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ));
            clipBox.addView(sv, new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT
            ));

            FrameLayout.LayoutParams cLp = new FrameLayout.LayoutParams(widthPx - 2, FrameLayout.LayoutParams.WRAP_CONTENT);
            cLp.leftMargin = padH + 1;
            cLp.rightMargin = padH + 1;
            cLp.topMargin = padTop + (arrowOnTop ? arrowH : 0) + 1;
            cLp.bottomMargin = padBot + (arrowOnTop ? 0 : arrowH) + 1;
            host.addView(clipBox, cLp);

            host.measure(
                View.MeasureSpec.makeMeasureSpec(widthPx + padH * 2, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(screenH, View.MeasureSpec.AT_MOST)
            );
            int measuredBubbleH = Math.max(arrowH + innerPad * 2 + 20, host.getMeasuredHeight() - padTop - padBot);
            int bubbleTop = arrowOnTop
                ? Math.min(anchorBot + gap, safeBottomY - measuredBubbleH)
                : Math.max(safeTopY, anchorTop - gap - measuredBubbleH);

            pop.setContentView(host);
            if (caret != null) caret.animate().rotation(90f).setDuration(140).start();
            try {
                ownScrim[0] = attachBodyScrim(anchor, p, statusH, navH, screenH);
                pop.showAtLocation(anchor, Gravity.NO_GRAVITY, bubbleLeft - padH, bubbleTop - padTop);
            } catch (Throwable ignored) {
                if (ownScrim[0] != null) { detachScrimView(ownScrim[0], false); ownScrim[0] = null; }
                if (caret != null) caret.setRotation(closedRot);
            }
        };

        if (anchor.isAttachedToWindow() && anchor.getWindowToken() != null) showNow.run();
        else anchor.post(showNow);
        return pop;
    }

    /**
     * Adds a translucent scrim strictly between status bar (`statusH`) and bottom nav bar (`screenH - navH`),
     * leaving the top status bar and bottom 3-button virtual nav bar 100% undimmed.
     */
    private static View attachBodyScrim(View anchor, FlxPalette p, int statusH, int navH, int screenH) {
        removeActiveScrim(false);
        View root = anchor.getRootView();
        if (root == null) return null;
        View content = root.findViewById(android.R.id.content);
        ViewGroup host = (content instanceof ViewGroup) ? (ViewGroup) content
            : ((root instanceof ViewGroup) ? (ViewGroup) root : null);
        if (host == null) return null;

        int[] hostLoc = new int[2];
        host.getLocationOnScreen(hostLoc);
        int topMargin = Math.max(0, statusH - hostLoc[1]);
        int hostBot = hostLoc[1] + host.getHeight();
        int botMargin = Math.max(0, hostBot - (screenH - navH));

        View scrim = new View(anchor.getContext());
        scrim.setBackgroundColor(p.isLightSurface ? 0x26000000 : 0x6B000000);
        scrim.setClickable(false);
        scrim.setFocusable(false);
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT
        );
        lp.topMargin = topMargin;
        lp.bottomMargin = botMargin;
        scrim.setAlpha(0f);
        host.addView(scrim, lp);
        scrim.animate().alpha(1f).setDuration(120).start();
        activeScrim = scrim;
        return scrim;
    }

    private static void removeActiveScrim(boolean animate) {
        View s = activeScrim;
        activeScrim = null;
        if (s != null) detachScrimView(s, animate);
    }

    private static void detachScrimView(View scrim, boolean animate) {
        if (activeScrim == scrim) activeScrim = null;
        if (!animate) {
            if (scrim.getParent() instanceof ViewGroup) ((ViewGroup) scrim.getParent()).removeView(scrim);
            return;
        }
        scrim.animate().alpha(0f).setDuration(100).withEndAction(() -> {
            if (scrim.getParent() instanceof ViewGroup) ((ViewGroup) scrim.getParent()).removeView(scrim);
        }).start();
    }

    private static Activity resolveActivity(Context ctx) {
        Context c = ctx;
        while (c instanceof ContextWrapper) {
            if (c instanceof Activity) return (Activity) c;
            c = ((ContextWrapper) c).getBaseContext();
        }
        return null;
    }

    /** 6dp rounded item pill background + 6dp rounded ripple mask matching `flx-design.html` `.pop-item`. */
    static Drawable itemBackground(Context ctx, FlxPalette p, boolean selected) {
        float rad = FlxUiKit.dp(ctx, 6);
        GradientDrawable content = new GradientDrawable();
        content.setColor(selected ? p.bgSidebarActive : Color.TRANSPARENT);
        content.setCornerRadius(rad);
        GradientDrawable mask = new GradientDrawable();
        mask.setColor(Color.WHITE);
        mask.setCornerRadius(rad);
        int rippleCol = p.isLightSurface ? 0x16000000 : 0x22FFFFFF;
        return new RippleDrawable(ColorStateList.valueOf(rippleCol), content, mask);
    }

    /** 1px inset hairline divider inside popover (6dp horizontal margin, never touches bubble border). */
    static View insetHairline(Context ctx, FlxPalette p) {
        View v = new View(ctx);
        v.setBackgroundColor(p.borderHairline);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, FlxUiKit.hairlinePx(ctx)
        );
        int h = FlxUiKit.dp(ctx, 6);
        int m = FlxUiKit.dp(ctx, 4);
        lp.setMargins(h, m, h, m);
        v.setLayoutParams(lp);
        return v;
    }

    /** Exact arrow tip X relative to bubble left edge, clamped within `[minInset, bubbleW - minInset]`. */
    public static int computeArrowTipX(int anchorLeft, int anchorWidth, int bubbleLeft, int bubbleWidth, int minInset) {
        int anchorCenter = anchorLeft + anchorWidth / 2;
        int rel = anchorCenter - bubbleLeft;
        int hi = Math.max(minInset, bubbleWidth - minInset);
        return Math.max(minInset, Math.min(rel, hi));
    }

    private static final class BubbleDrawable extends Drawable {
        private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint strokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final int padH, padTop, padBot, cornerR, arrowW, arrowH, arrowTipX;
        private final boolean arrowOnTop;

        BubbleDrawable(
            Context ctx, FlxPalette p, int padH, int padTop, int padBot,
            int cornerR, int arrowW, int arrowH, int arrowTipX, boolean arrowOnTop
        ) {
            this.padH = padH; this.padTop = padTop; this.padBot = padBot;
            this.cornerR = cornerR; this.arrowW = arrowW; this.arrowH = arrowH;
            this.arrowTipX = arrowTipX; this.arrowOnTop = arrowOnTop;
            fillPaint.setStyle(Paint.Style.FILL);
            fillPaint.setColor(p.bgCard);
            float shadowR = FlxUiKit.dp(ctx, p.isLightSurface ? 11 : 13);
            float shadowDy = FlxUiKit.dp(ctx, p.isLightSurface ? 4 : 5);
            fillPaint.setShadowLayer(shadowR, 0f, shadowDy, p.isLightSurface ? 0x2E000000 : 0xB8000000);
            strokePaint.setStyle(Paint.Style.STROKE);
            strokePaint.setStrokeWidth(1f); // true 1 physical pixel hairline
            strokePaint.setColor(p.borderStrong);
        }

        @Override public void draw(Canvas canvas) {
            Rect b = getBounds();
            float l = b.left + padH + 0.5f;
            float r = b.right - padH - 0.5f;
            float t = b.top + padTop + (arrowOnTop ? arrowH : 0) + 0.5f;
            float bt = b.bottom - padBot - (arrowOnTop ? 0 : arrowH) - 0.5f;
            if (r <= l + cornerR * 2 || bt <= t + cornerR * 2) return;
            float rad = Math.min(cornerR, Math.min((r - l) * 0.45f, (bt - t) * 0.45f));
            float halfW = arrowW * 0.5f;
            float tipX = Math.max(l + rad + halfW + 1f, Math.min(l + arrowTipX, r - rad - halfW - 1f));

            path.reset();
            path.moveTo(l + rad, t);
            if (arrowOnTop) {
                path.lineTo(tipX - halfW, t);
                path.lineTo(tipX, t - arrowH);
                path.lineTo(tipX + halfW, t);
            }
            path.lineTo(r - rad, t);
            path.quadTo(r, t, r, t + rad);
            path.lineTo(r, bt - rad);
            path.quadTo(r, bt, r - rad, bt);
            if (!arrowOnTop) {
                path.lineTo(tipX + halfW, bt);
                path.lineTo(tipX, bt + arrowH);
                path.lineTo(tipX - halfW, bt);
            }
            path.lineTo(l + rad, bt);
            path.quadTo(l, bt, l, bt - rad);
            path.lineTo(l, t + rad);
            path.quadTo(l, t, l + rad, t);
            path.close();

            canvas.drawPath(path, fillPaint);
            canvas.drawPath(path, strokePaint);
        }

        @Override public void setAlpha(int alpha) { fillPaint.setAlpha(alpha); strokePaint.setAlpha(alpha); }
        @Override public void setColorFilter(ColorFilter cf) { fillPaint.setColorFilter(cf); strokePaint.setColorFilter(cf); }
        @Override @SuppressWarnings("deprecation") public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    private static final class CappedScrollView extends ScrollView {
        private final int maxH;
        CappedScrollView(Context ctx, int maxH) { super(ctx); this.maxH = maxH; }
        @Override protected void onMeasure(int wSpec, int hSpec) {
            super.onMeasure(wSpec, MeasureSpec.makeMeasureSpec(maxH, MeasureSpec.AT_MOST));
        }
    }
}
