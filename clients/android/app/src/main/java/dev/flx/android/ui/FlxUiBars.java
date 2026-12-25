// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.os.Build;
import android.util.DisplayMetrics;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * Unified filter bar, grouped action pill, monochrome spinner, and zero-cutoff
 * WindowInsets-aware bottom sheet container (maxHeight <= 82%, scrollable body, sticky footer).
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

    static View monochromeSpinner(Context ctx, FlxPalette p, int sizeDp) {
        ProgressBar pb = new ProgressBar(ctx, null, android.R.attr.progressBarStyleSmall);
        pb.setIndeterminate(true);
        pb.setIndeterminateTintList(ColorStateList.valueOf(p.textSecondary));
        int sz = FlxUiKit.dp(ctx, sizeDp);
        pb.setLayoutParams(new LinearLayout.LayoutParams(sz, sz));
        return pb;
    }

    static View iconTextButton(
        Context ctx, FlxPalette p, FlxIcons.Kind icon, String label, boolean primary, View.OnClickListener onClick
    ) {
        LinearLayout btn = new LinearLayout(ctx);
        btn.setOrientation(LinearLayout.HORIZONTAL);
        btn.setGravity(Gravity.CENTER);
        btn.setMinimumHeight(FlxUiKit.dp(ctx, 36));
        btn.setBackground(FlxUiKit.roundedRect(ctx, primary ? p.accent : p.bgCard, primary ? 0 : p.borderStrong, 9));
        btn.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 6));
        btn.setOnClickListener(onClick);
        int fg = primary ? p.accentContrast : p.textPrimary;
        if (icon != null) {
            ImageView iv = new ImageView(ctx);
            iv.setImageDrawable(FlxIcons.create(icon, fg, FlxUiKit.dp(ctx, 14)));
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));
            ilp.setMarginEnd(FlxUiKit.dp(ctx, 6));
            iv.setLayoutParams(ilp);
            btn.addView(iv);
        }
        TextView tv = new TextView(ctx);
        tv.setText(label);
        tv.setTextColor(fg);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        tv.setSingleLine(true);
        btn.addView(tv);
        return btn;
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
        return showBottomSheet(activity, p, title, null, contentView, null, cardSurface);
    }

    static Dialog showBottomSheet(
        Activity activity,
        FlxPalette p,
        String title,
        View headerRightView,
        View contentView,
        View footerView,
        boolean cardSurface
    ) {
        Dialog dialog = new Dialog(activity);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        dialog.setCancelable(true);
        dialog.setCanceledOnTouchOutside(true);

        int screenH = computeVisibleHeightPx(activity);
        int maxSheetH = (int) (screenH * 0.82f);
        int navBarFallback = getNavBarHeightPx(activity);
        int surfaceColor = cardSurface ? p.bgCard : p.bgCanvas;
        int sidePad = FlxUiKit.dp(activity, 16);
        int baseBottomPad = FlxUiKit.dp(activity, 24);

        MaxHeightLinearLayout sheet = new MaxHeightLinearLayout(activity, maxSheetH);
        sheet.setOrientation(LinearLayout.VERTICAL);
        sheet.setBackground(FlxUiKit.topRoundedRect(activity, surfaceColor, p.borderStrong, 20));
        sheet.setPadding(sidePad, FlxUiKit.dp(activity, 10), sidePad, baseBottomPad + navBarFallback);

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

            if (headerRightView != null) {
                LinearLayout.LayoutParams hrLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                hrLp.setMarginEnd(FlxUiKit.dp(activity, 6));
                headerRightView.setLayoutParams(hrLp);
                titleRow.addView(headerRightView);
            }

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

        int reservedHeaderFooter = FlxUiKit.dp(activity, footerView != null ? 156 : 96);
        int maxBodyH = Math.max(FlxUiKit.dp(activity, 140), maxSheetH - reservedHeaderFooter - navBarFallback);
        MaxHeightScrollView sv = new MaxHeightScrollView(activity, maxBodyH);
        sv.setOverScrollMode(View.OVER_SCROLL_IF_CONTENT_SCROLLS);
        sv.addView(contentView, new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT
        ));
        sheet.addView(sv, new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));

        if (footerView != null) {
            View sep = FlxUiKit.hairline(activity, p, 0);
            LinearLayout.LayoutParams sLp = (LinearLayout.LayoutParams) sep.getLayoutParams();
            sLp.topMargin = FlxUiKit.dp(activity, 10);
            sLp.bottomMargin = FlxUiKit.dp(activity, 10);
            sheet.addView(sep);
            sheet.addView(footerView, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ));
        }

        sheet.setOnApplyWindowInsetsListener((v, insets) -> {
            int insetBottom;
            if (Build.VERSION.SDK_INT >= 30) {
                insetBottom = insets.getInsets(WindowInsets.Type.navigationBars() | WindowInsets.Type.ime()).bottom;
            } else {
                @SuppressWarnings("deprecation")
                int sysBot = insets.getSystemWindowInsetBottom();
                insetBottom = Math.max(sysBot, navBarFallback);
            }
            v.setPadding(sidePad, FlxUiKit.dp(activity, 10), sidePad, baseBottomPad + insetBottom);
            sv.setMaxHeight(Math.max(FlxUiKit.dp(activity, 120), maxSheetH - reservedHeaderFooter - insetBottom));
            return insets;
        });

        dialog.setContentView(sheet);
        Window w = dialog.getWindow();
        if (w != null) {
            w.getDecorView().setPadding(0, 0, 0, 0);
            w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            w.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
            w.setNavigationBarColor(surfaceColor);
            if (Build.VERSION.SDK_INT >= 29) w.setNavigationBarContrastEnforced(false);
            WindowManager.LayoutParams lp = w.getAttributes();
            lp.gravity = Gravity.BOTTOM;
            lp.dimAmount = p.isLightSurface ? 0.36f : 0.56f;
            w.setAttributes(lp);
            w.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
            if (Build.VERSION.SDK_INT >= 30) {
                View decor = w.getDecorView();
                if (decor != null) {
                    decor.post(() -> {
                        try {
                            WindowInsetsController ctrl = decor.getWindowInsetsController();
                            if (ctrl != null) {
                                int mask = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                                ctrl.setSystemBarsAppearance(p.isLightSurface ? mask : 0, mask);
                            }
                        } catch (Throwable ignored) { }
                    });
                }
            }
        }
        dialog.show();
        sheet.requestApplyInsets();
        return dialog;
    }

    static int computeVisibleHeightPx(Activity act) {
        try {
            if (Build.VERSION.SDK_INT >= 30) {
                return act.getWindowManager().getCurrentWindowMetrics().getBounds().height();
            }
        } catch (Throwable ignored) { }
        DisplayMetrics dm = act.getResources().getDisplayMetrics();
        return dm != null ? dm.heightPixels : 2000;
    }

    static int getNavBarHeightPx(Context ctx) {
        int id = ctx.getResources().getIdentifier("navigation_bar_height", "dimen", "android");
        if (id > 0) return ctx.getResources().getDimensionPixelSize(id);
        return FlxUiKit.dp(ctx, 24);
    }

    private static final class MaxHeightLinearLayout extends LinearLayout {
        private final int maxH;
        MaxHeightLinearLayout(Context ctx, int maxH) { super(ctx); this.maxH = maxH; }
        @Override protected void onMeasure(int wSpec, int hSpec) {
            super.onMeasure(wSpec, MeasureSpec.makeMeasureSpec(maxH, MeasureSpec.AT_MOST));
        }
    }

    private static final class MaxHeightScrollView extends ScrollView {
        private int maxH;
        MaxHeightScrollView(Context ctx, int maxH) { super(ctx); this.maxH = maxH; }
        void setMaxHeight(int h) { if (this.maxH != h) { this.maxH = h; requestLayout(); } }
        @Override protected void onMeasure(int wSpec, int hSpec) {
            super.onMeasure(wSpec, MeasureSpec.makeMeasureSpec(maxH, MeasureSpec.AT_MOST));
        }
    }
}
