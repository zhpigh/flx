// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;

/**
 * Cleanly dismissible zero-cutoff Bottom Sheet coordinator for `FlxMainActivity`.
 */
public final class FlxSheets {
    public interface HeaderActions {
        void onScan(String mode);
        void onOpenHomePlusMenu(View anchor);
        void onAddNode();
        void onAddRule();
        void onPingAll();
        void onRefreshAll();
        void onProxyMore(View anchor);
        void onToggleRuleProbe();
        void onRulesGlobalMore(View anchor);
        void onOpenPairSheet();
        void onSelectProxySub(String sub);
        void onSettingsBack();
        void onRefreshPermissions();
        void onExportLogs();
        void onLogsMore(View anchor);
        void onOpenAiLogs();
        void onSelectOpenAccessTab(String tab);
        void onLogFilterSelect(String filter);
        void onLogSearchChanged(String q);
    }

    private static Dialog activeDialog;
    private static View boundFab;

    private FlxSheets() { }

    public static boolean isShowing() { return (activeDialog != null && activeDialog.isShowing()) || FlxPopoverBubble.isShowing(); }

    static Dialog activeDialogWindow() { return activeDialog; }

    public static void bindFabView(View fab) {
        boundFab = fab;
        if (fab != null) fab.setVisibility(activeDialog != null && activeDialog.isShowing() ? View.GONE : View.VISIBLE);
    }

    public static void dismissActive() {
        FlxPopoverBubble.dismissActive();
        Dialog d = activeDialog;
        activeDialog = null;
        if (boundFab != null) boundFab.setVisibility(View.VISIBLE);
        if (d != null) {
            try { if (d.isShowing()) d.dismiss(); } catch (Throwable ignored) { }
        }
    }

    private static Dialog track(Dialog d) {
        activeDialog = d;
        if (boundFab != null) boundFab.setVisibility(View.GONE);
        d.setOnDismissListener(dialog -> {
            if (activeDialog == dialog) {
                activeDialog = null;
                if (boundFab != null) boundFab.setVisibility(View.VISIBLE);
            }
        });
        return d;
    }

