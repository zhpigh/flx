// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;

/**
 * Lightweight multi-line wrapping FlowLayout for rule address/app mono tag chips
 * (matches `flx-design.html` `.sub-children` wrapping tag row without truncating to 1 line).
 */
final class FlxFlowLayout extends ViewGroup {
    private final int hGap;
    private final int vGap;

    FlxFlowLayout(Context ctx, int hGapDp, int vGapDp) {
        super(ctx);
        this.hGap = FlxUiKit.dp(ctx, hGapDp);
        this.vGap = FlxUiKit.dp(ctx, vGapDp);
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int maxW = MeasureSpec.getSize(widthMeasureSpec);
        int availW = Math.max(0, maxW - getPaddingLeft() - getPaddingRight());
        int x = 0;
        int y = getPaddingTop();
        int rowH = 0;
        int childWSpec = MeasureSpec.makeMeasureSpec(availW, MeasureSpec.AT_MOST);
        int childHSpec = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED);

        for (int i = 0; i < getChildCount(); i++) {
            View child = getChildAt(i);
            if (child.getVisibility() == GONE) continue;
            child.measure(childWSpec, childHSpec);
            int cw = child.getMeasuredWidth();
            int ch = child.getMeasuredHeight();
            if (x > 0 && x + cw > availW) {
                x = 0;
                y += rowH + vGap;
                rowH = 0;
            }
            x += cw + hGap;
            if (ch > rowH) rowH = ch;
        }
        int totalH = y + rowH + getPaddingBottom();
        setMeasuredDimension(resolveSize(maxW, widthMeasureSpec), resolveSize(totalH, heightMeasureSpec));
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        int availW = Math.max(0, (r - l) - getPaddingLeft() - getPaddingRight());
        int startX = getPaddingLeft();
        int x = 0;
        int y = getPaddingTop();
        int rowH = 0;

        for (int i = 0; i < getChildCount(); i++) {
            View child = getChildAt(i);
            if (child.getVisibility() == GONE) continue;
            int cw = child.getMeasuredWidth();
            int ch = child.getMeasuredHeight();
            if (x > 0 && x + cw > availW) {
                x = 0;
                y += rowH + vGap;
                rowH = 0;
            }
            child.layout(startX + x, y, startX + x + cw, y + ch);
            x += cw + hGap;
            if (ch > rowH) rowH = ch;
        }
    }
}
