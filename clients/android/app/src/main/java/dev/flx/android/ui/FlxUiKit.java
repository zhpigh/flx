// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Reusable Lux minimalist native Android View builders:
 * 48dp touch targets, 16sp inputs, subtle 1px hairline cards, and `Rule | Global` 2-state capsules.
 */
public final class FlxUiKit {
    public static int dp(Context ctx, int dp) {
        return Math.round(TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP, dp, ctx.getResources().getDisplayMetrics()
        ));
    }

    public static GradientDrawable roundedRect(Context ctx, int fillColor, int strokeColor, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fillColor);
        d.setCornerRadius(dp(ctx, radiusDp));
        if (strokeColor != 0) {
            d.setStroke(Math.max(1, dp(ctx, 1)), strokeColor);
        }
        return d;
    }

    public static LinearLayout card(Context ctx, FlxPalette p, int padDp) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(roundedRect(ctx, p.bgCard, p.borderHairline, 16));
        int pad = dp(ctx, padDp);
        box.setPadding(pad, pad, pad, pad);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.bottomMargin = dp(ctx, 14);
        box.setLayoutParams(lp);
        return box;
    }

    public static TextView heading(Context ctx, FlxPalette p, String text, int sizeSp) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(p.textPrimary);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, sizeSp);
        tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        return tv;
    }

    public static TextView label(Context ctx, FlxPalette p, String text, int sizeSp, boolean secondary) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(secondary ? p.textSecondary : p.textPrimary);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, sizeSp);
        return tv;
    }

    public static TextView monoBadge(Context ctx, FlxPalette p, String text, int bg, int fg) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(fg);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        tv.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        tv.setBackground(roundedRect(ctx, bg, 0, 8));
        tv.setPadding(dp(ctx, 8), dp(ctx, 4), dp(ctx, 8), dp(ctx, 4));
        return tv;
    }

    public static TextView primaryButton(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView btn = new TextView(ctx);
        btn.setText(text);
        btn.setTextColor(p.accentContrast);
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15);
        btn.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        btn.setGravity(Gravity.CENTER);
        btn.setMinHeight(dp(ctx, 48));
        btn.setBackground(roundedRect(ctx, p.accent, 0, 12));
        btn.setPadding(dp(ctx, 16), dp(ctx, 12), dp(ctx, 16), dp(ctx, 12));
        btn.setOnClickListener(onClick);
        return btn;
    }

    public static TextView secondaryButton(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView btn = new TextView(ctx);
        btn.setText(text);
        btn.setTextColor(p.textPrimary);
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        btn.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        btn.setGravity(Gravity.CENTER);
        btn.setMinHeight(dp(ctx, 48));
        btn.setBackground(roundedRect(ctx, p.bgSubtle, p.borderHairline, 12));
        btn.setPadding(dp(ctx, 14), dp(ctx, 10), dp(ctx, 14), dp(ctx, 10));
        btn.setOnClickListener(onClick);
        return btn;
    }

    public static EditText inputField(Context ctx, FlxPalette p, String hint, String initialText) {
        EditText et = new EditText(ctx);
        et.setHint(hint);
        et.setText(initialText == null ? "" : initialText);
        et.setTextColor(p.textPrimary);
        et.setHintTextColor(p.textSecondary);
        et.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15);
        et.setMinHeight(dp(ctx, 48));
        et.setSingleLine(true);
        et.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        et.setBackground(roundedRect(ctx, p.bgSubtle, p.borderHairline, 12));
        et.setPadding(dp(ctx, 14), dp(ctx, 12), dp(ctx, 14), dp(ctx, 12));
        return et;
    }

    public static View hairline(Context ctx, FlxPalette p, int verticalMarginDp) {
        View v = new View(ctx);
        v.setBackgroundColor(p.borderHairline);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            Math.max(1, dp(ctx, 1))
        );
        lp.topMargin = dp(ctx, verticalMarginDp);
        lp.bottomMargin = dp(ctx, verticalMarginDp);
        v.setLayoutParams(lp);
        return v;
    }

    public static LinearLayout twoStateModeSwitch(
        Context ctx,
        FlxPalette p,
        String activeMode,
        String ruleLabel,
        String globalLabel,
        ModeSelectListener listener
    ) {
        LinearLayout bar = new LinearLayout(ctx);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setBackground(roundedRect(ctx, p.bgSubtle, p.borderHairline, 12));
        int pad = dp(ctx, 4);
        bar.setPadding(pad, pad, pad, pad);

        String[][] items = {{"rule", ruleLabel}, {"global", globalLabel}};
        for (int i = 0; i < items.length; i++) {
            final String id = items[i][0];
            boolean selected = id.equals(activeMode);
            TextView tab = new TextView(ctx);
            tab.setText(items[i][1]);
            tab.setGravity(Gravity.CENTER);
            tab.setMinHeight(dp(ctx, 44));
            tab.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
            tab.setTypeface(Typeface.create("sans-serif-medium", selected ? Typeface.BOLD : Typeface.NORMAL));
            tab.setTextColor(selected ? p.accentContrast : p.textSecondary);
            tab.setBackground(selected ? roundedRect(ctx, p.accent, 0, 9) : null);
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            if (i == 0) lp.rightMargin = dp(ctx, 4);
            tab.setLayoutParams(lp);
            tab.setOnClickListener(v -> listener.onSelectMode(id));
            bar.addView(tab);
        }
        return bar;
    }

    public interface ModeSelectListener {
        void onSelectMode(String mode);
    }
}
