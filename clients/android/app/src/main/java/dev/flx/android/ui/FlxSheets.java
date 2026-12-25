// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Typeface;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import java.util.List;
import java.util.Locale;

/**
 * Top mobile navigation headers & cleanly dismissible themed Bottom Sheets for `FlxMainActivity`.
 */
public final class FlxSheets {
    public interface HeaderActions {
        void onScan();
        void onAddNode();
        void onAddRule();
        void onPingAll();
        void onRefreshAll();
        void onProxyMore();
        void onOpenPairSheet();
        void onSelectProxySub(String sub);
        void onSettingsBack();
        void onRefreshPermissions();
        void onExportLogs();
    }

    private static Dialog activeDialog;

    private FlxSheets() { }

    public static void dismissActive() {
        Dialog d = activeDialog;
        activeDialog = null;
        if (d != null) {
            try { if (d.isShowing()) d.dismiss(); } catch (Throwable ignored) { }
        }
    }

    private static Dialog track(Dialog d) {
        activeDialog = d;
        d.setOnDismissListener(dialog -> {
            if (activeDialog == dialog) activeDialog = null;
        });
        return d;
    }

    public static View buildNavHeader(
        Activity act,
        FlxPalette p,
        FlxStrings s,
        int currentTab,
        String proxySubTab,
        String settingsSubPage,
        String meshOnlineBadge,
        HeaderActions ha
    ) {
        LinearLayout header = new LinearLayout(act);
        header.setOrientation(LinearLayout.VERTICAL);
        header.setBackgroundColor(p.barChrome());

        LinearLayout bar = new LinearLayout(act);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setMinimumHeight(FlxUiKit.dp(act, 48));
        bar.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 8));

        if (currentTab == 0) {
            ImageView logo = new ImageView(act);
            logo.setImageResource(p.isLightSurface
                ? dev.flx.android.R.drawable.ic_flx_logo_light
                : dev.flx.android.R.drawable.ic_flx_logo_dark);
            LinearLayout.LayoutParams lLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 24), FlxUiKit.dp(act, 24));
            lLp.setMarginEnd(FlxUiKit.dp(act, 7));
            logo.setLayoutParams(lLp);
            bar.addView(logo);
            TextView brand = FlxUiKit.heading(act, p, "flx", 18);
            brand.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(brand);
            View scan = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.SCAN, false, v -> ha.onScan());
            ((LinearLayout.LayoutParams) scan.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            bar.addView(scan);
            bar.addView(FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true, v -> ha.onAddNode()));
        } else if (currentTab == 1) {
            TextView title = FlxUiKit.heading(act, p, s.t("tab.nodes"), 18);
            title.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(title);
            boolean isNodes = !"rules".equals(proxySubTab);
            View plus = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true,
                v -> { if (isNodes) ha.onAddNode(); else ha.onAddRule(); });
            ((LinearLayout.LayoutParams) plus.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            bar.addView(plus);
            if (isNodes) {
                bar.addView(FlxUiKit.groupedActionPill(act, p,
                    new FlxIcons.Kind[]{FlxIcons.Kind.SPEED, FlxIcons.Kind.REFRESH, FlxIcons.Kind.MORE},
                    new View.OnClickListener[]{v -> ha.onPingAll(), v -> ha.onRefreshAll(), v -> ha.onProxyMore()}));
            } else {
                bar.addView(FlxUiKit.groupedActionPill(act, p,
                    new FlxIcons.Kind[]{FlxIcons.Kind.SEARCH, FlxIcons.Kind.MORE},
                    new View.OnClickListener[]{v -> ha.onProxyMore(), v -> ha.onProxyMore()}));
            }
        } else if (currentTab == 2) {
            TextView title = FlxUiKit.heading(act, p, s.t("tab.mesh"), 18);
            bar.addView(title);
            TextView badge = FlxUiKit.muted(act, p, "  " + meshOnlineBadge, 11);
            badge.setTypeface(Typeface.MONOSPACE);
            badge.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(badge);
            View scan = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.SCAN, false, v -> ha.onScan());
            ((LinearLayout.LayoutParams) scan.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            bar.addView(scan);
            bar.addView(FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true, v -> ha.onOpenPairSheet()));
        } else if (settingsSubPage != null && !settingsSubPage.isEmpty()) {
            LinearLayout back = new LinearLayout(act);
            back.setOrientation(LinearLayout.HORIZONTAL);
            back.setGravity(Gravity.CENTER_VERTICAL);
            back.setOnClickListener(v -> ha.onSettingsBack());
            ImageView bIc = new ImageView(act);
            bIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.BACK, p.textPrimary, FlxUiKit.dp(act, 16)));
            bIc.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 16)));
            back.addView(bIc);
            back.addView(FlxUiKit.label(act, p, s.t("common.back"), 14, false));
            bar.addView(back);

            TextView subTitle = FlxUiKit.heading(act, p, SettingsTabView.subPageTitle(s, settingsSubPage), 16);
            subTitle.setGravity(Gravity.CENTER);
            subTitle.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(subTitle);

            if ("permissions".equals(settingsSubPage)) {
                bar.addView(headerChipBtn(act, p, s.t("set.perm_refresh"), v -> ha.onRefreshPermissions()));
            } else if ("logs".equals(settingsSubPage)) {
                bar.addView(headerChipBtn(act, p, s.t("set.logs_export"), v -> ha.onExportLogs()));
            } else {
                View spacer = new View(act);
                spacer.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 48), 1));
                bar.addView(spacer);
            }
        } else {
            bar.addView(FlxUiKit.heading(act, p, s.t("settings.title"), 18));
        }
        header.addView(bar);

        if (currentTab == 1) {
            LinearLayout subNav = new LinearLayout(act);
            subNav.setPadding(FlxUiKit.dp(act, 14), 0, FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 10));
            subNav.addView(FlxUiKit.segmentedControl(
                act, p, new String[]{"nodes", "rules"},
                new String[]{s.t("proxy.sub_nodes"), s.t("proxy.sub_rules")},
                proxySubTab, ha::onSelectProxySub
            ), new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
            header.addView(subNav);
        }
        return header;
    }

    private static TextView headerChipBtn(Activity act, FlxPalette p, String label, View.OnClickListener onClick) {
        TextView btn = FlxUiKit.secondaryButton(act, p, label, onClick);
        btn.setMinHeight(FlxUiKit.dp(act, 28));
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        btn.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4));
        return btn;
    }

    public static void showFeedbackModal(
        Activity act, FlxPalette p, FlxStrings s, V1RuntimeState v1State, FlxV1Panels.V1Callbacks cb
    ) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        View body = FlxV1Panels.buildZeroTabFeedbackView(act, p, s, v1State, cb, () -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("fb.title"), body, true));
    }

    public static void showModeSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, FlxRulesAuditStore rules, Runnable refresh
    ) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        String cur = store.getRoutingMode();
        String[][] opts = {
            {"rule", s.t("home.mode_rule"), s.t("home.mode_rule_desc")},
            {"global", s.t("home.mode_global"), s.t("home.mode_global_desc")}
        };
        for (int i = 0; i < opts.length; i++) {
            final String k = opts[i][0];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(pickRow(act, p, opts[i][1], opts[i][2], k.equals(cur), v -> {
                store.setRoutingMode(k);
                rules.appendLog("me", "mode.set", k);
                if (dlg[0] != null) dlg[0].dismiss();
                refresh.run();
            }));
        }
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("home.mode_sheet_title"), card));
    }

    public static void showStrategySheet(Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, Runnable refresh) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        boolean auto = store.isAutoSelectExit();
        card.addView(pickRow(act, p, s.t("home.strat_fastest"), s.t("home.strat_fastest_desc"), auto, v -> {
            store.setAutoSelectExit(true);
            if (dlg[0] != null) dlg[0].dismiss();
            refresh.run();
        }));
        card.addView(FlxUiKit.hairline(act, p, 0));
        card.addView(pickRow(act, p, s.t("home.strat_manual"), s.t("home.strat_manual_desc"), !auto, v -> {
            store.setAutoSelectExit(false);
            if (dlg[0] != null) dlg[0].dismiss();
            refresh.run();
        }));
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("home.cell_strategy"), card));
    }

    public static void showExitNodeSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, String titleKey, Runnable refresh
    ) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        String selId = store.getSelectedNodeId();
        List<FlxNode> nodes = store.getNodes();
        for (int i = 0; i < nodes.size(); i++) {
            FlxNode n = nodes.get(i);
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            String sub = n.protocol.toUpperCase(Locale.US) + " \u00B7 " + FlxFfiBridge.formatLatencyMs(n.rttMs);
            card.addView(pickRow(act, p, n.name, sub, n.id.equals(selId), v -> {
                store.setSelectedNodeId(n.id);
                store.setAutoSelectExit(false);
                if (dlg[0] != null) dlg[0].dismiss();
                refresh.run();
            }));
        }
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t(titleKey), card));
    }

    public static void showAddNodeSheet(Activity act, FlxPalette p, FlxStrings s, NodesTabView.Callbacks cb) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        View body = NodesTabView.buildAddSubSheetContent(act, p, s, cb, () -> { if (dlg[0] != null) dlg[0].dismiss(); });
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("nodes.title"), body));
    }

    public static void showAddRuleSheet(
        Activity act, FlxPalette p, FlxStrings s, String prefillDomain, ProxyRulesView.Callbacks cb
    ) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        View body = ProxyRulesView.buildAddRuleSheetContent(act, p, s, prefillDomain, cb, () -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("rules.add_rule"), body));
    }

    public static void showPairGenerateSheet(
        Activity act, FlxPalette p, FlxStrings s, MeshLocalServer server, MeshTabView.Callbacks cb
    ) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        View body = MeshTabView.buildPairGenerateSheet(act, p, s, server, cb, () -> { if (dlg[0] != null) dlg[0].dismiss(); });
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("mesh.pair_sheet_gen"), body));
    }

    public static void showPairInputSheet(Activity act, FlxPalette p, FlxStrings s, MeshTabView.Callbacks cb) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        View body = MeshTabView.buildPairInputSheet(act, p, s, cb, () -> { if (dlg[0] != null) dlg[0].dismiss(); });
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("mesh.pair_sheet_in"), body));
    }

    public static void showLanguageSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, SettingsTabView.Callbacks cb
    ) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        String cur = store.getLocaleId();
        for (int i = 0; i < FlxStrings.LOCALE_OPTIONS.length; i++) {
            final String id = FlxStrings.LOCALE_OPTIONS[i][0];
            String lbl = "system".equals(id) ? s.t("settings.theme_system") : FlxStrings.LOCALE_OPTIONS[i][1];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(pickRow(act, p, lbl, null, id.equals(cur), v -> {
                if (dlg[0] != null) dlg[0].dismiss();
                cb.onSelectLocale(id);
            }));
        }
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("settings.language"), card));
    }

    public static void showDnsSheet(Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, Runnable refresh) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        String cur = store.getDnsMode();
        String[][] opts = {
            {"auto", s.t("set.adv_dns_auto")},
            {"doh", s.t("set.adv_dns_doh")},
            {"system", s.t("set.adv_dns_sys")}
        };
        for (int i = 0; i < opts.length; i++) {
            final String id = opts[i][0];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(pickRow(act, p, opts[i][1], null, id.equals(cur), v -> {
                store.setDnsMode(id);
                if (dlg[0] != null) dlg[0].dismiss();
                refresh.run();
            }));
        }
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("set.adv_dns"), card));
    }

    public static void showActionMenu(Activity act, FlxPalette p, String title, String[] items, Runnable[] actions) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        for (int i = 0; i < items.length; i++) {
            final int idx = i;
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(pickRow(act, p, items[i], null, false, v -> {
                if (dlg[0] != null) dlg[0].dismiss();
                actions[idx].run();
            }));
        }
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, title, card));
    }

    public static void showFallbackActionSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxRulesAuditStore rulesStore, Runnable refresh
    ) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        String cur = rulesStore.getFallbackAction();
        String[][] opts = {
            {"proxy", s.t("rules.out_proxy")},
            {"direct", s.t("rules.out_direct")},
            {"reject", s.t("rules.out_reject")}
        };
        for (int i = 0; i < opts.length; i++) {
            final String k = opts[i][0];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(pickRow(act, p, opts[i][1], null, k.equals(cur), v -> {
                rulesStore.setFallbackAction(k);
                if (dlg[0] != null) dlg[0].dismiss();
                refresh.run();
            }));
        }
        dlg[0] = track(FlxUiKit.showBottomSheet(act, p, s.t("rules.final_title"), card));
    }

    public static void showRuleMenu(Activity act, FlxPalette p, FlxStrings s, UserRule r, ProxyRulesView.Callbacks cb) {
        showActionMenu(act, p, ProxyRulesView.humanRuleTitle(s, r),
            new String[]{s.t("common.delete")},
            new Runnable[]{() -> cb.onDeleteRule(r.id)});
    }

    private static View pickRow(
        Activity act, FlxPalette p, String title, String sub, boolean selected, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 11));
        row.setOnClickListener(onClick);
        LinearLayout col = new LinearLayout(act);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.label(act, p, title, 14, false));
        if (sub != null && !sub.isEmpty()) col.addView(FlxUiKit.muted(act, p, sub, 11));
        row.addView(col);
        if (selected) {
            ImageView chk = new ImageView(act);
            chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, FlxUiKit.dp(act, 16)));
            chk.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 16)));
            row.addView(chk);
        }
        return row;
    }
}
