// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.List;

/**
 * Bottom sheets & top mobile navigation header for `FlxMainActivity`,
 * keeping every source file cleanly modular and well under the 400-line ceiling.
 */
public final class FlxSheets {
    public interface HeaderActions {
        void onScan();
        void onAddNode();
        void onAddRule();
        void onPingAll();
        void onGeneratePair();
        void onSelectProxySub(String sub);
        void onSettingsBack();
    }

    private FlxSheets() { }

    public static View buildNavHeader(
        Activity act,
        FlxPalette p,
        FlxStrings s,
        int currentTab,
        String proxySubTab,
        String settingsSubPage,
        HeaderActions ha
    ) {
        LinearLayout header = new LinearLayout(act);
        header.setOrientation(LinearLayout.VERTICAL);
        header.setBackgroundColor(p.bgCanvas);

        LinearLayout bar = new LinearLayout(act);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setMinimumHeight(FlxUiKit.dp(act, 48));
        bar.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 8));

        if (currentTab == 0) {
            ImageView logo = new ImageView(act);
            logo.setImageResource(p.isLightSurface ? dev.flx.android.R.drawable.ic_launcher_light : dev.flx.android.R.drawable.ic_launcher);
            LinearLayout.LayoutParams lLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 22), FlxUiKit.dp(act, 22));
            lLp.setMarginEnd(FlxUiKit.dp(act, 8));
            logo.setLayoutParams(lLp);
            bar.addView(logo);
            TextView brand = FlxUiKit.heading(act, p, "flx", 18);
            brand.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(brand);
            View scan = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.SCAN, false, v -> ha.onScan());
            ((LinearLayout.LayoutParams) scan.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 8));
            bar.addView(scan);
            bar.addView(FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true, v -> ha.onAddNode()));
        } else if (currentTab == 1) {
            TextView title = FlxUiKit.heading(act, p, s.t("tab.nodes"), 18);
            title.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(title);
            if ("nodes".equals(proxySubTab)) {
                View ping = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.SPEED, false, v -> ha.onPingAll());
                ((LinearLayout.LayoutParams) ping.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 8));
                bar.addView(ping);
                bar.addView(FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true, v -> ha.onAddNode()));
            } else {
                bar.addView(FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true, v -> ha.onAddRule()));
            }
        } else if (currentTab == 2) {
            TextView title = FlxUiKit.heading(act, p, s.t("tab.mesh"), 18);
            title.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(title);
            View scan = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.SCAN, false, v -> ha.onScan());
            ((LinearLayout.LayoutParams) scan.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 8));
            bar.addView(scan);
            bar.addView(FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true, v -> ha.onGeneratePair()));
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
            View spacer = new View(act);
            spacer.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 44), 1));
            bar.addView(spacer);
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

    private static Dialog activeDialog;

    public static void dismissActive() {
        if (activeDialog != null) {
            try { activeDialog.dismiss(); } catch (Throwable ignored) { }
            activeDialog = null;
        }
    }

    public static void showFeedbackModal(
        Activity act, FlxPalette p, FlxStrings s, V1RuntimeState v1State, FlxV1Panels.V1Callbacks cb
    ) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        View body = FlxV1Panels.buildZeroTabFeedbackView(act, p, s, v1State, cb, () -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        dlg[0] = FlxUiKit.showBottomSheet(act, p, s.t("tab.feedback"), body);
        activeDialog = dlg[0];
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
        dlg[0] = FlxUiKit.showBottomSheet(act, p, s.t("home.cell_mode"), card);
        activeDialog = dlg[0];
    }

    public static void showStrategySheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, Runnable refresh
    ) {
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
        dlg[0] = FlxUiKit.showBottomSheet(act, p, s.t("home.cell_strategy"), card);
        activeDialog = dlg[0];
    }

    public static void showExitNodeSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, Runnable refresh
    ) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        String selId = store.getSelectedNodeId();
        List<FlxNode> nodes = store.getNodes();
        for (int i = 0; i < nodes.size(); i++) {
            FlxNode n = nodes.get(i);
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            String sub = n.protocol.toUpperCase() + " \u00B7 " + FlxFfiBridge.formatLatencyMs(n.rttMs);
            card.addView(pickRow(act, p, n.iso + "  " + n.name, sub, n.id.equals(selId), v -> {
                store.setSelectedNodeId(n.id);
                store.setAutoSelectExit(false);
                if (dlg[0] != null) dlg[0].dismiss();
                refresh.run();
            }));
        }
        dlg[0] = FlxUiKit.showBottomSheet(act, p, s.t("home.cell_exit"), card);
        activeDialog = dlg[0];
    }

    public static void showAddNodeSheet(Activity act, FlxPalette p, FlxStrings s, NodesTabView.Callbacks cb) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        View body = NodesTabView.buildAddSubSheetContent(act, p, s, cb, () -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        dlg[0] = FlxUiKit.showBottomSheet(act, p, s.t("nodes.title"), body);
        activeDialog = dlg[0];
    }

    public static void showAddRuleSheet(Activity act, FlxPalette p, FlxStrings s, ProxyRulesView.Callbacks cb) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        View body = ProxyRulesView.buildAddRuleSheetContent(act, p, s, cb, () -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        dlg[0] = FlxUiKit.showBottomSheet(act, p, s.t("rules.add_rule"), body);
        activeDialog = dlg[0];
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
        col.addView(FlxUiKit.heading(act, p, title, 13));
        col.addView(FlxUiKit.muted(act, p, sub, 11));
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
