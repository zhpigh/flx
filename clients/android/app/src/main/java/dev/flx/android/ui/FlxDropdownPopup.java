// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.TextView;

/**
 * 1:1 `flx-design.html` `.pop-menu` anchored `PopupWindow` dropdown for ALL unified search-bar
 * filter/sort buttons, inline selectors, and `⋯` More menus — backed by `FlxPopoverBubble`
 * (seamless pointing arrow, soft floating shadow, full-screen backdrop scrim).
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
        LinearLayout list = new LinearLayout(ctx);
        list.setOrientation(LinearLayout.VERTICAL);
        int minW = Math.max(FlxUiKit.dp(ctx, 152), anchor.getWidth());

        final PopupWindow[] popRef = new PopupWindow[1];
        for (int i = 0; i < keys.length; i++) {
            final String k = keys[i];
            boolean sel = k != null && k.equals(activeKey);
            list.addView(optionRow(ctx, p, labels[i], sel, false, false, minW, v -> {
                if (popRef[0] != null) popRef[0].dismiss();
                if (onPick != null) onPick.onPick(k);
            }));
        }
        if (extraLabel != null && onExtra != null) {
            list.addView(FlxPopoverBubble.insetHairline(ctx, p));
            list.addView(optionRow(ctx, p, extraLabel, false, true, false, minW, v -> {
                if (popRef[0] != null) popRef[0].dismiss();
                onExtra.run();
            }));
        }
        int popW = measureListWidth(ctx, list, minW);
        popRef[0] = FlxPopoverBubble.showAnchored(anchor, p, list, popW, FlxUiKit.dp(ctx, 240), alignRight);
    }

    /** Anchored `⋯` action popover menu with pointing arrow, shadow, and full-screen scrim. */
    static void showActions(
        View anchor, FlxPalette p, String[] labels, boolean[] dangers, Runnable[] actions
    ) {
        if (anchor == null || labels == null || actions == null) return;
        Context ctx = anchor.getContext();
        LinearLayout list = new LinearLayout(ctx);
        list.setOrientation(LinearLayout.VERTICAL);
        int minW = FlxUiKit.dp(ctx, 154);

        final PopupWindow[] popRef = new PopupWindow[1];
        for (int i = 0; i < labels.length && i < actions.length; i++) {
            boolean danger = dangers != null && i < dangers.length && dangers[i];
            if (danger && i > 0) list.addView(FlxPopoverBubble.insetHairline(ctx, p));
            final Runnable act = actions[i];
            list.addView(optionRow(ctx, p, labels[i], false, false, danger, minW, v -> {
                if (popRef[0] != null) popRef[0].dismiss();
                if (act != null) act.run();
            }));
        }
        int popW = measureListWidth(ctx, list, minW);
        popRef[0] = FlxPopoverBubble.showAnchored(anchor, p, list, popW, FlxUiKit.dp(ctx, 240), true);
    }

    static LinearLayout caretButton(
        Context ctx, FlxPalette p, String label, int textSizeSp, boolean chipBg, View.OnClickListener onClick
    ) {
        LinearLayout btn = new LinearLayout(ctx);
        btn.setOrientation(LinearLayout.HORIZONTAL);
        btn.setGravity(Gravity.CENTER_VERTICAL);
        if (chipBg) {
            btn.setBackground(FlxUiKit.pressableRect(ctx, p.bgCard, p.borderStrong, 8, !p.isLightSurface, false));
            btn.setMinimumHeight(FlxUiKit.dp(ctx, 28));
            btn.setPaddingRelative(FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 7), FlxUiKit.dp(ctx, 4));
        } else {
            btn.setBackground(FlxUiKit.pressableRect(ctx, Color.TRANSPARENT, 0, 6, !p.isLightSurface, false));
            btn.setPaddingRelative(FlxUiKit.dp(ctx, 9), 0, FlxUiKit.dp(ctx, 7), 0);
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
        caret.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, sz));
        if (btn.getLayoutDirection() == View.LAYOUT_DIRECTION_RTL) caret.setRotation(180f);
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(sz, sz);
        cLp.setMarginStart(FlxUiKit.dp(ctx, 4));
        caret.setLayoutParams(cLp);
        btn.addView(caret);
        btn.setTag(caret);
        if (onClick != null) btn.setOnClickListener(onClick);
        return btn;
    }

    private static int measureListWidth(Context ctx, LinearLayout list, int minW) {
        int maxW = ctx.getResources().getDisplayMetrics().widthPixels - FlxUiKit.dp(ctx, 32);
        list.measure(
            View.MeasureSpec.makeMeasureSpec(maxW, View.MeasureSpec.AT_MOST),
            View.MeasureSpec.makeMeasureSpec(FlxUiKit.dp(ctx, 260), View.MeasureSpec.AT_MOST)
        );
        return Math.max(minW, Math.min(maxW, list.getMeasuredWidth() + FlxUiKit.dp(ctx, 18)));
    }

    private static View optionRow(
        Context ctx, FlxPalette p, String label, boolean selected, boolean muted, boolean danger, int minW, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumWidth(Math.max(1, minW - FlxUiKit.dp(ctx, 12)));
        row.setMinimumHeight(FlxUiKit.dp(ctx, 34));
        row.setBackground(FlxPopoverBubble.itemBackground(ctx, p, selected));
        row.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 6));
        LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        rLp.bottomMargin = FlxUiKit.dp(ctx, 1);
        row.setLayoutParams(rLp);
        row.setOnClickListener(onClick);

        TextView tv = FlxUiKit.label(ctx, p, label, 13, muted);
        if (danger) tv.setTextColor(p.statusDanger);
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
}
