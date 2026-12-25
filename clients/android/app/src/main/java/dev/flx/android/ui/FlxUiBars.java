// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * Unified filter bar, grouped action pill, and themed bottom sheet container
 * split from `FlxUiKit` to keep every file strictly under the 400-line ceiling.
 */
final class FlxUiBars {
    private FlxUiBars() { }

    static View groupedActionPill(Context ctx, FlxPalette p, FlxIcons.Kind[] kinds, View.OnClickListener[] clicks) {
        LinearLayout pill = new LinearLayout(ctx);
        pill.setOrientation(LinearLayout.HORIZONTAL);
        pill.setGravity(Gravity.CENTER_VERTICAL);
        pill.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderStrong, 8));
        pill.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(ctx, 36)));
        for (int i = 0; i < kinds.length; i++) {
            if (i > 0) pill.addView(FlxUiKit.vHairline(ctx, p));
            FrameLayout cell = new FrameLayout(ctx);
            cell.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 36), FlxUiKit.dp(ctx, 34)));
            ImageView iv = new ImageView(ctx);
            iv.setImageDrawable(FlxIcons.create(kinds[i], p.textSecondary, FlxUiKit.dp(ctx, 15)));
            iv.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15), Gravity.CENTER));
            cell.addView(iv);
            cell.setOnClickListener(clicks[i]);
            pill.addView(cell);
        }
        return pill;
    }

    static View unifiedFilterBar(
        Context ctx,
        FlxPalette p,
        String leftLabel,
        View.OnClickListener onLeft,
        String hint,
        String value,
        FlxUiKit.TextSubmitListener onSubmit,
        String rightLabel,
        View.OnClickListener onRight
    ) {
        LinearLayout bar = new LinearLayout(ctx);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderHairline, 9));
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, FlxUiKit.dp(ctx, 36)
        );
        bLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        bar.setLayoutParams(bLp);

        if (leftLabel != null) {
            TextView lBtn = new TextView(ctx);
            lBtn.setText(leftLabel + " \u25BE");
            lBtn.setTextColor(p.textPrimary);
            lBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            lBtn.setGravity(Gravity.CENTER);
            lBtn.setSingleLine(true);
            lBtn.setEllipsize(TextUtils.TruncateAt.END);
            lBtn.setMaxWidth(FlxUiKit.dp(ctx, 104));
            lBtn.setPadding(FlxUiKit.dp(ctx, 8), 0, FlxUiKit.dp(ctx, 8), 0);
            lBtn.setLayoutParams(new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.MATCH_PARENT
            ));
            if (onLeft != null) lBtn.setOnClickListener(onLeft);
            bar.addView(lBtn);
            bar.addView(FlxUiKit.vHairline(ctx, p));
        }

        EditText et = new EditText(ctx);
        et.setHint(hint);
        et.setText(value == null ? "" : value);
        et.setTextColor(p.textPrimary);
        et.setHintTextColor(p.textMuted);
        et.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        et.setSingleLine(true);
        et.setImeOptions(EditorInfo.IME_ACTION_SEARCH);
        et.setBackground(null);
        et.setPadding(FlxUiKit.dp(ctx, 9), 0, FlxUiKit.dp(ctx, 8), 0);
        et.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f));
        if (onSubmit != null) {
            et.setOnEditorActionListener((v, actionId, event) -> {
                if (actionId == EditorInfo.IME_ACTION_SEARCH || actionId == EditorInfo.IME_ACTION_DONE
                    || (event != null && event.getKeyCode() == KeyEvent.KEYCODE_ENTER)) {
                    onSubmit.onSubmit(et.getText().toString().trim());
                    return true;
                }
                return false;
            });
        }
        bar.addView(et);

        if (rightLabel != null) {
            bar.addView(FlxUiKit.vHairline(ctx, p));
            TextView rBtn = new TextView(ctx);
            rBtn.setText(rightLabel + " \u25BE");
            rBtn.setTextColor(p.textPrimary);
            rBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            rBtn.setGravity(Gravity.CENTER);
            rBtn.setSingleLine(true);
            rBtn.setEllipsize(TextUtils.TruncateAt.END);
            rBtn.setMaxWidth(FlxUiKit.dp(ctx, 104));
            rBtn.setPadding(FlxUiKit.dp(ctx, 8), 0, FlxUiKit.dp(ctx, 8), 0);
            rBtn.setLayoutParams(new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.MATCH_PARENT
            ));
            rBtn.setOnClickListener(v -> {
                if (onSubmit != null && !et.getText().toString().trim().equals(value == null ? "" : value)) {
                    onSubmit.onSubmit(et.getText().toString().trim());
                } else if (onRight != null) {
                    onRight.onClick(v);
                }
            });
            bar.addView(rBtn);
        }
        return bar;
    }

    static Dialog showBottomSheet(Activity activity, FlxPalette p, String title, View contentView, boolean cardSurface) {
        Dialog dialog = new Dialog(activity);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        dialog.setCancelable(true);
        dialog.setCanceledOnTouchOutside(true);

        LinearLayout sheet = new LinearLayout(activity);
        sheet.setOrientation(LinearLayout.VERTICAL);
        sheet.setBackground(FlxUiKit.topRoundedRect(activity, cardSurface ? p.bgCard : p.bgCanvas, p.borderStrong, 20));
        sheet.setPadding(FlxUiKit.dp(activity, 16), FlxUiKit.dp(activity, 10), FlxUiKit.dp(activity, 16), FlxUiKit.dp(activity, 24));

        View grab = new View(activity);
        grab.setBackground(FlxUiKit.roundedRect(activity, p.borderStrong, 0, 2));
        LinearLayout.LayoutParams gLp = new LinearLayout.LayoutParams(FlxUiKit.dp(activity, 36), FlxUiKit.dp(activity, 4));
        gLp.gravity = Gravity.CENTER_HORIZONTAL;
        gLp.bottomMargin = FlxUiKit.dp(activity, 10);
        grab.setLayoutParams(gLp);
        sheet.addView(grab);

        if (title != null && !title.isEmpty()) {
            LinearLayout titleRow = new LinearLayout(activity);
            titleRow.setOrientation(LinearLayout.HORIZONTAL);
            titleRow.setGravity(Gravity.CENTER_VERTICAL);
            LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            tLp.bottomMargin = FlxUiKit.dp(activity, 12);
            titleRow.setLayoutParams(tLp);
            TextView tv = FlxUiKit.heading(activity, p, title, 15);
            tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            titleRow.addView(tv);

            FrameLayout closeBtn = new FrameLayout(activity);
            closeBtn.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(activity, 36), FlxUiKit.dp(activity, 36)));
            ImageView xIc = new ImageView(activity);
            xIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CLOSE, p.textSecondary, FlxUiKit.dp(activity, 16)));
            xIc.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(activity, 16), FlxUiKit.dp(activity, 16), Gravity.CENTER));
            closeBtn.addView(xIc);
            closeBtn.setOnClickListener(v -> dialog.dismiss());
            titleRow.addView(closeBtn);
            sheet.addView(titleRow);
        }

        final int maxBodyPx = Math.round(activity.getResources().getDisplayMetrics().heightPixels * 0.72f);
        ScrollView sv = new ScrollView(activity) {
            @Override
            protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
                int capped = MeasureSpec.makeMeasureSpec(maxBodyPx, MeasureSpec.AT_MOST);
                super.onMeasure(widthMeasureSpec, capped);
            }
        };
        sv.addView(contentView);
        sheet.addView(sv, new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        dialog.setContentView(sheet);
        Window w = dialog.getWindow();
        if (w != null) {
            w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            w.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
            WindowManager.LayoutParams lp = w.getAttributes();
            lp.gravity = Gravity.BOTTOM;
            lp.dimAmount = p.isLightSurface ? 0.36f : 0.56f;
            w.setAttributes(lp);
            w.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        }
        dialog.show();
        return dialog;
    }
}
