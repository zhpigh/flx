// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * 1:1 `flx-design.html` Proxy -> Rules dropdowns & modals (`AND-08`, `AND-09`, `AND-10`):
 * - Rule Group CRUD (create, rename, duplicate, delete, restore default)
 * - Add/Edit Rule modal (name, Address/App multi-row + PackageManager app picker, Exit + Strategy,
 *   Address/App Group import & convert)
 * - Fallback Rule modal with Exit + Strategy when action = `proxy`.
 */
final class FlxRuleSheets {
    private FlxRuleSheets() { }

    static Dialog showRuleGroupSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store,
        FlxRulesAuditStore rulesStore, V1RuntimeState v1, Runnable refresh
    ) {
        final Dialog[] dlg = new Dialog[1];
        final boolean[] adding = {false};
        final String[] renaming = {null};
        LinearLayout host = new LinearLayout(act);
        host.setOrientation(LinearLayout.VERTICAL);

        Runnable rebuild = new Runnable() {
            @Override public void run() {
                host.removeAllViews();
                String cur = store.getRuleGroupId();
                LinearLayout card = FlxUiKit.mobCard(act, p);
                card.addView(FlxSheets.pickRow(act, p, s.t("rules.group_default"), null, "default".equals(cur), v -> {
                    store.setRuleGroupId("default"); if (dlg[0] != null) dlg[0].dismiss(); refresh.run();
                }));
                card.addView(FlxUiKit.hairline(act, p, 0));
                card.addView(FlxSheets.pickRow(act, p, s.t("rules.group_work_dev"), null, "work_dev".equals(cur), v -> {
                    store.setRuleGroupId("work_dev"); if (dlg[0] != null) dlg[0].dismiss(); refresh.run();
                }));
                for (final String cg : new ArrayList<>(v1.customRuleGroups)) {
                    card.addView(FlxUiKit.hairline(act, p, 0));
                    LinearLayout row = new LinearLayout(act);
                    row.setOrientation(LinearLayout.HORIZONTAL); row.setGravity(Gravity.CENTER_VERTICAL);
                    View pick = FlxSheets.pickRow(act, p, cg, null, cg.equals(cur), v -> {
                        store.setRuleGroupId(cg); if (dlg[0] != null) dlg[0].dismiss(); refresh.run();
                    });
                    pick.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                    row.addView(pick);
                    row.addView(FlxUiKit.ghostAction(act, p, s.t("common.edit"), v -> { renaming[0] = cg; adding[0] = true; run(); }));
                    TextView del = FlxUiKit.ghostAction(act, p, s.t("common.delete"), v -> {
                        v1.customRuleGroups.remove(cg);
                        if (cg.equals(store.getRuleGroupId())) store.setRuleGroupId("default");
                        run(); refresh.run();
                    });
                    del.setTextColor(p.statusDanger);
                    row.addView(del);
                    card.addView(row);
                }
                card.addView(FlxUiKit.hairline(act, p, 0));
                if (!adding[0]) {
                    card.addView(FlxSheets.pickRow(act, p, s.t("rules.new_group"), null, false, v -> {
                        renaming[0] = null; adding[0] = true; run();
                    }));
                    card.addView(FlxUiKit.hairline(act, p, 0));
                    card.addView(FlxSheets.pickRow(act, p, s.t("rules.dup_group"), null, false, v -> {
                        String cp = s.t("rules.copy_prefix") + (v1.customRuleGroups.size() + 1);
                        v1.customRuleGroups.add(cp); store.setRuleGroupId(cp);
                        if (dlg[0] != null) dlg[0].dismiss(); refresh.run();
                    }));
                    card.addView(FlxUiKit.hairline(act, p, 0));
                    card.addView(FlxSheets.pickRow(act, p, s.t("rules.restore_default"), null, false, v -> {
                        store.setRuleGroupId("default");
                        if (dlg[0] != null) dlg[0].dismiss(); refresh.run();
                    }));
                } else {
                    LinearLayout row = new LinearLayout(act);
                    row.setOrientation(LinearLayout.HORIZONTAL); row.setGravity(Gravity.CENTER_VERTICAL);
                    row.setPaddingRelative(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
                    EditText et = FlxUiKit.inputField(act, p, s.t("rules.group_name_hint"), renaming[0] == null ? "" : renaming[0]);
                    et.setMinHeight(FlxUiKit.dp(act, 34));
                    LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
                    eLp.setMarginEnd(FlxUiKit.dp(act, 8)); et.setLayoutParams(eLp);
                    row.addView(et);
                    TextView ok = FlxProxySheets.footerActionBtn(act, p, s.t(renaming[0] != null ? "common.save" : "common.add"), true, v -> {
                        String nm = et.getText().toString().trim();
                        if (!nm.isEmpty()) {
                            if (renaming[0] != null) {
                                int idx = v1.customRuleGroups.indexOf(renaming[0]);
                                if (idx >= 0) v1.customRuleGroups.set(idx, nm);
                                if (renaming[0].equals(store.getRuleGroupId())) store.setRuleGroupId(nm);
                            } else if (!v1.customRuleGroups.contains(nm)) {
                                v1.customRuleGroups.add(nm); store.setRuleGroupId(nm);
                            }
                            if (dlg[0] != null) dlg[0].dismiss(); refresh.run();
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
            {"all", s.t("rules.filter_all")}, {"proxy", s.t("rules.out_proxy")},
            {"direct", s.t("rules.out_direct")}, {"reject", s.t("rules.out_reject")}
        };
        for (int i = 0; i < opts.length; i++) {
            final String k = opts[i][0];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(FlxSheets.pickRow(act, p, opts[i][1], null, k.equals(cur), v -> {
                cb.onActionFilterChanged(k); if (dlg[0] != null) dlg[0].dismiss();
            }));
        }
        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("rules.filter_action_title"), card, false);
        return dlg[0];
    }

    static Dialog showEditRuleSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, V1RuntimeState v1,
        UserRule existing, String prefillDomain, ProxyRulesView.Callbacks cb
    ) {
        final Dialog[] dlg = new Dialog[1];
        boolean isEdit = existing != null;
        String initOut = isEdit ? ProxyRulesView.normalizeAction(existing.outbound) : "proxy";
        final String[] out = {initOut};
        final String[] kind = {isEdit && "app_package".equals(existing.matchType) ? "app" : "addr"};
        final String[] chosenExit = {isEdit && !"direct".equals(initOut) && !"reject".equals(initOut) ? existing.outbound : "proxy"};
        final String[] chosenStrat = {"fastest"};

        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);

        EditText nameEt = FlxUiKit.inputField(act, p, s.t("rules.name_hint"), isEdit ? ProxyRulesView.humanRuleTitle(s, existing) : "");
        LinearLayout.LayoutParams nmLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        nmLp.bottomMargin = FlxUiKit.dp(act, 10); nameEt.setLayoutParams(nmLp);
        body.addView(nameEt);

        String initVal = isEdit ? ProxyRulesView.ruleEntriesJoined(existing) : (prefillDomain == null ? "" : prefillDomain);
        EditText valIn = FlxUiKit.inputField(act, p, s.t("rules.addr_hint"), initVal);
        valIn.setSingleLine(false); valIn.setMinHeight(FlxUiKit.dp(act, 68));
        valIn.setGravity(Gravity.TOP | Gravity.START); valIn.setTypeface(Typeface.MONOSPACE);

        LinearLayout kindSeg = FlxUiKit.segmentedControl(act, p, new String[]{"addr", "app"},
            new String[]{s.t("rules.addr_tag"), s.t("rules.pick_app")}, kind[0], k -> kind[0] = k);
        LinearLayout.LayoutParams ksLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        ksLp.bottomMargin = FlxUiKit.dp(act, 8); kindSeg.setLayoutParams(ksLp);
        body.addView(kindSeg);

        LinearLayout.LayoutParams vLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        vLp.bottomMargin = FlxUiKit.dp(act, 6); valIn.setLayoutParams(vLp);
        body.addView(valIn);

        // App Picker + Address/App Group import & convert row
        LinearLayout grpRow = new LinearLayout(act);
        grpRow.setOrientation(LinearLayout.HORIZONTAL); grpRow.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams gLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        gLp.bottomMargin = FlxUiKit.dp(act, 10); grpRow.setLayoutParams(gLp);

        grpRow.addView(FlxUiKit.ghostAction(act, p, s.t("rules.pick_app"), v -> showInstalledAppsPicker(act, p, s, pkg -> {
            kind[0] = "app";
            String cur = valIn.getText().toString().trim();
            valIn.setText(cur.isEmpty() ? pkg : (cur + ", " + pkg));
        })));
        grpRow.addView(FlxUiKit.ghostAction(act, p, s.t("rules.import_addr_grp"), v -> {
            java.util.Map<String, List<String>> map = "app".equals(kind[0]) ? v1.appGroups : v1.addressGroups;
            if (map.isEmpty()) {
                valIn.setText("app".equals(kind[0]) ? "com.android.chrome" : "claude.ai, api.openai.com");
            } else {
                String[] keys = map.keySet().toArray(new String[0]);
                FlxDropdownPopup.show(v, p, keys, keys, keys[0], false, k -> {
                    List<String> items = map.get(k);
                    if (items != null && !items.isEmpty()) valIn.setText(android.text.TextUtils.join(", ", items));
                });
            }
        }));
        grpRow.addView(FlxUiKit.ghostAction(act, p, s.t("rules.save_addr_grp"), v -> {
            String raw = valIn.getText().toString().trim();
            if (!raw.isEmpty()) {
                String gName = nameEt.getText().toString().trim();
                if (gName.isEmpty()) gName = raw.split("[,\\n]+")[0].trim();
                List<String> items = new ArrayList<>();
                for (String pt : raw.split("[,\\n]+")) if (!pt.trim().isEmpty()) items.add(pt.trim());
                ("app".equals(kind[0]) ? v1.appGroups : v1.addressGroups).put(gName, items);
                FlxToast.show(dlg[0], act, s.t("common.saved"));
            }
        }));
        body.addView(grpRow);

        body.addView(FlxUiKit.muted(act, p, s.t("rules.action_lbl"), 11));
        LinearLayout proxyExtra = new LinearLayout(act);
        proxyExtra.setOrientation(LinearLayout.VERTICAL);
        proxyExtra.setVisibility("proxy".equals(initOut) ? View.VISIBLE : View.GONE);

        LinearLayout seg = FlxUiKit.segmentedControl(act, p, new String[]{"proxy", "direct", "reject"},
            new String[]{s.t("rules.out_proxy"), s.t("rules.out_direct"), s.t("rules.out_reject")}, initOut, m -> {
                out[0] = m;
                proxyExtra.setVisibility("proxy".equals(m) ? View.VISIBLE : View.GONE);
            });
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        sLp.topMargin = FlxUiKit.dp(act, 5); sLp.bottomMargin = FlxUiKit.dp(act, 8); seg.setLayoutParams(sLp);
        body.addView(seg);

        // Exit Node + Strategy picker when action = proxy
        buildProxyExitAndStrategy(act, p, s, store, chosenExit, chosenStrat, proxyExtra);
        body.addView(proxyExtra);

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL); footer.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        TextView cancel = FlxProxySheets.footerActionBtn(act, p, s.t("common.cancel"), false, v -> { if (dlg[0] != null) dlg[0].dismiss(); });
        LinearLayout.LayoutParams f1 = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34));
        f1.setMarginEnd(FlxUiKit.dp(act, 8)); cancel.setLayoutParams(f1); footer.addView(cancel);

        TextView save = FlxProxySheets.footerActionBtn(act, p, s.t("common.save"), true, v -> {
            String raw = valIn.getText().toString().trim();
            if (!raw.isEmpty()) {
                String mt = "app".equals(kind[0]) ? "app_package" : (raw.contains("/") ? "ip_cidr" : "domain_suffix");
                String finalOut = "proxy".equals(out[0]) ? chosenExit[0] : out[0];
                if (isEdit) cb.onUpdateRule(existing.id, mt, raw, finalOut);
                else cb.onAddRule(mt, raw, finalOut);
                if (dlg[0] != null) dlg[0].dismiss();
            }
        });
        save.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
        footer.addView(save);

        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t(isEdit ? "rules.edit_rule" : "rules.add_rule"), null, body, footer, false);
        return dlg[0];
    }

    static void buildProxyExitAndStrategy(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store,
        String[] chosenExit, String[] chosenStrat, LinearLayout target
    ) {
        target.removeAllViews();
        target.addView(FlxUiKit.muted(act, p, s.t("rules.exit_node_lbl"), 11));
        List<String> keys = new ArrayList<>();
        List<String> labels = new ArrayList<>();
        keys.add("proxy"); labels.add(s.t("rules.default_exit"));
        if (store != null) {
            for (FlxNode n : store.getNodes()) { keys.add(n.name); labels.add(n.iso + " " + n.name); }
        }
        String curLbl = labels.get(0);
        for (int i = 0; i < keys.size(); i++) if (keys.get(i).equals(chosenExit[0])) curLbl = labels.get(i);
        final TextView[] btnRef = new TextView[1];
        btnRef[0] = FlxUiKit.secondaryButton(act, p, curLbl + " \u25BE", v -> {
            FlxDropdownPopup.show(v, p, keys.toArray(new String[0]), labels.toArray(new String[0]), chosenExit[0], false, k -> {
                chosenExit[0] = k;
                int idx = keys.indexOf(k);
                btnRef[0].setText((idx >= 0 ? labels.get(idx) : k) + " \u25BE");
            });
        });
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        bLp.topMargin = FlxUiKit.dp(act, 4); bLp.bottomMargin = FlxUiKit.dp(act, 8);
        btnRef[0].setLayoutParams(bLp);
        target.addView(btnRef[0]);

        target.addView(FlxUiKit.muted(act, p, s.t("home.cell_strategy"), 11));
        LinearLayout stratSeg = FlxUiKit.segmentedControl(act, p, new String[]{"fastest", "order", "random"},
            new String[]{s.t("home.strat_fastest"), s.t("home.strat_order"), s.t("home.strat_random")},
            chosenStrat[0], k -> chosenStrat[0] = k);
        LinearLayout.LayoutParams stLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        stLp.topMargin = FlxUiKit.dp(act, 4); stratSeg.setLayoutParams(stLp);
        target.addView(stratSeg);
    }

    private interface OnAppPick { void onPick(String pkgName); }

    private static void showInstalledAppsPicker(Activity act, FlxPalette p, FlxStrings s, OnAppPick cb) {
        final Dialog[] dlg = new Dialog[1];
        LinearLayout card = FlxUiKit.mobCard(act, p);
        PackageManager pm = act.getPackageManager();
        List<ApplicationInfo> apps = pm != null ? pm.getInstalledApplications(0) : Collections.emptyList();
        int added = 0;
        for (ApplicationInfo ai : apps) {
            if ((ai.flags & ApplicationInfo.FLAG_SYSTEM) != 0 && added > 4) continue;
            String label = pm.getApplicationLabel(ai).toString();
            final String pkg = ai.packageName;
            if (added > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(FlxSheets.pickRow(act, p, label, pkg, false, v -> {
                if (dlg[0] != null) dlg[0].dismiss();
                cb.onPick(pkg);
            }));
            if (++added >= 20) break;
        }
        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("rules.pick_app"), card, false);
    }

    static void showRuleRowMenu(
        View anchor, FlxPalette p, FlxStrings s, UserRule r, int idx, int total, ProxyRulesView.Callbacks cb
    ) {
        List<String> lbls = new ArrayList<>();
        List<Boolean> dngs = new ArrayList<>();
        List<Runnable> acts = new ArrayList<>();
        lbls.add(s.t("common.edit")); dngs.add(false); acts.add(() -> cb.onOpenEditRuleSheet(r));
        if (idx > 0) { lbls.add(s.t("rules.move_up")); dngs.add(false); acts.add(() -> cb.onMoveRule(r.id, -1)); }
        if (idx < total - 1) { lbls.add(s.t("rules.move_down")); dngs.add(false); acts.add(() -> cb.onMoveRule(r.id, 1)); }
        lbls.add(s.t("common.delete")); dngs.add(true); acts.add(() -> cb.onDeleteRule(r.id));
        boolean[] dArr = new boolean[dngs.size()];
        for (int i = 0; i < dArr.length; i++) dArr[i] = dngs.get(i);
        FlxDropdownPopup.showActions(anchor, p, lbls.toArray(new String[0]), dArr, acts.toArray(new Runnable[0]));
    }

    static void showRulesGlobalMoreSheet(
        View anchor, FlxPalette p, FlxStrings s, boolean probeActive, boolean allExpanded,
        Runnable onToggleProbe, Runnable onToggleExpandAll, Runnable onDuplicateGroup, Runnable onBatchDelete
    ) {
        String[] lbls = {
            s.t(probeActive ? "rules.close_test" : "rules.test_hit"),
            s.t(allExpanded ? "rules.collapse_all" : "rules.expand_all"),
            s.t("rules.dup_group"),
            s.t("rules.clear_all")
        };
        boolean[] dngs = {false, false, false, true};
        Runnable[] acts = {onToggleProbe, onToggleExpandAll, onDuplicateGroup, onBatchDelete};
        FlxDropdownPopup.showActions(anchor, p, lbls, dngs, acts);
    }

    static Dialog showRuleDbSheet(Activity act, FlxPalette p, FlxStrings s, V1RuntimeState v1, Runnable onChanged) {
        return FlxRuleDbSheet.show(act, p, s, v1, onChanged);
    }
}