    public static void showModeSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, FlxRulesAuditStore rules, Runnable refresh
    ) {
        dismissActive();
        final Dialog[] dlg = new Dialog[1];
        LinearLayout host = new LinearLayout(act);
        host.setOrientation(LinearLayout.VERTICAL);

        Runnable rebuild = new Runnable() {
            @Override public void run() {
                host.removeAllViews();
                String cur = store.getRoutingMode();
                LinearLayout card = FlxUiKit.mobCard(act, p);
                String[][] opts = {
                    {"rule", s.t("home.mode_rule"), s.t("home.mode_rule_desc")},
                    {"global", s.t("home.mode_global"), s.t("home.mode_global_desc")},
                    {"direct", s.t("home.mode_direct"), s.t("home.mode_direct_desc")}
                };
                for (int i = 0; i < opts.length; i++) {
                    final String k = opts[i][0];
                    if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
                    card.addView(pickRow(act, p, opts[i][1], opts[i][2], k.equals(cur), v -> {
                        store.setRoutingMode(k);
                        rules.appendLog("me", "mode.set", k);
                        if (!"rule".equals(k)) {
                            if (dlg[0] != null) dlg[0].dismiss();
                            refresh.run();
                        } else {
                            run();
                            refresh.run();
                        }
                    }));
                }
                host.addView(card);

                if ("rule".equals(cur)) {
                    TextView rgLbl = FlxUiKit.muted(act, p, s.t("home.rule_group"), 11);
                    rgLbl.setPadding(FlxUiKit.dp(act, 2), FlxUiKit.dp(act, 2), 0, FlxUiKit.dp(act, 6));
                    host.addView(rgLbl);
                    LinearLayout rgCard = FlxUiKit.mobCard(act, p);
                    String curRg = store.getRuleGroupId();
                    String[][] rgs = {
                        {"default", s.t("rules.group_default")},
                        {"cn_lite", s.isZh() ? "\u7CBE\u7B80\u5206\u6D41" : "Lite Split"}
                    };
                    for (int i = 0; i < rgs.length; i++) {
                        final String rgId = rgs[i][0];
                        if (i > 0) rgCard.addView(FlxUiKit.hairline(act, p, 0));
                        rgCard.addView(pickRow(act, p, rgs[i][1], null, rgId.equals(curRg), v -> {
                            store.setRuleGroupId(rgId);
                            if (dlg[0] != null) dlg[0].dismiss();
                            refresh.run();
                        }));
                    }
                    host.addView(rgCard);
                }
            }
        };
        rebuild.run();
        dlg[0] = track(FlxUiBars.showBottomSheet(act, p, s.t("home.mode_sheet_title"), host, false));
    }

    public static void showStrategySheet(Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, Runnable refresh) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        final Dialog[] dlg = new Dialog[1];
        String cur = store.getExitStrategy();
        String[][] opts = {
            {"fastest", s.t("home.strat_fastest"), s.t("home.strat_fastest_desc")},
            {"order", s.t("home.strat_order"), s.t("home.strat_order_desc")},
            {"random", s.t("home.strat_random"), s.t("home.strat_random_desc")},
            {"manual", s.t("home.strat_manual"), s.t("home.strat_manual_desc")}
        };
        for (int i = 0; i < opts.length; i++) {
            final String k = opts[i][0];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(pickRow(act, p, opts[i][1], opts[i][2], k.equals(cur), v -> {
                store.setExitStrategy(k);
                if (!"manual".equals(k) && store.getExitScope().startsWith("node:")) store.setExitScope("auto");
                if (dlg[0] != null) dlg[0].dismiss();
                refresh.run();
            }));
        }
        dlg[0] = track(FlxUiBars.showBottomSheet(act, p, s.t("home.cell_strategy"), card, false));
    }

    public static void showExitNodeSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, Runnable onPingAll, Runnable refresh
    ) {
        dismissActive();
        track(FlxExitSheet.show(act, p, s, store, onPingAll, refresh));
    }

    public static void showAddNodeSheet(Activity act, FlxPalette p, FlxStrings s, NodesTabView.Callbacks cb) {
        dismissActive();
        track(FlxProxySheets.showAddNodeSheet(act, p, s, cb));
    }

    public static void showAddRuleSheet(
        Activity act, FlxPalette p, FlxStrings s, String prefillDomain, ProxyRulesView.Callbacks cb
    ) {
        dismissActive();
        track(FlxRuleSheets.showEditRuleSheet(act, p, s, null, prefillDomain, cb));
    }

    public static void showEditRuleSheet(
        Activity act, FlxPalette p, FlxStrings s, UserRule rule, ProxyRulesView.Callbacks cb
    ) {
        dismissActive();
        track(FlxRuleSheets.showEditRuleSheet(act, p, s, rule, "", cb));
    }

    public static void showRuleGroupSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, V1RuntimeState v1, Runnable refresh
    ) {
        dismissActive();
        track(FlxRuleSheets.showRuleGroupSheet(act, p, s, store, v1, refresh));
    }

    public static void showRuleActionFilterSheet(
        Activity act, FlxPalette p, FlxStrings s, String activeAction, ProxyRulesView.Callbacks cb
    ) {
        dismissActive();
        track(FlxRuleSheets.showActionFilterSheet(act, p, s, activeAction, cb));
    }

    public static void showRulesGlobalMoreSheet(
        View anchor, FlxPalette p, FlxStrings s, boolean probeActive, boolean allExpanded,
        Runnable onToggleProbe, Runnable onToggleExpandAll, Runnable onDuplicateGroup, Runnable onBatchDelete
    ) {
        dismissActive();
        FlxRuleSheets.showRulesGlobalMoreSheet(anchor, p, s, probeActive, allExpanded,
            onToggleProbe, onToggleExpandAll, onDuplicateGroup, onBatchDelete);
    }

    public static void showRuleDbSheet(Activity act, FlxPalette p, FlxStrings s, V1RuntimeState v1, Runnable onChanged) {
        dismissActive();
        track(FlxRuleSheets.showRuleDbSheet(act, p, s, v1, onChanged));
    }

    public static void showPairSheet(
        Activity act, FlxPalette p, FlxStrings s, MeshLocalServer server,
        String initialTab, String prefillInput, MeshTabView.Callbacks cb
    ) {
        dismissActive();
        track(FlxPairSheets.show(act, p, s, server, initialTab, prefillInput, cb));
    }

    public static void showFeedbackModal(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store,
        V1RuntimeState v1State, FlxV1Panels.V1Callbacks v1Cb
    ) {
        dismissActive();
        track(FlxFeedbackModal.show(act, p, s, store, v1State, v1Cb));
    }

    public static void showLanguageSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, SettingsTabView.Callbacks cb
    ) {
        dismissActive();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        String cur = FlxStrings.normalizePreferenceCode(store.getLocaleId());
        String loadingCode = FlxStringsExtra.getLoadingLanguageCode();

        View rightSlot;
        if (loadingCode != null) {
            LinearLayout loadRow = new LinearLayout(act);
            loadRow.setOrientation(LinearLayout.HORIZONTAL);
            loadRow.setGravity(Gravity.CENTER_VERTICAL);
            View sp = FlxUiBars.monochromeSpinner(act, p, 14);
            ((LinearLayout.LayoutParams) sp.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 5));
            loadRow.addView(sp);
            loadRow.addView(FlxUiKit.muted(act, p, s.t("settings.lang_loading_short"), 11));
            rightSlot = loadRow;
        } else {
            rightSlot = FlxUiKit.muted(act, p, FlxStrings.LOCALE_OPTIONS.length + (s.isZh() ? " \u79CD" : ""), 11);
        }

        for (int i = 0; i < FlxStrings.LOCALE_OPTIONS.length; i++) {
            final String id = FlxStrings.LOCALE_OPTIONS[i][0];
            String lbl = "system".equals(id) ? s.t("settings.theme_system") : FlxStrings.LOCALE_OPTIONS[i][1];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            boolean isLoadingItem = loadingCode != null && loadingCode.equals(id);
            boolean isSelected = loadingCode == null && id.equals(cur);
            card.addView(langRow(act, p, lbl, isSelected, isLoadingItem, v -> cb.onSelectLocale(id)));
        }
        track(FlxUiBars.showBottomSheet(act, p, s.t("settings.language"), rightSlot, card, null, false));
    }

    private static View langRow(
        Activity act, FlxPalette p, String title, boolean selected, boolean loading, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor((selected || loading) ? p.bgSidebarActive : p.bgCard);
        row.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 11));
        row.setOnClickListener(onClick);
        TextView tv = FlxUiKit.label(act, p, title, 14, false);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(tv);
        if (loading) {
            row.addView(FlxUiBars.monochromeSpinner(act, p, 16));
        } else if (selected) {
            ImageView chk = new ImageView(act);
            chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, FlxUiKit.dp(act, 16)));
            chk.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 16)));
            row.addView(chk);
        }
        return row;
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
        dlg[0] = track(FlxUiBars.showBottomSheet(act, p, s.t("set.adv_dns"), card, false));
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
        dlg[0] = track(FlxUiBars.showBottomSheet(act, p, title, card, false));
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
        dlg[0] = track(FlxUiBars.showBottomSheet(act, p,
            s.isZh() ? "\u7F16\u8F91\u515C\u5E95\u89C4\u5219" : "Edit Fallback Rule", card, false));
    }

    public static void showRuleMenu(
        View anchor, FlxPalette p, FlxStrings s, UserRule r, int idx, int total, ProxyRulesView.Callbacks cb
    ) {
        dismissActive();
        FlxRuleSheets.showRuleRowMenu(anchor, p, s, r, idx, total, cb);
    }

    static View pickRow(
        Activity act, FlxPalette p, String title, String sub, boolean selected, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor(selected ? p.bgSidebarActive : p.bgCard);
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
