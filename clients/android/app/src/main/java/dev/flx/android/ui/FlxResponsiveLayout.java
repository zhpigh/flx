// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.Context;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Build;
import android.text.TextUtils;
import android.util.DisplayMetrics;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import dev.flx.android.vpn.FlxVpnService;
import java.util.List;

/**
 * Unified 3-tier live-adaptive responsive layout engine for Android Phones, Foldables,
 * Tablets, Split-Screen / Freeform, and Desktop/DeX windows matching `flx-design.html`:
 * - Tier 1 `COMPACT` (`< 600dp`): Phone 4-tab bottom bar + floating Feedback bubble.
 * - Tier 2 `MEDIUM` (`600..899dp`): iPadOS-style collapsible left sidebar (`168dp`/`72dp`) + 2-pane Settings.
 * - Tier 3 `EXPANDED` (`>= 900dp`): Desktop layout with resizable sidebar (`156..260dp`), centered `820dp` stage (`24dp` pad), 2-col Mesh.
 */
public final class FlxResponsiveLayout {
    public static final int MEDIUM_MIN_DP = 600;
    public static final int EXPANDED_MIN_DP = 900;
    public static final int SIDEBAR_DEFAULT_DP = 168;
    public static final int SIDEBAR_COLLAPSED_DP = 72;
    public static final int SIDEBAR_MIN_DP = 156;
    public static final int SIDEBAR_MAX_DP = 260;
    public static final int STAGE_MAX_WIDTH_DP = 820;
    public static final int MODAL_MAX_WIDTH_DP = 468;

    public enum Tier { COMPACT, MEDIUM, EXPANDED }

    private FlxResponsiveLayout() { }

    public static Tier resolveTier(int widthDp) {
        if (widthDp >= EXPANDED_MIN_DP) return Tier.EXPANDED;
        if (widthDp >= MEDIUM_MIN_DP) return Tier.MEDIUM;
        return Tier.COMPACT;
    }

    public static boolean usesSidebar(Tier tier) { return tier != Tier.COMPACT; }

    public static boolean isExpanded(Tier tier) { return tier == Tier.EXPANDED; }

    public static int sidebarWidthDp(Tier tier, boolean collapsed, int customWidthDp) {
        if (collapsed) return SIDEBAR_COLLAPSED_DP;
        if (tier == Tier.EXPANDED && customWidthDp > 0) {
            return Math.max(SIDEBAR_MIN_DP, Math.min(SIDEBAR_MAX_DP, customWidthDp));
        }
        return SIDEBAR_DEFAULT_DP;
    }

    public static int stageMaxWidthDp(Tier tier) { return tier == Tier.EXPANDED ? STAGE_MAX_WIDTH_DP : 0; }

    public static int stageHorizontalPadDp(Tier tier) {
        if (tier == Tier.EXPANDED) return 24;
        if (tier == Tier.MEDIUM) return 18;
        return 14;
    }

    /** Ultra-narrow Flip cover screens (`< 360dp`, e.g. 320dp) use 10dp horizontal padding to guarantee zero clipping. */
    public static int stageHorizontalPadDpForWidth(int widthDp) {
        if (widthDp > 0 && widthDp < 360) return 10;
        return stageHorizontalPadDp(resolveTier(widthDp));
    }

    public static int modalMaxWidthDp(Tier tier) { return usesSidebar(tier) ? MODAL_MAX_WIDTH_DP : 0; }

    public static int currentWindowWidthDp(Context ctx) {
        if (ctx == null) return 390;
        DisplayMetrics dm = ctx.getResources().getDisplayMetrics();
        float density = (dm != null && dm.density > 0f) ? dm.density : 1f;
        if (ctx instanceof Activity && Build.VERSION.SDK_INT >= 30) {
            try {
                int px = ((Activity) ctx).getWindowManager().getCurrentWindowMetrics().getBounds().width();
                if (px > 0) return Math.round(px / density);
            } catch (Throwable ignored) { }
        }
        Configuration cfg = ctx.getResources().getConfiguration();
        if (cfg != null && cfg.screenWidthDp > 0) return cfg.screenWidthDp;
        if (dm != null && dm.widthPixels > 0) return Math.round(dm.widthPixels / density);
        return 390;
    }

