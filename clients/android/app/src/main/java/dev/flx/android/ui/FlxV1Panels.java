// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Build;
import android.text.TextUtils;
import android.util.DisplayMetrics;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxV1Models.HomeSummaryCell;
import java.util.List;

/**
 * Exact confirmed `flx-design.html` navigation chrome:
 * - Phone 4-tab bottom bar (`首页 / 代理 / 组网 / 设置` -> indices 0, 1, 2, 4)
 * - Draggable floating monochrome Feedback bubble (`40x40dp`, v1 position/style matching v2 AI bubble;
 *   tapping opens Desktop-consistent Feedback Modal floating over the current screen)
 * - Tablet sidebar (`首页 / 代理 / 组网` + footer `反馈` modal trigger + `设置`)
 */
public final class FlxV1Panels {
    public interface V1Callbacks {
        void onExportBackupSaf();
        void onImportBackupSaf();
        void onResetPreferences();
        void onPickFeedbackImage();
        void onStateChanged();
    }

    public interface NavCallbacks {
        void onSelectTab(int tabIndex);
    }

    public static View buildTabletSidebar(
        Context ctx, FlxPalette p, FlxStrings s, int currentTab,
        boolean collapsed, int widthDp, String themeId,
        NavCallbacks cb, Runnable onOpenFeedback, Runnable onToggleCollapse, FlxUiKit.ModeSelectListener onThemeSelect
    ) {
        LinearLayout sb = new LinearLayout(ctx);
        sb.setOrientation(LinearLayout.VERTICAL);
        sb.setBackgroundColor(p.bgSidebar);
        sb.setPaddingRelative(FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10));
        int resolvedW = collapsed ? FlxResponsiveLayout.SIDEBAR_COLLAPSED_DP : Math.max(FlxResponsiveLayout.SIDEBAR_MIN_DP, widthDp);
        sb.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, resolvedW), LinearLayout.LayoutParams.MATCH_PARENT));

        LinearLayout hdr = new LinearLayout(ctx);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPaddingRelative(FlxUiKit.dp(ctx, 4), 0, FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 12));
        if (!collapsed) {
            TextView brand = FlxUiKit.heading(ctx, p, "flx", 16);
            brand.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            hdr.addView(brand);
        }
        if (onToggleCollapse != null) {
            FrameLayout tog = new FrameLayout(ctx);
            int sz = FlxUiKit.dp(ctx, 28);
            tog.setLayoutParams(new LinearLayout.LayoutParams(sz, sz));
            tog.setBackground(FlxUiKit.pressableRect(ctx, Color.TRANSPARENT, 0, 6, !p.isLightSurface, false));
            ImageView iv = new ImageView(ctx);
            iv.setImageDrawable(FlxIcons.create(collapsed ? FlxIcons.Kind.CHEVRON_RIGHT : FlxIcons.Kind.BACK, p.textSecondary, FlxUiKit.dp(ctx, 15)));
            iv.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15), Gravity.CENTER));
            tog.addView(iv);
            tog.setOnClickListener(v -> onToggleCollapse.run());
            hdr.addView(tog);
        }
        sb.addView(hdr);

        FlxIcons.Kind[] icons = {FlxIcons.Kind.HOME, FlxIcons.Kind.NODES, FlxIcons.Kind.MESH};
        String[] primary = {s.t("tab.home"), s.t("tab.nodes"), s.t("tab.mesh")};
        for (int i = 0; i < 3; i++) {
            final int idx = i;
            sb.addView(sidebarButton(ctx, p, icons[i], primary[i], currentTab == i, collapsed, v -> cb.onSelectTab(idx)));
        }
        View spacer = new View(ctx);
        spacer.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        sb.addView(spacer);
        sb.addView(sidebarButton(ctx, p, FlxIcons.Kind.FEEDBACK, s.t("tab.feedback"), false, collapsed, v -> onOpenFeedback.run()));
        sb.addView(sidebarButton(ctx, p, FlxIcons.Kind.SETTINGS, s.t("tab.settings"), currentTab == 4, collapsed, v -> cb.onSelectTab(4)));

        if (onThemeSelect != null) {
            String curTheme = themeId == null ? "system" : themeId;
            if (collapsed) {
                String nextTheme = "system".equals(curTheme) ? "light" : ("light".equals(curTheme) ? "dark" : "system");
                View cycleBtn = sidebarButton(ctx, p, FlxIcons.Kind.SLIDERS, s.t("settings.theme_system"), false, true, v -> onThemeSelect.onSelectMode(nextTheme));
                sb.addView(cycleBtn);
            } else {
                LinearLayout seg = FlxUiKit.segmentedControl(
                    ctx, p,
                    new String[]{"system", "light", "dark"},
                    new String[]{s.t("settings.theme_system"), s.t("settings.theme_light"), s.t("settings.theme_dark")},
                    curTheme,
                    onThemeSelect
                );
                LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                slp.topMargin = FlxUiKit.dp(ctx, 8);
                seg.setLayoutParams(slp);
                sb.addView(seg);
            }
        }
        return sb;
    }

    private static View sidebarButton(
        Context ctx, FlxPalette p, FlxIcons.Kind icon, String label, boolean active, boolean collapsed, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(collapsed ? Gravity.CENTER : Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(FlxUiKit.dp(ctx, 36));
        row.setPaddingRelative(FlxUiKit.dp(ctx, collapsed ? 4 : 9), FlxUiKit.dp(ctx, 7), FlxUiKit.dp(ctx, collapsed ? 4 : 9), FlxUiKit.dp(ctx, 7));
        row.setBackground(FlxUiKit.pressableRect(ctx, active ? p.bgSidebarActive : Color.TRANSPARENT, 0, 7, !p.isLightSurface, false));
        row.setOnClickListener(onClick);
        int fg = active ? p.textPrimary : p.textSecondary;
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(icon, fg, FlxUiKit.dp(ctx, 17)));
        LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 17), FlxUiKit.dp(ctx, 17));
        if (!collapsed) ilp.setMarginEnd(FlxUiKit.dp(ctx, 8));
        iv.setLayoutParams(ilp);
        row.addView(iv);
        if (!collapsed) {
            TextView tv = FlxUiKit.label(ctx, p, label, 13, !active);
            tv.setTextColor(fg);
            if (active) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
            tv.setSingleLine(true);
            tv.setEllipsize(TextUtils.TruncateAt.END);
            row.addView(tv);
        }
        return row;
    }

    /** Confirmed 4-tab Phone Bottom Bar (`首页 / 代理 / 组网 / 设置`). */
    public static View buildPhoneBottomNav(Context ctx, FlxPalette p, FlxStrings s, int currentTab, NavCallbacks cb) {
        LinearLayout nav = new LinearLayout(ctx);
        nav.setOrientation(LinearLayout.HORIZONTAL);
        nav.setBackgroundColor(p.barChrome());
        nav.setPadding(FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 10));

        int[] tabIds = {0, 1, 2, 4};
        FlxIcons.Kind[] icons = {
            FlxIcons.Kind.HOME, FlxIcons.Kind.NODES, FlxIcons.Kind.MESH, FlxIcons.Kind.SETTINGS
        };
        String[] labels = {
            s.t("tab.home"), s.t("tab.nodes"), s.t("tab.mesh"), s.t("tab.settings")
        };

        for (int i = 0; i < 4; i++) {
            final int idx = tabIds[i];
            boolean active = currentTab == idx;
            int color = active ? p.textPrimary : p.textMuted;
            LinearLayout item = new LinearLayout(ctx);
            item.setOrientation(LinearLayout.VERTICAL);
            item.setGravity(Gravity.CENTER);
            item.setMinimumHeight(FlxUiKit.dp(ctx, 48));
            item.setBackground(FlxUiKit.pressableRect(ctx, Color.TRANSPARENT, 0, 10, !p.isLightSurface, false));
            item.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            item.setOnClickListener(v -> cb.onSelectTab(idx));

            ImageView iv = new ImageView(ctx);
            iv.setImageDrawable(FlxIcons.create(icons[i], color, FlxUiKit.dp(ctx, 20)));
            iv.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 20), FlxUiKit.dp(ctx, 20)));
            item.addView(iv);

            TextView tv = new TextView(ctx);
            tv.setText(labels[i]);
            tv.setTextColor(color);
            tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 10);
            tv.setSingleLine(true);
            tv.setEllipsize(TextUtils.TruncateAt.END);
            tv.setGravity(Gravity.CENTER);
            tv.setPadding(FlxUiKit.dp(ctx, 2), 0, FlxUiKit.dp(ctx, 2), 0);
            if (Build.VERSION.SDK_INT >= 26) {
                tv.setAutoSizeTextTypeUniformWithConfiguration(8, 10, 1, TypedValue.COMPLEX_UNIT_SP);
            }
            if (active) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
            LinearLayout.LayoutParams tl = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            tl.topMargin = FlxUiKit.dp(ctx, 3);
            tv.setLayoutParams(tl);
            item.addView(tv);
            nav.addView(item);
        }
        return nav;
    }

    /**
     * Draggable floating monochrome Feedback bubble (`40x40dp`, v1 -> v2 AI bubble slot):
     * - Default position: bottom-end (`inset-inline-end: 14dp`, `bottom: 84dp` above the 4-tab bar).
     * - Drag smoothly anywhere inside safe screen bounds; tap (< 6dp travel) opens Feedback Modal.
     */
    public static View buildDraggableFeedbackFab(
        Context ctx, FlxPalette p, FlxStrings s, int[] savedTranslationPx, Runnable onTap
    ) {
        int size = FlxUiKit.dp(ctx, 40);
        FrameLayout fab = new FrameLayout(ctx);
        fab.setContentDescription(s.t("fb.title"));
        fab.setBackground(FlxUiKit.pressableOval(ctx, p.bgCard, p.borderStrong, !p.isLightSurface, false));
        fab.setElevation(FlxUiKit.dp(ctx, 4));

        ImageView ic = new ImageView(ctx);
        ic.setImageDrawable(FlxIcons.create(FlxIcons.Kind.FEEDBACK, p.textPrimary, FlxUiKit.dp(ctx, 20)));
        ic.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 20), FlxUiKit.dp(ctx, 20), Gravity.CENTER));
        fab.addView(ic);

        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(size, size, Gravity.BOTTOM | Gravity.END);
        lp.setMarginEnd(FlxUiKit.dp(ctx, 14));
        lp.bottomMargin = FlxUiKit.dp(ctx, 84);
        fab.setLayoutParams(lp);

        if (savedTranslationPx != null && savedTranslationPx.length >= 2) {
            fab.setTranslationX(savedTranslationPx[0]);
            fab.setTranslationY(savedTranslationPx[1]);
        }

        final float[] downRaw = {0f, 0f};
        final float[] startTrans = {0f, 0f};
        final boolean[] dragged = {false};
        final float slopPx = FlxUiKit.dp(ctx, 6);

        fab.setOnTouchListener((v, ev) -> {
            int act = ev.getActionMasked();
            if (act == MotionEvent.ACTION_DOWN) {
                downRaw[0] = ev.getRawX();
                downRaw[1] = ev.getRawY();
                startTrans[0] = v.getTranslationX();
                startTrans[1] = v.getTranslationY();
                dragged[0] = false;
                return true;
            }
            if (act == MotionEvent.ACTION_MOVE) {
                float dx = ev.getRawX() - downRaw[0];
                float dy = ev.getRawY() - downRaw[1];
                if (!dragged[0] && Math.hypot(dx, dy) > slopPx) dragged[0] = true;
                if (dragged[0]) {
                    DisplayMetrics dm = ctx.getResources().getDisplayMetrics();
                    float maxLeft = -(dm.widthPixels - size - FlxUiKit.dp(ctx, 28));
                    float maxRight = FlxUiKit.dp(ctx, 4);
                    float maxUp = -(dm.heightPixels - size - FlxUiKit.dp(ctx, 200));
                    float maxDown = FlxUiKit.dp(ctx, 10);
                    float nx = Math.max(maxLeft, Math.min(maxRight, startTrans[0] + dx));
                    float ny = Math.max(maxUp, Math.min(maxDown, startTrans[1] + dy));
                    v.setTranslationX(nx);
                    v.setTranslationY(ny);
                }
                return true;
            }
            if (act == MotionEvent.ACTION_UP || act == MotionEvent.ACTION_CANCEL) {
                if (dragged[0]) {
                    if (savedTranslationPx != null && savedTranslationPx.length >= 2) {
                        savedTranslationPx[0] = Math.round(v.getTranslationX());
                        savedTranslationPx[1] = Math.round(v.getTranslationY());
                    }
                } else if (act == MotionEvent.ACTION_UP && onTap != null) {
                    onTap.run();
                }
                return true;
            }
            return false;
        });
        return fab;
    }

    public static LinearLayout buildUniformHomeGrid(
        Context ctx, FlxPalette p, List<HomeSummaryCell> cells, boolean isTablet
    ) {
        LinearLayout box = FlxUiKit.mobCard(ctx, p);
        if (isTablet) {
            LinearLayout row = new LinearLayout(ctx);
            row.setOrientation(LinearLayout.HORIZONTAL);
            for (HomeSummaryCell cell : cells) row.addView(buildSummaryCell(ctx, p, cell));
            box.addView(row);
        } else {
            LinearLayout r1 = new LinearLayout(ctx);
            r1.setOrientation(LinearLayout.HORIZONTAL);
            r1.addView(buildSummaryCell(ctx, p, cells.get(0)));
            r1.addView(FlxUiKit.vHairline(ctx, p));
            r1.addView(buildSummaryCell(ctx, p, cells.get(1)));
            box.addView(r1);
            box.addView(FlxUiKit.hairline(ctx, p, 0));
            LinearLayout r2 = new LinearLayout(ctx);
            r2.setOrientation(LinearLayout.HORIZONTAL);
            r2.addView(buildSummaryCell(ctx, p, cells.get(2)));
            r2.addView(FlxUiKit.vHairline(ctx, p));
            r2.addView(buildSummaryCell(ctx, p, cells.get(3)));
            box.addView(r2);
        }
        return box;
    }

    private static View buildSummaryCell(Context ctx, FlxPalette p, HomeSummaryCell cell) {
        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.muted(ctx, p, cell.line1Label, 10));
        col.addView(FlxUiKit.heading(ctx, p, cell.line2Value, 13));
        TextView l3 = FlxUiKit.muted(ctx, p, cell.line3Detail, 10);
        l3.setTypeface(Typeface.MONOSPACE);
        col.addView(l3);
        return col;
    }
}
