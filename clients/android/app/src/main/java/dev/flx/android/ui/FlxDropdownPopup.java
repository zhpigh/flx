// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * 1:1 `flx-design.html` `.pop-menu` anchored `PopupWindow` dropdown for ALL unified search-bar
 * filter/sort buttons and inline selectors:
 * - Rounded 10dp card bg, 1px `borderStrong`, subtle elevation, active row highlight + vector check
 * - Left-aligned for left buttons, right-aligned for right buttons, maxHeight 240dp scrollable
 * - Automatically rotates anchor caret 0->180deg while open and restores on outside-tap/back dismiss.
 */
final class FlxDropdownPopup {
    interface OnPick { void onPick(String key); }

    private FlxDropdownPopup() { }

    static void show(
        View anchor, FlxPalette p, String[] keys, String[] labels, String activeKey,
        boolean alignRight, OnPick onPick
    ) {
        show(anchor, p, keys, labels, activeKey, alignRight, onPick, null, null);
    }

    static void show(
        View anchor, FlxPalette p, String[] keys, String[] labels, String activeKey,
        boolean alignRight, OnPick onPick, String extraLabel, Runnable onExtra
    ) {
        if (anchor == null) return;
        Context ctx = anchor.getContext();
        ImageView caret = findCaret(anchor);

        LinearLayout menu = new LinearLayout(ctx);
        menu.setOrientation(LinearLayout.VERTICAL);
        menu.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderStrong, 10));
        int vPad = FlxUiKit.dp(ctx, 4);
        menu.setPadding(FlxUiKit.hairlinePx(ctx), vPad, FlxUiKit.hairlinePx(ctx), vPad);
        menu.setElevation(FlxUiKit.dp(ctx, 6));
        menu.setClipToOutline(true);

        LinearLayout list = new LinearLayout(ctx);
        list.setOrientation(LinearLayout.VERTICAL);
        int minW = Math.max(FlxUiKit.dp(ctx, 148), anchor.getWidth());

        final PopupWindow[] popRef = new PopupWindow[1];
        for (int i = 0; i < keys.length; i++) {
            final String k = keys[i];
            boolean sel = k != null && k.equals(activeKey);
            list.addView(optionRow(ctx, p, labels[i], sel, false, minW, v -> {
                if (popRef[0] != null) popRef[0].dismiss();
                if (onPick != null) onPick.onPick(k);
            }));
        }
        if (extraLabel != null && onExtra != null) {
            list.addView(FlxUiKit.hairline(ctx, p, 2));
            list.addView(optionRow(ctx, p, extraLabel, false, true, minW, v -> {
                if (popRef[0] != null) popRef[0].dismiss();
                onExtra.run();
            }));
        }

        CappedScrollView sv = new CappedScrollView(ctx, FlxUiKit.dp(ctx, 240));
        sv.addView(list, new ViewGroup.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ));
        menu.addView(sv, new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ));

        menu.measure(
            View.MeasureSpec.makeMeasureSpec(ctx.getResources().getDisplayMetrics().widthPixels - FlxUiKit.dp(ctx, 24), View.MeasureSpec.AT_MOST),
            View.MeasureSpec.makeMeasureSpec(FlxUiKit.dp(ctx, 260), View.MeasureSpec.AT_MOST)
        );
        int popW = Math.max(minW, menu.getMeasuredWidth());
        PopupWindow pop = new PopupWindow(menu, popW, ViewGroup.LayoutParams.WRAP_CONTENT, true);
        pop.setOutsideTouchable(true);
        pop.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
        pop.setElevation(FlxUiKit.dp(ctx, 6));
        pop.setOnDismissListener(() -> { if (caret != null) caret.setRotation(0f); });
        popRef[0] = pop;

        if (!anchor.isAttachedToWindow() || anchor.getWindowToken() == null) return;
        if (caret != null) caret.setRotation(180f);
        int xOff = alignRight ? (anchor.getWidth() - popW) : 0;
        try { pop.showAsDropDown(anchor, xOff, FlxUiKit.dp(ctx, 4)); }
        catch (Throwable ignored) { if (caret != null) caret.setRotation(0f); }
    }

    static LinearLayout caretButton(
        Context ctx, FlxPalette p, String label, int textSizeSp, boolean chipBg, View.OnClickListener onClick
    ) {
        LinearLayout btn = new LinearLayout(ctx);
        btn.setOrientation(LinearLayout.HORIZONTAL);
        btn.setGravity(Gravity.CENTER_VERTICAL);
        if (chipBg) {
            btn.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderStrong, 8));
            btn.setMinimumHeight(FlxUiKit.dp(ctx, 28));
            btn.setPadding(FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 7), FlxUiKit.dp(ctx, 4));
        } else {
            btn.setPadding(FlxUiKit.dp(ctx, 9), 0, FlxUiKit.dp(ctx, 7), 0);
        }

        TextView tv = new TextView(ctx);
        tv.setText(label);
        tv.setTextColor(p.textPrimary);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, textSizeSp);
        tv.setSingleLine(true);
        tv.setEllipsize(TextUtils.TruncateAt.END);
        tv.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        btn.addView(tv);

        ImageView caret = new ImageView(ctx);
        int sz = FlxUiKit.dp(ctx, 11);
        caret.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_DOWN, p.textMuted, sz));
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(sz, sz);
        cLp.setMarginStart(FlxUiKit.dp(ctx, 4));
        caret.setLayoutParams(cLp);
        btn.addView(caret);
        btn.setTag(caret);
        if (onClick != null) btn.setOnClickListener(onClick);
        return btn;
    }

    private static ImageView findCaret(View anchor) {
        Object tag = anchor.getTag();
        return tag instanceof ImageView ? (ImageView) tag : null;
    }

    private static View optionRow(
        Context ctx, FlxPalette p, String label, boolean selected, boolean muted, int minW, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumWidth(minW);
        row.setMinimumHeight(FlxUiKit.dp(ctx, 36));
        row.setBackgroundColor(selected ? p.bgSidebarActive : Color.TRANSPARENT);
        row.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 7), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 7));
        row.setOnClickListener(onClick);

        TextView tv = FlxUiKit.label(ctx, p, label, 13, muted);
        if (selected) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        tv.setSingleLine(true);
        tv.setEllipsize(TextUtils.TruncateAt.END);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(tv);

        if (selected) {
            ImageView chk = new ImageView(ctx);
            int sz = FlxUiKit.dp(ctx, 14);
            chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, sz));
            LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(sz, sz);
            cLp.setMarginStart(FlxUiKit.dp(ctx, 8));
            chk.setLayoutParams(cLp);
            row.addView(chk);
        }
        return row;
    }

    private static final class CappedScrollView extends ScrollView {
        private final int maxH;
        CappedScrollView(Context ctx, int maxH) { super(ctx); this.maxH = maxH; }
        @Override protected void onMeasure(int wSpec, int hSpec) {
            super.onMeasure(wSpec, MeasureSpec.makeMeasureSpec(maxH, MeasureSpec.AT_MOST));
        }
    }
}
