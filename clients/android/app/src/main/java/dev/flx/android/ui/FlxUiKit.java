// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Build;
import android.text.InputType;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Pixel-faithful `flx-design.html` pure-neutral native Android UI primitives.
 */
public final class FlxUiKit {
    public interface ModeSelectListener { void onSelectMode(String mode); }
    public interface TextSubmitListener { void onSubmit(String text); }

    public static int dp(Context ctx, int dp) {
        return Math.round(TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP, dp, ctx.getResources().getDisplayMetrics()
        ));
    }

    /** True 1 physical hardware pixel for razor-delicate Retina/HiDPI hairlines (NEVER dp(1)). */
    public static int hairlinePx(Context ctx) { return 1; }

    public static GradientDrawable roundedRect(Context ctx, int fillColor, int strokeColor, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fillColor);
        d.setCornerRadius(dp(ctx, radiusDp));
        if (strokeColor != 0) d.setStroke(hairlinePx(ctx), strokeColor);
        return d;
    }

    /** Monochrome native ripple button/row surface preserving exact 1px border and corner radius. */
    public static Drawable pressableRect(
        Context ctx, int fillColor, int strokeColor, int radiusDp, boolean isDark, boolean isPrimary
    ) {
        int ripple = isPrimary ? (isDark ? 0x22000000 : 0x33FFFFFF) : (isDark ? 0x22FFFFFF : 0x16000000);
        return new RippleDrawable(ColorStateList.valueOf(ripple), roundedRect(ctx, fillColor, strokeColor, radiusDp), roundedRect(ctx, Color.WHITE, 0, radiusDp));
    }

    /** Monochrome native circular ripple surface for icon-only buttons and FABs. */
    public static Drawable pressableOval(Context ctx, int fillColor, int strokeColor, boolean isDark, boolean isPrimary) {
        int ripple = isPrimary ? (isDark ? 0x22000000 : 0x33FFFFFF) : (isDark ? 0x22FFFFFF : 0x16000000);
        GradientDrawable content = new GradientDrawable();
        content.setShape(GradientDrawable.OVAL);
        content.setColor(fillColor);
        if (strokeColor != 0) content.setStroke(hairlinePx(ctx), strokeColor);
        GradientDrawable mask = new GradientDrawable();
        mask.setShape(GradientDrawable.OVAL);
        mask.setColor(Color.WHITE);
        return new RippleDrawable(ColorStateList.valueOf(ripple), content, mask);
    }

    public static GradientDrawable topRoundedRect(Context ctx, int fillColor, int strokeColor, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fillColor);
        float r = dp(ctx, radiusDp);
        d.setCornerRadii(new float[] { r, r, r, r, 0f, 0f, 0f, 0f });
        if (strokeColor != 0) d.setStroke(hairlinePx(ctx), strokeColor);
        return d;
    }

    public static LinearLayout mobCard(Context ctx, FlxPalette p) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(roundedRect(ctx, p.bgCard, p.borderHairline, 12));
        int inset = hairlinePx(ctx);
        box.setPadding(inset, inset, inset, inset);
        box.setClipToOutline(true);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.bottomMargin = dp(ctx, 10);
        box.setLayoutParams(lp);
        return box;
    }

    public static LinearLayout card(Context ctx, FlxPalette p, int padDp) {
        LinearLayout box = mobCard(ctx, p);
        int pad = dp(ctx, padDp);
        box.setPadding(pad, pad, pad, pad);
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

    public static TextView muted(Context ctx, FlxPalette p, String text, int sizeSp) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(p.textMuted);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, sizeSp);
        return tv;
    }

    public static TextView monoBadge(Context ctx, FlxPalette p, String text, int bg, int fg) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(fg);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 10);
        tv.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        tv.setBackground(roundedRect(ctx, bg, p.borderHairline, 5));
        tv.setPadding(dp(ctx, 6), dp(ctx, 2), dp(ctx, 6), dp(ctx, 2));
        return tv;
    }

    public static TextView tagBadge(Context ctx, FlxPalette p, String text, boolean accent) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(accent ? p.statusSuccess : p.textSecondary);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 10);
        tv.setBackground(roundedRect(ctx, accent ? p.statusSuccessSoft : p.bgSubtle, p.borderHairline, 5));
        tv.setPadding(dp(ctx, 6), dp(ctx, 2), dp(ctx, 6), dp(ctx, 2));
        return tv;
    }

    public static View statusDot(Context ctx, int color, int sizeDp) {
        View dot = new View(ctx);
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.OVAL);
        d.setColor(color);
        dot.setBackground(d);
        dot.setLayoutParams(new LinearLayout.LayoutParams(dp(ctx, sizeDp), dp(ctx, sizeDp)));
        return dot;
    }

    public static View ruleActionPill(Context ctx, FlxPalette p, String action, String label, String extra) {
        int fg = "direct".equals(action) ? p.statusSuccess
            : ("reject".equals(action) ? p.statusDanger : p.statusBlue);
        int bg = "direct".equals(action) ? p.statusSuccessSoft
            : ("reject".equals(action) ? p.statusDangerSoft : p.statusBlueSoft);
        LinearLayout pill = new LinearLayout(ctx);
        pill.setOrientation(LinearLayout.HORIZONTAL);
        pill.setGravity(Gravity.CENTER_VERTICAL);
        pill.setBackground(pressableRect(ctx, bg, 0, 6, !p.isLightSurface, false));
        pill.setPadding(dp(ctx, 6), dp(ctx, 2), dp(ctx, 7), dp(ctx, 2));
        View dot = statusDot(ctx, fg, 6);
        ((LinearLayout.LayoutParams) dot.getLayoutParams()).setMarginEnd(dp(ctx, 4));
        pill.addView(dot);
        TextView tv = new TextView(ctx);
        tv.setText((extra != null && !extra.isEmpty()) ? (label + " \u00B7 " + extra) : label);
        tv.setTextColor(fg);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        tv.setSingleLine(true);
        tv.setEllipsize(TextUtils.TruncateAt.END);
        pill.addView(tv);
        return pill;
    }

    public static View pillSwitch(Context ctx, FlxPalette p, boolean on, boolean compact, int onColor, View.OnClickListener onClick) {
        int w = dp(ctx, compact ? 36 : 44);
        int h = dp(ctx, compact ? 20 : 24);
        int pad = dp(ctx, 2);
        int knobSize = h - pad * 2;
        FrameLayout track = new FrameLayout(ctx);
        track.setLayoutParams(new LinearLayout.LayoutParams(w, h));
        int fill = on ? (onColor != 0 ? onColor : p.accent) : p.bgTrack;
        track.setBackground(roundedRect(ctx, fill, on ? 0 : p.borderHairline, h / 2));
        View knob = new View(ctx);
        int knobColor = on ? (onColor != 0 ? Color.WHITE : p.accentContrast) : (p.isLightSurface ? Color.WHITE : p.textSecondary);
        knob.setBackground(roundedRect(ctx, knobColor, 0, knobSize / 2));
        FrameLayout.LayoutParams klp = new FrameLayout.LayoutParams(knobSize, knobSize);
        klp.gravity = Gravity.CENTER_VERTICAL | (on ? Gravity.END : Gravity.START);
        klp.setMarginStart(pad);
        klp.setMarginEnd(pad);
        knob.setLayoutParams(klp);
        track.addView(knob);
        if (onClick != null) track.setOnClickListener(onClick);
        return track;
    }

    public static View deviceIconTile(Context ctx, FlxPalette p, FlxIcons.Kind icon, boolean online, int dotColor) {
        int size = dp(ctx, 32);
        FrameLayout tile = new FrameLayout(ctx);
        tile.setLayoutParams(new LinearLayout.LayoutParams(size, size));
        tile.setBackground(roundedRect(ctx, p.bgExpand, p.borderHairline, 8));
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(icon, online ? p.textPrimary : p.textMuted, dp(ctx, 16)));
        iv.setLayoutParams(new FrameLayout.LayoutParams(dp(ctx, 16), dp(ctx, 16), Gravity.CENTER));
        tile.addView(iv);
        int dotPx = dp(ctx, 7);
        View dot = new View(ctx);
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.OVAL);
        d.setColor(dotColor);
        d.setStroke(Math.max(2, dp(ctx, 1)), p.bgExpand);
        dot.setBackground(d);
        FrameLayout.LayoutParams dlp = new FrameLayout.LayoutParams(dotPx, dotPx, Gravity.END | Gravity.BOTTOM);
        dlp.setMarginEnd(dp(ctx, 3));
        dlp.bottomMargin = dp(ctx, 3);
        dot.setLayoutParams(dlp);
        tile.addView(dot);
        return tile;
    }

    public static View squareIconButton(Context ctx, FlxPalette p, FlxIcons.Kind kind, boolean primary, View.OnClickListener onClick) {
        int sz = dp(ctx, 36);
        FrameLayout btn = new FrameLayout(ctx);
        btn.setLayoutParams(new LinearLayout.LayoutParams(sz, sz));
        btn.setBackground(pressableRect(ctx, primary ? p.accent : p.bgCard, primary ? 0 : p.borderStrong, 9, !p.isLightSurface, primary));
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(kind, primary ? p.accentContrast : p.textPrimary, dp(ctx, 16)));
        iv.setLayoutParams(new FrameLayout.LayoutParams(dp(ctx, 16), dp(ctx, 16), Gravity.CENTER));
        btn.addView(iv);
        btn.setOnClickListener(onClick);
        return btn;
    }

    public static View groupedActionPill(Context ctx, FlxPalette p, FlxIcons.Kind[] kinds, View.OnClickListener[] clicks) {
        return FlxUiBars.groupedActionPill(ctx, p, kinds, clicks);
    }

    public static View unifiedFilterBar(
        Context ctx, FlxPalette p, String leftLabel, View.OnClickListener onLeft,
        String hint, String value, TextSubmitListener onSubmit, String rightLabel, View.OnClickListener onRight
    ) {
        return FlxUiBars.unifiedFilterBar(ctx, p, leftLabel, onLeft, hint, value, onSubmit, rightLabel, onRight);
    }

    public static TextView primaryButton(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView btn = new TextView(ctx);
        btn.setText(text);
        btn.setTextColor(p.accentContrast);
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        btn.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        btn.setGravity(Gravity.CENTER);
        btn.setMinHeight(dp(ctx, 38));
        btn.setBackground(pressableRect(ctx, p.accent, 0, 9, !p.isLightSurface, true));
        btn.setPadding(dp(ctx, 13), dp(ctx, 8), dp(ctx, 13), dp(ctx, 8));
        btn.setOnClickListener(onClick);
        return btn;
    }

    public static TextView secondaryButton(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView btn = new TextView(ctx);
        btn.setText(text);
        btn.setTextColor(p.textPrimary);
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        btn.setGravity(Gravity.CENTER);
        btn.setMinHeight(dp(ctx, 38));
        btn.setBackground(pressableRect(ctx, p.bgCard, p.borderStrong, 9, !p.isLightSurface, false));
        btn.setPadding(dp(ctx, 12), dp(ctx, 7), dp(ctx, 12), dp(ctx, 7));
        btn.setOnClickListener(onClick);
        return btn;
    }

    public static TextView ghostAction(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(p.textSecondary);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        tv.setBackground(pressableRect(ctx, Color.TRANSPARENT, 0, 6, !p.isLightSurface, false));
        tv.setPadding(dp(ctx, 6), dp(ctx, 4), dp(ctx, 2), dp(ctx, 4));
        tv.setOnClickListener(onClick);
        return tv;
    }

    public static EditText inputField(Context ctx, FlxPalette p, String hint, String initialText) {
        EditText et = new EditText(ctx);
        et.setHint(hint);
        et.setText(initialText == null ? "" : initialText);
        et.setTextColor(p.textPrimary);
        et.setHintTextColor(p.textMuted);
        et.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        et.setMinHeight(dp(ctx, 40));
        et.setSingleLine(true);
        et.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        et.setBackground(roundedRect(ctx, p.bgInput, p.borderHairline, 9));
        et.setPadding(dp(ctx, 12), dp(ctx, 8), dp(ctx, 12), dp(ctx, 8));
        return et;
    }

    public static View hairline(Context ctx, FlxPalette p, int verticalMarginDp) {
        View v = new View(ctx);
        v.setBackgroundColor(p.borderHairline);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, hairlinePx(ctx)
        );
        lp.topMargin = dp(ctx, verticalMarginDp);
        lp.bottomMargin = dp(ctx, verticalMarginDp);
        v.setLayoutParams(lp);
        return v;
    }

    public static View vHairline(Context ctx, FlxPalette p) {
        View v = new View(ctx);
        v.setBackgroundColor(p.borderHairline);
        v.setLayoutParams(new LinearLayout.LayoutParams(hairlinePx(ctx), LinearLayout.LayoutParams.MATCH_PARENT));
        return v;
    }

    public static LinearLayout segmentedControl(
        Context ctx, FlxPalette p, String[] keys, String[] labels, String activeKey, ModeSelectListener listener
    ) {
        LinearLayout bar = new LinearLayout(ctx);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setBackground(roundedRect(ctx, p.bgTrack, p.borderHairline, 9));
        int pad = dp(ctx, 2);
        bar.setPadding(pad, pad, pad, pad);
        for (int i = 0; i < keys.length; i++) {
            final String id = keys[i];
            boolean selected = id.equals(activeKey);
            TextView tab = new TextView(ctx);
            tab.setText(labels[i]);
            tab.setGravity(Gravity.CENTER);
            tab.setSingleLine(true);
            tab.setEllipsize(TextUtils.TruncateAt.END);
            tab.setPadding(dp(ctx, 4), 0, dp(ctx, 4), 0);
            tab.setMinHeight(dp(ctx, 30));
            tab.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            if (Build.VERSION.SDK_INT >= 26) {
                tab.setAutoSizeTextTypeUniformWithConfiguration(9, 12, 1, TypedValue.COMPLEX_UNIT_SP);
            }
            tab.setTypeface(Typeface.create("sans-serif-medium", selected ? Typeface.BOLD : Typeface.NORMAL));
            tab.setTextColor(selected ? p.textPrimary : p.textSecondary);
            tab.setBackground(pressableRect(ctx, selected ? p.bgSegActive : Color.TRANSPARENT, selected && p.isLightSurface ? p.borderHairline : 0, 7, !p.isLightSurface, false));
            tab.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            tab.setOnClickListener(v -> listener.onSelectMode(id));
            bar.addView(tab);
        }
        return bar;
    }

    public static LinearLayout twoStateModeSwitch(
        Context ctx, FlxPalette p, String activeMode, String ruleLabel, String globalLabel, ModeSelectListener listener
    ) {
        return segmentedControl(ctx, p, new String[]{"rule", "global"}, new String[]{ruleLabel, globalLabel}, activeMode, listener);
    }

    public static Dialog showBottomSheet(Activity activity, FlxPalette p, String title, View contentView) {
        return FlxUiBars.showBottomSheet(activity, p, title, contentView, false);
    }

    public static Dialog showBottomSheet(Activity activity, FlxPalette p, String title, View contentView, boolean cardSurface) {
        return FlxUiBars.showBottomSheet(activity, p, title, contentView, cardSurface);
    }
}
