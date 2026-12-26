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
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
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
            cell.setBackground(FlxUiKit.pressableRect(ctx, Color.TRANSPARENT, 0, 6, !p.isLightSurface, false));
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
        btn.setBackground(FlxUiKit.pressableRect(ctx, primary ? p.accent : p.bgCard, primary ? 0 : p.borderStrong, 9, !p.isLightSurface, primary));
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
            LinearLayout lBtn = FlxDropdownPopup.caretButton(ctx, p, leftLabel, 12, false, onLeft);
            lBtn.setContentDescription("flx_filter_left");
            lBtn.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.MATCH_PARENT));
            bar.addView(lBtn); bar.addView(FlxUiKit.vHairline(ctx, p));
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
        et.setPaddingRelative(FlxUiKit.dp(ctx, 9), 0, FlxUiKit.dp(ctx, 8), 0);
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
            LinearLayout rBtn = FlxDropdownPopup.caretButton(ctx, p, rightLabel, 12, false, v -> {
                if (onSubmit != null && !et.getText().toString().trim().equals(value == null ? "" : value)) {
                    onSubmit.onSubmit(et.getText().toString().trim());
                } else if (onRight != null) {
                    onRight.onClick(v);
                }
            });
            rBtn.setContentDescription("flx_filter_right");
            rBtn.setLayoutParams(new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.MATCH_PARENT
            ));
            bar.addView(rBtn);
        }
        return bar;
    }

    static Dialog showBottomSheet(Activity activity, FlxPalette p, String title, View contentView, boolean cardSurface) {
        return showBottomSheet(activity, p, title, null, null, contentView, null, cardSurface);
    }

    static Dialog showBottomSheet(Activity a, FlxPalette p, String t, View hr, View c, View f, boolean cs) {
        return showBottomSheet(a, p, t, hr, null, c, f, cs);
    }

    static Dialog showBottomSheet(Activity activity, FlxPalette p, String title, View headerRightView,
        View stickySubHeaderView, View contentView, View footerView, boolean cardSurface) {
        final FlxEdgeSwipeBack swipeBack = new FlxEdgeSwipeBack(activity);
        Dialog dialog = new Dialog(activity, android.R.style.Theme_Translucent_NoTitleBar) {
            @Override
            public boolean dispatchTouchEvent(MotionEvent ev) {
                int sw = getContext().getResources().getDisplayMetrics().widthPixels;
                if (swipeBack.onTouchEvent(ev, sw, true, this::dismiss)) {
                    MotionEvent cancel = MotionEvent.obtain(ev);
                    cancel.setAction(MotionEvent.ACTION_CANCEL);
                    super.dispatchTouchEvent(cancel);
                    cancel.recycle();
                    return true;
                }
                return super.dispatchTouchEvent(ev);
            }
        };
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        dialog.setCancelable(true);
        dialog.setCanceledOnTouchOutside(true);

        int screenH = computeVisibleHeightPx(activity);
        int initTopInset = resolveStatusBarHeightPx(activity);
        int initNavInset = resolveNavBarInsetPx(activity);
        int sideGap = FlxUiKit.dp(activity, 12);
        int bottomGap = FlxUiKit.dp(activity, 12);
        int topGap = FlxUiKit.dp(activity, 24);
        int surfaceColor = cardSurface ? p.bgCard : p.bgCanvas;
        int cardSidePad = FlxUiKit.dp(activity, 16);
        int cardBotPad = FlxUiKit.dp(activity, 16);
        int reservedHeaderFooter = FlxUiKit.dp(activity,
            (footerView != null ? 156 : 96) + (stickySubHeaderView != null ? 48 : 0));

        int initMaxCardH = Math.max(FlxUiKit.dp(activity, 220),
            Math.min(screenH - initTopInset - initNavInset - FlxUiKit.dp(activity, 48), (int) (screenH * 0.82f)));

        FrameLayout overlay = new FrameLayout(activity);
        if (activity.getWindow() != null && activity.getWindow().getDecorView() != null) {
            overlay.setLayoutDirection(activity.getWindow().getDecorView().getLayoutDirection());
        }
        overlay.setBackgroundColor(Color.TRANSPARENT);
        overlay.setPadding(sideGap, initTopInset + topGap, sideGap, initNavInset + bottomGap);
        overlay.setOnClickListener(v -> dialog.dismiss());

        FlxResponsiveLayout.Tier tier = FlxResponsiveLayout.resolveTier(activity);
        boolean wideModal = FlxResponsiveLayout.usesSidebar(tier);
        int modalWidthPx = wideModal
            ? Math.min(FlxUiKit.dp(activity, FlxResponsiveLayout.MODAL_MAX_WIDTH_DP),
                Math.max(FlxUiKit.dp(activity, 320), activity.getResources().getDisplayMetrics().widthPixels - FlxUiKit.dp(activity, 48)))
            : FrameLayout.LayoutParams.MATCH_PARENT;

        MaxHeightLinearLayout sheet = new MaxHeightLinearLayout(activity, initMaxCardH);
        sheet.setOrientation(LinearLayout.VERTICAL);
        sheet.setBackground(FlxUiKit.roundedRect(activity, surfaceColor, p.borderStrong, wideModal ? 14 : 18));
        sheet.setPadding(cardSidePad, FlxUiKit.dp(activity, wideModal ? 14 : 10), cardSidePad, cardBotPad);
        sheet.setClipToOutline(true);
        sheet.setClickable(true);
        sheet.setLayoutParams(new FrameLayout.LayoutParams(
            modalWidthPx, FrameLayout.LayoutParams.WRAP_CONTENT, wideModal ? Gravity.CENTER : Gravity.BOTTOM
        ));

        if (!wideModal) {
            View grab = new View(activity);
            grab.setBackground(FlxUiKit.roundedRect(activity, p.borderStrong, 0, 2));
            LinearLayout.LayoutParams gLp = new LinearLayout.LayoutParams(FlxUiKit.dp(activity, 36), FlxUiKit.dp(activity, 4));
            gLp.gravity = Gravity.CENTER_HORIZONTAL;
            gLp.bottomMargin = FlxUiKit.dp(activity, 10);
            grab.setLayoutParams(gLp);
            sheet.addView(grab);
        }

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

        if (stickySubHeaderView != null) {
            LinearLayout.LayoutParams shLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            shLp.bottomMargin = FlxUiKit.dp(activity, 10);
            stickySubHeaderView.setLayoutParams(shLp);
            sheet.addView(stickySubHeaderView);
        }

        int initMaxBodyH = Math.max(FlxUiKit.dp(activity, 140), initMaxCardH - reservedHeaderFooter);
        MaxHeightScrollView sv = new MaxHeightScrollView(activity, initMaxBodyH);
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

        overlay.addView(sheet);
        overlay.setOnApplyWindowInsetsListener((v, insets) -> {
            int topIn = initTopInset;
            int botIn = initNavInset;
            if (Build.VERSION.SDK_INT >= 30) {
                int sysTop = insets.getInsets(WindowInsets.Type.statusBars()).top;
                int navBot = insets.getInsets(WindowInsets.Type.navigationBars()).bottom;
                int imeBot = insets.getInsets(WindowInsets.Type.ime()).bottom;
                topIn = Math.max(sysTop, initTopInset);
                botIn = Math.max(Math.max(navBot, imeBot), initNavInset);
            } else {
                @SuppressWarnings("deprecation") int sTop = insets.getSystemWindowInsetTop();
                @SuppressWarnings("deprecation") int sBot = insets.getSystemWindowInsetBottom();
                topIn = Math.max(sTop, initTopInset);
                botIn = Math.max(sBot, initNavInset);
            }
            v.setPadding(sideGap, topIn + topGap, sideGap, botIn + bottomGap);
            int availH = Math.max(FlxUiKit.dp(activity, 200), screenH - topIn - botIn - FlxUiKit.dp(activity, 48));
            int capH = Math.min(availH, (int) (screenH * 0.82f));
            sheet.setMaxHeight(capH);
            sv.setMaxHeight(Math.max(FlxUiKit.dp(activity, 110), capH - reservedHeaderFooter));
            return insets;
        });

        dialog.setContentView(overlay);
        Window w = dialog.getWindow();
        if (w != null) {
            w.getDecorView().setPadding(0, 0, 0, 0);
            w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            w.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
            w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
            w.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS | WindowManager.LayoutParams.FLAG_DIM_BEHIND);
            w.setStatusBarColor(Color.TRANSPARENT);
            w.setNavigationBarColor(Color.TRANSPARENT);
            if (Build.VERSION.SDK_INT >= 30) w.setDecorFitsSystemWindows(false);
            if (Build.VERSION.SDK_INT >= 29) w.setNavigationBarContrastEnforced(false);
            WindowManager.LayoutParams lp = w.getAttributes();
            lp.gravity = Gravity.BOTTOM;
            lp.dimAmount = p.isLightSurface ? 0.36f : 0.56f;
            w.setAttributes(lp);
        }
        dialog.show();
        overlay.requestApplyInsets();
        return dialog;
    }

    static int computeVisibleHeightPx(Activity act) {
        try { if (Build.VERSION.SDK_INT >= 30) return act.getWindowManager().getCurrentWindowMetrics().getBounds().height(); }
        catch (Throwable ignored) { }
        DisplayMetrics dm = act.getResources().getDisplayMetrics();
        return dm != null ? dm.heightPixels : 2000;
    }

    static int resolveNavBarInsetPx(Activity act) { return resolveSystemBarInsetPx(act, false); }
    static int resolveStatusBarHeightPx(Activity act) { return resolveSystemBarInsetPx(act, true); }

    private static int resolveSystemBarInsetPx(Activity act, boolean top) {
        try {
            View decor = act.getWindow() != null ? act.getWindow().getDecorView() : null;
            WindowInsets root = decor != null ? decor.getRootWindowInsets() : null;
            if (root != null) {
                if (Build.VERSION.SDK_INT >= 30) {
                    int v = top ? root.getInsets(WindowInsets.Type.statusBars()).top : root.getInsets(WindowInsets.Type.navigationBars()).bottom;
                    if (v > 0) return v;
                } else {
                    @SuppressWarnings("deprecation") int v = top ? root.getSystemWindowInsetTop() : root.getSystemWindowInsetBottom();
                    if (v > 0) return v;
                }
            }
        } catch (Throwable ignored) { }
        int id = act.getResources().getIdentifier(top ? "status_bar_height" : "navigation_bar_height", "dimen", "android");
        return id > 0 ? act.getResources().getDimensionPixelSize(id) : FlxUiKit.dp(act, top ? 28 : 24);
    }

    private static final class MaxHeightLinearLayout extends LinearLayout {
        private int maxH;
        MaxHeightLinearLayout(Context ctx, int maxH) { super(ctx); this.maxH = maxH; }
        void setMaxHeight(int h) { if (this.maxH != h) { this.maxH = h; requestLayout(); } }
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