    public static Tier resolveTier(Context ctx) { return resolveTier(currentWindowWidthDp(ctx)); }

    /** Draggable vertical sidebar resizer for `EXPANDED` (`>= 900dp`); double-tap resets to `168dp`. */
    public static View buildSidebarResizer(
        Context ctx, FlxPalette p, int currentWidthDp,
        java.util.function.IntConsumer onWidthCommitted
    ) {
        View handle = new View(ctx);
        handle.setBackgroundColor(p.borderHairline);
        handle.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 2), LinearLayout.LayoutParams.MATCH_PARENT));
        final float[] downX = {0f};
        final int[] startDp = {currentWidthDp};
        final long[] lastTapMs = {0L};
        handle.setOnTouchListener((v, ev) -> {
            int act = ev.getActionMasked();
            if (act == MotionEvent.ACTION_DOWN) {
                long now = System.currentTimeMillis();
                if (now - lastTapMs[0] < 320L) {
                    lastTapMs[0] = 0L;
                    onWidthCommitted.accept(SIDEBAR_DEFAULT_DP);
                    return true;
                }
                lastTapMs[0] = now;
                downX[0] = ev.getRawX();
                startDp[0] = currentWidthDp;
                return true;
            }
            if (act == MotionEvent.ACTION_UP) {
                float density = ctx.getResources().getDisplayMetrics().density;
                int deltaDp = Math.round((ev.getRawX() - downX[0]) / Math.max(density, 1f));
                if (Math.abs(deltaDp) >= 8) {
                    int next = Math.max(SIDEBAR_MIN_DP, Math.min(SIDEBAR_MAX_DP, startDp[0] + deltaDp));
                    onWidthCommitted.accept(next);
                }
                return true;
            }
            return true;
        });
        return handle;
    }

    /** iPadOS / Desktop 2-pane pushed Settings left sidebar (`‹ 返回` + 6 localized V1 tabs). */
    public static View buildTabletSettingsSidebar(
        Context ctx, FlxPalette p, FlxStrings s, String activeSub, int widthDp,
        Runnable onBackToApp, java.util.function.Consumer<String> onSelectSub
    ) {
        LinearLayout sb = new LinearLayout(ctx);
        sb.setOrientation(LinearLayout.VERTICAL);
        sb.setBackgroundColor(p.bgSidebar);
        sb.setPaddingRelative(FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 12));
        sb.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, Math.max(SIDEBAR_DEFAULT_DP, widthDp)), LinearLayout.LayoutParams.MATCH_PARENT));

        LinearLayout backRow = new LinearLayout(ctx);
        backRow.setOrientation(LinearLayout.HORIZONTAL);
        backRow.setGravity(Gravity.CENTER_VERTICAL);
        backRow.setMinimumHeight(FlxUiKit.dp(ctx, 36));
        backRow.setPaddingRelative(FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 6));
        backRow.setBackground(FlxUiKit.pressableRect(ctx, Color.TRANSPARENT, 0, 7, !p.isLightSurface, false));
        backRow.setOnClickListener(v -> onBackToApp.run());
        ImageView bIc = new ImageView(ctx);
        bIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.BACK, p.textPrimary, FlxUiKit.dp(ctx, 15)));
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15));
        bLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
        bIc.setLayoutParams(bLp);
        backRow.addView(bIc);
        TextView backTv = FlxUiKit.heading(ctx, p, s.t("common.back"), 14);
        backRow.addView(backTv);
        LinearLayout.LayoutParams brLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        brLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        backRow.setLayoutParams(brLp);
        sb.addView(backRow);

        String[] keys = {"general", "open_access", "permissions", "logs", "advanced", "about"};
        FlxIcons.Kind[] icons = {
            FlxIcons.Kind.SLIDERS, FlxIcons.Kind.TERMINAL, FlxIcons.Kind.SHIELD,
            FlxIcons.Kind.LOG, FlxIcons.Kind.CODE, FlxIcons.Kind.INFO
        };
        String cur = (activeSub == null || activeSub.isEmpty()) ? "general" : activeSub;
        for (int i = 0; i < keys.length; i++) {
            final String k = keys[i];
            boolean active = k.equals(cur);
            LinearLayout row = new LinearLayout(ctx);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setMinimumHeight(FlxUiKit.dp(ctx, 36));
            row.setPaddingRelative(FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 7), FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 7));
            row.setBackground(FlxUiKit.pressableRect(ctx, active ? p.bgSidebarActive : Color.TRANSPARENT, 0, 7, !p.isLightSurface, false));
            row.setOnClickListener(v -> onSelectSub.accept(k));
            int fg = active ? p.textPrimary : p.textSecondary;
            ImageView iv = new ImageView(ctx);
            iv.setImageDrawable(FlxIcons.create(icons[i], fg, FlxUiKit.dp(ctx, 16)));
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 16));
            ilp.setMarginEnd(FlxUiKit.dp(ctx, 8));
            iv.setLayoutParams(ilp);
            row.addView(iv);
            TextView tv = FlxUiKit.label(ctx, p, SettingsTabView.subPageTitle(s, k), 13, !active);
            tv.setTextColor(fg);
            if (active) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
            tv.setSingleLine(true);
            tv.setEllipsize(TextUtils.TruncateAt.END);
            row.addView(tv);
            sb.addView(row);
        }
        return sb;
    }

    /** Interactive Tablet/Desktop Home Topology Canvas (`本机 -> flx -> 出口节点` + Mesh peers). */
    public static View buildTopologyCanvas(
        Context ctx, FlxPalette p, FlxStrings s, FlxStateStore store, List<CircleItem> circles,
        Runnable onOpenProxy, Runnable onOpenMesh
    ) {
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        card.setPadding(FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 16));
        card.addView(FlxUiKit.heading(ctx, p, s.t("home.topology_title"), 14));

        boolean on = FlxVpnService.isTunnelActive();
        FlxNode exit = store.getSelectedNode();
        String mode = store.getRoutingMode();
        String modeLbl = "global".equals(mode) ? s.t("home.mode_global")
            : ("direct".equals(mode) ? s.t("home.mode_direct") : s.t("home.mode_rule"));
        String exitLbl = (on && exit != null) ? (exit.iso + " " + exit.name) : s.t("home.off_short");

        LinearLayout chain = new LinearLayout(ctx);
        chain.setOrientation(LinearLayout.HORIZONTAL);
        chain.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        cLp.topMargin = FlxUiKit.dp(ctx, 14);
        cLp.bottomMargin = FlxUiKit.dp(ctx, 14);
        chain.setLayoutParams(cLp);

        chain.addView(topoNode(ctx, p, s.t("home.topo_self"), store.getMeshVirtualIp(), p.statusSuccess, null));
        chain.addView(topoArrow(ctx, p));
        chain.addView(topoNode(ctx, p, "flx", modeLbl, on ? p.statusSuccess : p.textMuted, v -> onOpenProxy.run()));
        chain.addView(topoArrow(ctx, p));
        chain.addView(topoNode(ctx, p, s.t("home.cell_exit"), exitLbl, on ? p.statusSuccess : p.textMuted, v -> onOpenProxy.run()));
        card.addView(chain);

        card.addView(FlxUiKit.hairline(ctx, p, 0));
        LinearLayout meshRow = new LinearLayout(ctx);
        meshRow.setOrientation(LinearLayout.HORIZONTAL);
        meshRow.setGravity(Gravity.CENTER_VERTICAL);
        meshRow.setPadding(0, FlxUiKit.dp(ctx, 12), 0, 0);
        int circleCount = circles != null ? circles.size() : 1;
        String peerInfo = store.getPeerName().isEmpty()
            ? s.t("home.empty_mesh_t1")
            : (store.getPeerName() + " \u00B7 " + store.getPeerEndpoint());
        TextView mTv = FlxUiKit.muted(ctx, p, s.t("home.mesh_sec") + " (" + circleCount + ") \u00B7 " + peerInfo, 12);
        mTv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        meshRow.addView(mTv);
        meshRow.addView(FlxUiKit.ghostAction(ctx, p, s.t("home.manage_mesh"), v -> onOpenMesh.run()));
        card.addView(meshRow);
        return card;
    }

    private static View topoNode(Context ctx, FlxPalette p, String title, String sub, int dotColor, View.OnClickListener click) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        box.setBackground(FlxUiKit.pressableRect(ctx, p.bgExpand, p.borderHairline, 10, !p.isLightSurface, false));
        box.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        if (click != null) box.setOnClickListener(click);
        LinearLayout top = new LinearLayout(ctx);
        top.setOrientation(LinearLayout.HORIZONTAL);
        top.setGravity(Gravity.CENTER_VERTICAL);
        View dot = FlxUiKit.statusDot(ctx, dotColor, 6);
        ((LinearLayout.LayoutParams) dot.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 6));
        top.addView(dot);
        TextView t1 = FlxUiKit.heading(ctx, p, title, 12);
        t1.setSingleLine(true);
        t1.setEllipsize(TextUtils.TruncateAt.END);
        top.addView(t1);
        box.addView(top);
        TextView t2 = FlxUiKit.muted(ctx, p, sub, 10);
        t2.setTypeface(Typeface.MONOSPACE);
        t2.setSingleLine(true);
        t2.setEllipsize(TextUtils.TruncateAt.END);
        box.addView(t2);
        return box;
    }

    /** Attaches a live window-width change observer that dismisses stale popovers & re-renders across fold/unfold/resize. */
    public static void attachLiveResizeObserver(Activity act, View root, Tier currentTier, android.os.Handler main, Runnable onTierChanged) {
        root.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or2, ob) -> {
            int wPx = r - l, oldWPx = or2 - ol;
            if (wPx <= 0 || oldWPx <= 0 || wPx == oldWPx) return;
            float d = Math.max(act.getResources().getDisplayMetrics().density, 1f);
            if (Math.abs(wPx - oldWPx) >= FlxUiKit.dp(act, 24)) FlxSheets.dismissActive();
            if (resolveTier(Math.round(wPx / d)) != currentTier) main.post(onTierChanged);
            else v.requestApplyInsets();
        });
    }

    /** Wraps the Tablet/Expanded sidebar + divider + main pane with status/navigation/cutout window insets. */
    public static View buildAdaptiveSidebarShell(Activity act, FlxPalette p, int dir, View sidebar, View divider, View pane, Tier tier, android.os.Handler main, Runnable onTierChanged) {
        LinearLayout root = new LinearLayout(act);
        root.setLayoutDirection(dir);
        root.setBackgroundColor(p.bgCanvas);
        root.setOrientation(LinearLayout.HORIZONTAL);
        root.addView(sidebar);
        root.addView(divider);
        root.addView(pane);
        root.setOnApplyWindowInsetsListener((v, in) -> {
            int topIn = Build.VERSION.SDK_INT >= 30 ? in.getInsets(android.view.WindowInsets.Type.statusBars() | android.view.WindowInsets.Type.displayCutout()).top : 0;
            int botIn = Build.VERSION.SDK_INT >= 30 ? in.getInsets(android.view.WindowInsets.Type.navigationBars()).bottom : 0;
            if (topIn > 0 || botIn > 0) root.setPadding(0, topIn, 0, botIn);
            return in;
        });
        attachLiveResizeObserver(act, root, tier, main, onTierChanged);
        root.post(root::requestApplyInsets);
        return root;
    }

    /** Wraps the Phone 4-tab layout + draggable Feedback FAB with status/nav/cutout insets and live resize observer. */
    public static View buildAdaptivePhoneShell(Activity act, FlxPalette p, int dir, View mainPane, View botNav, View fab, Tier tier, android.os.Handler main, Runnable onTierChanged) {
        android.widget.FrameLayout ov = new android.widget.FrameLayout(act);
        ov.setLayoutDirection(dir);
        ov.setBackgroundColor(p.bgCanvas);
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setLayoutParams(new android.widget.FrameLayout.LayoutParams(
            android.widget.FrameLayout.LayoutParams.MATCH_PARENT, android.widget.FrameLayout.LayoutParams.MATCH_PARENT
        ));
        root.addView(mainPane);
        root.addView(FlxUiKit.hairline(act, p, 0));
        root.addView(botNav);
        ov.addView(root);
        ov.addView(fab);
        ov.setOnApplyWindowInsetsListener((v, in) -> {
            int topIn = Build.VERSION.SDK_INT >= 30 ? in.getInsets(android.view.WindowInsets.Type.statusBars() | android.view.WindowInsets.Type.displayCutout()).top : 0;
            int botIn = Build.VERSION.SDK_INT >= 30 ? in.getInsets(android.view.WindowInsets.Type.navigationBars()).bottom : 0;
            if (topIn > 0) mainPane.setPadding(0, topIn, 0, 0);
            if (botIn > 0) {
                botNav.setPadding(FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 10) + botIn);
                ((android.widget.FrameLayout.LayoutParams) fab.getLayoutParams()).bottomMargin = FlxUiKit.dp(act, 84) + botIn;
            }
            return in;
        });
        attachLiveResizeObserver(act, ov, tier, main, onTierChanged);
        ov.post(ov::requestApplyInsets);
        return ov;
    }

    /** Wraps scrollable stage content with responsive horizontal padding (10dp on 320dp Flip cover) and centered 820dp cap on EXPANDED. */
    public static View buildStageWrap(Context ctx, Tier tier, boolean isSceneZero, View content) {
        int hPad = FlxUiKit.dp(ctx, stageHorizontalPadDpForWidth(currentWindowWidthDp(ctx)));
        LinearLayout wrap = new LinearLayout(ctx);
        wrap.setOrientation(LinearLayout.VERTICAL);
        wrap.setPadding(hPad, FlxUiKit.dp(ctx, 12), hPad, FlxUiKit.dp(ctx, isSceneZero ? 12 : 24));
        if (isSceneZero) wrap.setGravity(Gravity.CENTER_VERTICAL);
        int maxW = stageMaxWidthDp(tier);
        if (maxW > 0) {
            wrap.setGravity(isSceneZero ? Gravity.CENTER : Gravity.CENTER_HORIZONTAL);
            int maxPx = Math.min(FlxUiKit.dp(ctx, maxW), Math.max(FlxUiKit.dp(ctx, 480), ctx.getResources().getDisplayMetrics().widthPixels - FlxUiKit.dp(ctx, 220)));
            content.setLayoutParams(new LinearLayout.LayoutParams(maxPx, LinearLayout.LayoutParams.WRAP_CONTENT));
        }
        wrap.addView(content);
        return wrap;
    }

    private static View topoArrow(Context ctx, FlxPalette p) {
        TextView tv = new TextView(ctx);
        tv.setText("\u2192");
        tv.setTextColor(p.textMuted);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        tv.setPadding(FlxUiKit.dp(ctx, 6), 0, FlxUiKit.dp(ctx, 6), 0);
        return tv;
    }
}
