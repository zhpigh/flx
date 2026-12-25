// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import java.util.ArrayList;
import java.util.List;

/**
 * 1:1 `flx-design.html` Proxy -> Rules dropdowns & modals:
 * Rule Group picker, Action Filter picker, Add/Edit Rule modal, Rule row 4-item menu,
 * and Rules global `⋯` menu. Rule DB manager lives in `FlxRuleDbSheet`.
 */
final class FlxRuleSheets {
    private FlxRuleSheets() { }

    static Dialog showRuleGroupSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, V1RuntimeState v1, Runnable refresh
    ) {
        final Dialog[] dlg = new Dialog[1];
        final boolean[] adding = {false};
        LinearLayout host = new LinearLayout(act);
        host.setOrientation(LinearLayout.VERTICAL);

        Runnable rebuild = new Runnable() {
            @Override public void run() {
                host.removeAllViews();
                boolean zh = s.isZh();
                String cur = store.getRuleGroupId();
                List<String[]> groups = new ArrayList<>();
                groups.add(new String[]{"default", s.t("rules.group_default")});
                groups.add(new String[]{"work_dev", zh ? "\u529E\u516C\u5F00\u53D1" : "Work & Dev"});
                for (String cg : v1.customRuleGroups) groups.add(new String[]{cg, cg});

                LinearLayout card = FlxUiKit.mobCard(act, p);
                for (int i = 0; i < groups.size(); i++) {
                    final String gid = groups.get(i)[0];
                    if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
                    card.addView(FlxSheets.pickRow(act, p, groups.get(i)[1], null, gid.equals(cur), v -> {
                        store.setRuleGroupId(gid);
                        if (dlg[0] != null) dlg[0].dismiss();
                        refresh.run();
                    }));
                }
                card.addView(FlxUiKit.hairline(act, p, 0));
                if (!adding[0]) {
                    card.addView(FlxSheets.pickRow(act, p,
                        zh ? "+ \u65B0\u5EFA\u89C4\u5219\u7EC4" : "+ New Rule Group", null, false,
                        v -> { adding[0] = true; run(); }));
                } else {
                    LinearLayout row = new LinearLayout(act);
                    row.setOrientation(LinearLayout.HORIZONTAL);
                    row.setGravity(Gravity.CENTER_VERTICAL);
                    row.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
                    EditText et = FlxUiKit.inputField(act, p, zh ? "\u8F93\u5165\u89C4\u5219\u7EC4\u540D\u79F0..." : "Group name...", "");
                    et.setMinHeight(FlxUiKit.dp(act, 34));
                    LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
                    eLp.setMarginEnd(FlxUiKit.dp(act, 8));
                    et.setLayoutParams(eLp);
                    row.addView(et);
                    TextView ok = FlxProxySheets.footerActionBtn(act, p, s.t("common.add"), true, v -> {
                        String nm = et.getText().toString().trim();
                        if (!nm.isEmpty()) {
                            if (!v1.customRuleGroups.contains(nm)) v1.customRuleGroups.add(nm);
                            store.setRuleGroupId(nm);
                            if (dlg[0] != null) dlg[0].dismiss();
                            refresh.run();
                        }
                    });
                    ok.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
                    row.addView(ok);
                    card.addView(row);
                }
                host.addView(card);
            }
        };
        rebuild.run();
        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("home.rule_group"), host, false);
        return dlg[0];
    }

    static Dialog showActionFilterSheet(
        Activity act, FlxPalette p, FlxStrings s, String activeAction, ProxyRulesView.Callbacks cb
    ) {
        final Dialog[] dlg = new Dialog[1];
        LinearLayout card = FlxUiKit.mobCard(act, p);
        String cur = (activeAction == null || activeAction.isEmpty()) ? "all" : activeAction;
        String[][] opts = {
            {"all", s.t("rules.filter_all")},
            {"proxy", s.t("rules.out_proxy")},
            {"direct", s.t("rules.out_direct")},
            {"reject", s.t("rules.out_reject")}
        };
        for (int i = 0; i < opts.length; i++) {
            final String k = opts[i][0];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(FlxSheets.pickRow(act, p, opts[i][1], null, k.equals(cur), v -> {
                cb.onActionFilterChanged(k);
                if (dlg[0] != null) dlg[0].dismiss();
            }));
        }
        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.isZh() ? "\u6309\u52A8\u4F5C\u7B5B\u9009" : "Filter by Action", card, false);
        return dlg[0];
    }

    static Dialog showEditRuleSheet(
        Activity act, FlxPalette p, FlxStrings s, UserRule existing, String prefillDomain, ProxyRulesView.Callbacks cb
    ) {
        final Dialog[] dlg = new Dialog[1];
        boolean zh = s.isZh();
        boolean isEdit = existing != null;
        String initOut = isEdit ? ProxyRulesView.normalizeAction(existing.outbound) : "proxy";
        final String[] out = {initOut};

        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);

        String initVal = isEdit ? ProxyRulesView.ruleEntriesJoined(existing) : (prefillDomain == null ? "" : prefillDomain);
        body.addView(FlxUiKit.muted(act, p, zh ? "\u5339\u914D\u5730\u5740\uFF08\u57DF\u540D\u3001IP \u6216 CIDR\uFF0C\u591A\u6761\u7528\u9017\u53F7\u5206\u9694\uFF09" : "Addresses (domain, IP or CIDR, comma-separated)", 11));
        EditText valIn = FlxUiKit.inputField(act, p, s.t("rules.addr_hint"), initVal);
        valIn.setSingleLine(false);
        valIn.setMinHeight(FlxUiKit.dp(act, 72));
        valIn.setGravity(Gravity.TOP | Gravity.START);
        valIn.setTypeface(Typeface.MONOSPACE);
        LinearLayout.LayoutParams vLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        vLp.topMargin = FlxUiKit.dp(act, 5);
        vLp.bottomMargin = FlxUiKit.dp(act, 12);
        valIn.setLayoutParams(vLp);
        body.addView(valIn);

        body.addView(FlxUiKit.muted(act, p, zh ? "\u547D\u4E2D\u52A8\u4F5C" : "Action", 11));
        LinearLayout seg = FlxUiKit.segmentedControl(
            act, p, new String[]{"proxy", "direct", "reject"},
            new String[]{s.t("rules.out_proxy"), s.t("rules.out_direct"), s.t("rules.out_reject")}, initOut,
            m -> out[0] = m
        );
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.topMargin = FlxUiKit.dp(act, 5);
        seg.setLayoutParams(sLp);
        body.addView(seg);

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        TextView cancel = FlxProxySheets.footerActionBtn(act, p, s.t("common.cancel"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        LinearLayout.LayoutParams f1 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)
        );
        f1.setMarginEnd(FlxUiKit.dp(act, 8));
        cancel.setLayoutParams(f1);
        footer.addView(cancel);

        TextView save = FlxProxySheets.footerActionBtn(act, p, s.t("common.save"), true, v -> {
            String raw = valIn.getText().toString().trim();
            if (!raw.isEmpty()) {
                String mt = raw.contains("/") ? "ip_cidr" : "domain_suffix";
                if (isEdit) cb.onUpdateRule(existing.id, mt, raw, out[0]);
                else cb.onAddRule(mt, raw, out[0]);
                if (dlg[0] != null) dlg[0].dismiss();
            }
        });
        save.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)
        ));
        footer.addView(save);

        String title = isEdit ? (zh ? "\u7F16\u8F91\u89C4\u5219" : "Edit Rule") : s.t("rules.add_rule");
        dlg[0] = FlxUiBars.showBottomSheet(act, p, title, null, body, footer, false);
        return dlg[0];
    }

    static Dialog showRuleRowMenu(
        Activity act, FlxPalette p, FlxStrings s, UserRule r, int idx, int total, ProxyRulesView.Callbacks cb
    ) {
        final Dialog[] dlg = new Dialog[1];
        boolean zh = s.isZh();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        card.addView(menuRow(act, p, zh ? "\u7F16\u8F91" : "Edit", false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
            cb.onOpenEditRuleSheet(r);
        }));
        if (idx > 0) {
            card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(menuRow(act, p, zh ? "\u4E0A\u79FB" : "Move Up", false, v -> {
                if (dlg[0] != null) dlg[0].dismiss();
                cb.onMoveRule(r.id, -1);
            }));
        }
        if (idx < total - 1) {
            card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(menuRow(act, p, zh ? "\u4E0B\u79FB" : "Move Down", false, v -> {
                if (dlg[0] != null) dlg[0].dismiss();
                cb.onMoveRule(r.id, 1);
            }));
        }
        card.addView(FlxUiKit.hairline(act, p, 0));
        card.addView(menuRow(act, p, s.t("common.delete"), true, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
            cb.onDeleteRule(r.id);
        }));
        dlg[0] = FlxUiBars.showBottomSheet(act, p, ProxyRulesView.humanRuleTitle(s, r), card, false);
        return dlg[0];
    }

    static Dialog showRulesGlobalMoreSheet(
        Activity act, FlxPalette p, FlxStrings s, boolean probeActive, boolean allExpanded,
        Runnable onToggleProbe, Runnable onToggleExpandAll, Runnable onDuplicateGroup, Runnable onBatchDelete
    ) {
        final Dialog[] dlg = new Dialog[1];
        boolean zh = s.isZh();
        LinearLayout card = FlxUiKit.mobCard(act, p);
        card.addView(menuRow(act, p,
            probeActive ? (zh ? "\u53D6\u6D88\u6D4B\u8BD5" : "Close Hit Test") : (zh ? "\u6D4B\u8BD5\u547D\u4E2D" : "Test Rule Hit"),
            false, v -> { if (dlg[0] != null) dlg[0].dismiss(); onToggleProbe.run(); }));
        card.addView(FlxUiKit.hairline(act, p, 0));
        card.addView(menuRow(act, p,
            allExpanded ? (zh ? "\u5168\u90E8\u6536\u8D77" : "Collapse All") : (zh ? "\u5168\u90E8\u5C55\u5F00" : "Expand All"),
            false, v -> { if (dlg[0] != null) dlg[0].dismiss(); onToggleExpandAll.run(); }));
        card.addView(FlxUiKit.hairline(act, p, 0));
        card.addView(menuRow(act, p, zh ? "\u590D\u5236\u672C\u7EC4" : "Duplicate Group", false, v -> {
            if (dlg[0] != null) dlg[0].dismiss(); onDuplicateGroup.run();
        }));
        card.addView(FlxUiKit.hairline(act, p, 0));
        card.addView(menuRow(act, p, zh ? "\u6279\u91CF\u5220\u9664" : "Clear All Rules", true, v -> {
            if (dlg[0] != null) dlg[0].dismiss(); onBatchDelete.run();
        }));
        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("proxy.sub_rules"), card, false);
        return dlg[0];
    }

    static Dialog showRuleDbSheet(Activity act, FlxPalette p, FlxStrings s, V1RuntimeState v1, Runnable onChanged) {
        return FlxRuleDbSheet.show(act, p, s, v1, onChanged);
    }

    private static View menuRow(Activity act, FlxPalette p, String label, boolean danger, View.OnClickListener onClick) {
        TextView tv = FlxUiKit.label(act, p, label, 14, false);
        if (danger) tv.setTextColor(p.statusDanger);
        tv.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 12));
        tv.setBackgroundColor(p.bgCard);
        tv.setOnClickListener(onClick);
        return tv;
    }
}
