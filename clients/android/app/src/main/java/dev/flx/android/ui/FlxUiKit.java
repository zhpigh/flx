// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.GradientDrawable;
import android.text.InputType;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * Pixel-faithful `flx-design.html` pure-neutral native Android UI primitives:
 * zero shadows, 0.5dp Retina hairline borders, 32dp corner-dot device tiles,
 * pill toggle switches, segmented controls, and bottom sheets.
 */
public final class FlxUiKit {
    public interface ModeSelectListener {
        void onSelectMode(String mode);
    }

    public static int dp(Context ctx, int dp) {
        return Math.round(TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP, dp, ctx.getResources().getDisplayMetrics()
        ));
    }

    public static int hairlinePx(Context ctx) {
        float density = ctx.getResources().getDisplayMetrics().density;
        return Math.max(1, Math.round(0.5f * density));
    }

    public static GradientDrawable roundedRect(Context ctx, int fillColor, int strokeColor, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fillColor);
        d.setCornerRadius(dp(ctx, radiusDp));
        if (strokeColor != 0) {
            d.setStroke(hairlinePx(ctx), strokeColor);
        }
        return d;
    }

    public static GradientDrawable topRoundedRect(Context ctx, int fillColor, int strokeColor, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fillColor);
        float r = dp(ctx, radiusDp);
        d.setCornerRadii(new float[] { r, r, r, r, 0f, 0f, 0f, 0f });
        if (strokeColor != 0) {
            d.setStroke(hairlinePx(ctx), strokeColor);
        }
        return d;
    }

    public static LinearLayout mobCard(Context ctx, FlxPalette p) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(roundedRect(ctx, p.bgCard, p.borderHairline, 13));
        int inset = hairlinePx(ctx);
        box.setPadding(inset, inset, inset, inset);
        box.setClipToOutline(true);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.bottomMargin = dp(ctx, 12);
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
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        tv.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        tv.setBackground(roundedRect(ctx, bg, p.borderHairline, 6));
        tv.setPadding(dp(ctx, 7), dp(ctx, 3), dp(ctx, 7), dp(ctx, 3));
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

    public static View pillSwitch(Context ctx, FlxPalette p, boolean on, boolean compact, int onColor, View.OnClickListener onClick) {
        int w = dp(ctx, compact ? 36 : 44);
        int h = dp(ctx, compact ? 20 : 24);
        int pad = dp(ctx, 2);
        int knobSize = h - pad * 2;
        FrameLayout track = new FrameLayout(ctx);
        track.setLayoutParams(new LinearLayout.LayoutParams(w, h));
        int fill = on ? (onColor != 0 ? onColor : p.accent) : p.bgTrack;
        int stroke = on ? 0 : p.borderHairline;
        track.setBackground(roundedRect(ctx, fill, stroke, h / 2));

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

    /** Exact 32dp rounded-square device icon tile with bottom-right status dot (`flx-design.html`). */
    public static View deviceIconTile(Context ctx, FlxPalette p, FlxIcons.Kind icon, boolean online, int dotColor) {
        int size = dp(ctx, 32);
        FrameLayout tile = new FrameLayout(ctx);
        tile.setLayoutParams(new LinearLayout.LayoutParams(size, size));
        tile.setBackground(roundedRect(ctx, p.bgExpand, p.borderHairline, 8));

        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(icon, online ? p.textPrimary : p.textMuted, dp(ctx, 16)));
        FrameLayout.LayoutParams ilp = new FrameLayout.LayoutParams(dp(ctx, 16), dp(ctx, 16), Gravity.CENTER);
        iv.setLayoutParams(ilp);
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
        int sz = dp(ctx, 30);
        FrameLayout btn = new FrameLayout(ctx);
        btn.setLayoutParams(new LinearLayout.LayoutParams(sz, sz));
        btn.setBackground(roundedRect(ctx, primary ? p.accent : p.bgCard, primary ? 0 : p.borderStrong, 8));
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(kind, primary ? p.accentContrast : p.textPrimary, dp(ctx, 16)));
        iv.setLayoutParams(new FrameLayout.LayoutParams(dp(ctx, 16), dp(ctx, 16), Gravity.CENTER));
        btn.addView(iv);
        btn.setOnClickListener(onClick);
        return btn;
    }

    public static TextView primaryButton(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView btn = new TextView(ctx);
        btn.setText(text);
        btn.setTextColor(p.accentContrast);
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        btn.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        btn.setGravity(Gravity.CENTER);
        btn.setMinHeight(dp(ctx, 42));
        btn.setBackground(roundedRect(ctx, p.accent, 0, 10));
        btn.setPadding(dp(ctx, 14), dp(ctx, 9), dp(ctx, 14), dp(ctx, 9));
        btn.setOnClickListener(onClick);
        return btn;
    }

    public static TextView secondaryButton(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView btn = new TextView(ctx);
        btn.setText(text);
        btn.setTextColor(p.textPrimary);
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        btn.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        btn.setGravity(Gravity.CENTER);
        btn.setMinHeight(dp(ctx, 38));
        btn.setBackground(roundedRect(ctx, p.bgCard, p.borderStrong, 9));
        btn.setPadding(dp(ctx, 12), dp(ctx, 7), dp(ctx, 12), dp(ctx, 7));
        btn.setOnClickListener(onClick);
        return btn;
    }

    public static TextView ghostAction(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextColor(p.textSecondary);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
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
        et.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        et.setMinHeight(dp(ctx, 42));
        et.setSingleLine(true);
        et.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        et.setBackground(roundedRect(ctx, p.bgInput, p.borderHairline, 9));
        et.setPadding(dp(ctx, 12), dp(ctx, 9), dp(ctx, 12), dp(ctx, 9));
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
        Context ctx,
        FlxPalette p,
        String[] keys,
        String[] labels,
        String activeKey,
        ModeSelectListener listener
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
            tab.setMinHeight(dp(ctx, 30));
            tab.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            tab.setTypeface(Typeface.create("sans-serif-medium", selected ? Typeface.BOLD : Typeface.NORMAL));
            tab.setTextColor(selected ? p.textPrimary : p.textSecondary);
            tab.setBackground(selected ? roundedRect(ctx, p.bgSegActive, p.isLightSurface ? p.borderHairline : 0, 7) : null);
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
        Dialog dialog = new Dialog(activity);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        LinearLayout sheet = new LinearLayout(activity);
        sheet.setOrientation(LinearLayout.VERTICAL);
        sheet.setBackground(topRoundedRect(activity, p.bgCanvas, p.borderStrong, 20));
        sheet.setPadding(dp(activity, 16), dp(activity, 10), dp(activity, 16), dp(activity, 24));

        View grab = new View(activity);
        grab.setBackground(roundedRect(activity, p.borderStrong, 0, 2));
        LinearLayout.LayoutParams gLp = new LinearLayout.LayoutParams(dp(activity, 36), dp(activity, 4));
        gLp.gravity = Gravity.CENTER_HORIZONTAL;
        gLp.bottomMargin = dp(activity, 12);
        grab.setLayoutParams(gLp);
        sheet.addView(grab);

        if (title != null && !title.isEmpty()) {
            TextView tv = heading(activity, p, title, 15);
            LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            tLp.bottomMargin = dp(activity, 12);
            tv.setLayoutParams(tLp);
            sheet.addView(tv);
        }
        ScrollView sv = new ScrollView(activity);
        sv.addView(contentView);
        sheet.addView(sv, new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        dialog.setContentView(sheet);
        Window w = dialog.getWindow();
        if (w != null) {
            w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            w.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            WindowManager.LayoutParams lp = w.getAttributes();
            lp.gravity = Gravity.BOTTOM;
            lp.dimAmount = 0.48f;
            w.setAttributes(lp);
            w.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        }
        dialog.show();
        return dialog;
    }
}
