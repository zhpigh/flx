// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.text.Editable;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.ScrollView;
import android.widget.TextView;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * 1:1 `flx-design.html` Mobile Home Desktop-identical anchored `PopupWindow` popovers:
 * - Single unbiased top-right `[ + ]` menu (`扫一扫`, `添加订阅或节点`, `配对新设备`)
 * - Home `代理模式` anchored popover (`规则` + rule groups / `全局` / `直连`)
 * - Home `出口范围` anchored popover (`全部节点` + `节点|订阅|地区|协议` + search, maxHeight <= 268dp,
 *   strictly clamped above 4-tab bar + OPPO 132px 3-button virtual nav bar!)
 * - Home `节点策略` anchored popover (`速度优先 / 故障转移 / 随机均衡 / 手动指定`).
 */
final class FlxHomePopovers {
    private static PopupWindow activePopup;

    private FlxHomePopovers() { }

    static void dismissActive() {
        PopupWindow p = activePopup;
        activePopup = null;
        if (p != null) {
            try { if (p.isShowing()) p.dismiss(); } catch (Throwable ignored) { }
        }
    }

    static boolean isShowing() { return activePopup != null && activePopup.isShowing(); }

    /** Unbiased Home top-right `[ + ]` anchored popover (`flx-design.html:16482-16506`). */
    static void showHomePlusMenu(
        View anchor, Activity act, FlxPalette p, FlxStrings s,
        Runnable onScan, Runnable onAddSub, Runnable onPairDevice
    ) {
        if (anchor == null) return;
        dismissActive();
        int widthPx = FlxUiKit.dp(act, 226);
        LinearLayout content = new LinearLayout(act);
        content.setOrientation(LinearLayout.VERTICAL);

        final PopupWindow[] ref = new PopupWindow[1];
        content.addView(plusMenuItem(act, p, FlxIcons.Kind.SCAN, p.textPrimary,
            s.t("home.plus_scan"), s.t("home.plus_scan_sub"), v -> {
                if (ref[0] != null) ref[0].dismiss();
                onScan.run();
            }));
        content.addView(FlxUiKit.hairline(act, p, 3));
        content.addView(plusMenuItem(act, p, FlxIcons.Kind.NODES, p.textSecondary,
            s.t("home.plus_add_sub"), s.t("home.plus_add_sub_sub"), v -> {
                if (ref[0] != null) ref[0].dismiss();
                onAddSub.run();
            }));
        content.addView(plusMenuItem(act, p, FlxIcons.Kind.MESH, p.textSecondary,
            s.t("home.plus_pair"), s.t("home.plus_pair_sub"), v -> {
                if (ref[0] != null) ref[0].dismiss();
                onPairDevice.run();
            }));

        ref[0] = showAnchored(anchor, act, p, content, widthPx, FlxUiKit.dp(act, 260), true);
    }

    /** Home `代理模式` anchored popover (`规则` + rule groups / `全局` / `直连`). */
    static void showModePopover(
        View anchor, Activity act, FlxPalette p, FlxStrings s,
        FlxStateStore store, FlxRulesAuditStore rules, V1RuntimeState v1, Runnable refresh
    ) {
        if (anchor == null) return;
        dismissActive();
        int widthPx = FlxUiKit.dp(act, 246);
        LinearLayout host = new LinearLayout(act);
        host.setOrientation(LinearLayout.VERTICAL);
        final PopupWindow[] ref = new PopupWindow[1];

        String cur = store.getRoutingMode();
        String[][] modes = {
            {"rule", s.t("home.mode_rule"), s.t("home.mode_rule_desc")},
            {"global", s.t("home.mode_global"), s.t("home.mode_global_desc")},
            {"direct", s.t("home.mode_direct"), s.t("home.mode_direct_desc")}
        };
        for (String[] m : modes) {
            final String k = m[0];
            host.addView(popOptionRow(act, p, m[1], m[2], k.equals(cur), v -> {
                store.setRoutingMode(k);
                rules.appendLog("me", "mode.set", k);
                if (ref[0] != null) ref[0].dismiss();
                refresh.run();
            }));
        }
        if ("rule".equals(cur)) {
            host.addView(FlxUiKit.hairline(act, p, 3));
            TextView sec = FlxUiKit.muted(act, p, s.t("home.rule_group"), 10);
            sec.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 2), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4));
            host.addView(sec);
            List<String[]> rgs = new ArrayList<>();
            rgs.add(new String[]{"default", s.t("rules.group_default")});
            rgs.add(new String[]{"work_dev", s.isZh() ? "\u529E\u516C\u5F00\u53D1" : "Work & Dev"});
            if (v1 != null) for (String cg : v1.customRuleGroups) rgs.add(new String[]{cg, cg});
            String curRg = store.getRuleGroupId();
            for (String[] rg : rgs) {
                final String rgId = rg[0];
                host.addView(popOptionRow(act, p, rg[1], null, rgId.equals(curRg), v -> {
                    store.setRuleGroupId(rgId);
                    if (ref[0] != null) ref[0].dismiss();
                    refresh.run();
                }));
            }
        }
        ref[0] = showAnchored(anchor, act, p, host, widthPx, FlxUiKit.dp(act, 300), false);
    }

    /** Home `出口范围` anchored popover (maxHeight <= 268dp, clamped strictly above 4-tab + 132px navBar). */
    static void showExitPopover(
        View anchor, Activity act, FlxPalette p, FlxStrings s,
        FlxStateStore store, Runnable onPingAll, Runnable refresh
    ) {
        if (anchor == null) return;
        dismissActive();
        final String[] dim = {"node"};
        final String[] query = {""};
        final PopupWindow[] ref = new PopupWindow[1];
        int widthPx = Math.min(FlxUiKit.dp(act, 296), act.getResources().getDisplayMetrics().widthPixels - FlxUiKit.dp(act, 24));

        LinearLayout host = new LinearLayout(act);
        host.setOrientation(LinearLayout.VERTICAL);

        Runnable rebuild = new Runnable() {
            @Override public void run() {
                host.removeAllViews();
                List<FlxNode> nodes = store.getNodes();
                String curScope = store.getExitScope();
                String selNodeId = store.getSelectedNodeId();
                boolean isAll = "auto".equals(curScope) && store.isAutoSelectExit();

                // Top row: All Nodes + Test button
                LinearLayout topRow = new LinearLayout(act);
                topRow.setOrientation(LinearLayout.HORIZONTAL);
                topRow.setGravity(Gravity.CENTER_VERTICAL);
                topRow.setBackgroundColor(isAll ? p.bgSidebarActive : Color.TRANSPARENT);
                topRow.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 7), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 7));
                topRow.setOnClickListener(v -> {
                    store.setExitScope("auto");
                    store.setAutoSelectExit(true);
                    if ("manual".equals(store.getExitStrategy())) store.setExitStrategy("fastest");
                    if (ref[0] != null) ref[0].dismiss();
                    refresh.run();
                });
                TextView allTv = FlxUiKit.label(act, p, s.t("home.all_nodes") + " (" + nodes.size() + ")", 12, false);
                if (isAll) allTv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
                allTv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                topRow.addView(allTv);
                if (isAll) addCheckIcon(act, p, topRow);
                TextView ping = FlxUiKit.ghostAction(act, p, s.isZh() ? "\u6D4B\u901F" : "Test", v -> {
                    if (onPingAll != null) onPingAll.run();
                });
                ping.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
                topRow.addView(ping);
                host.addView(topRow);
                host.addView(FlxUiKit.hairline(act, p, 2));

                // 4-way dimension segmented control
                LinearLayout segWrap = new LinearLayout(act);
                segWrap.setPadding(FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 3), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 5));
                String[] dKeys = {"node", "sub", "country", "proto"};
                String[] dLbls = s.isZh()
                    ? new String[]{"\u8282\u70B9", "\u8BA2\u9605", "\u5730\u533A", "\u534F\u8BAE"}
                    : new String[]{"Node", "Sub", "Region", "Proto"};
                segWrap.addView(FlxUiKit.segmentedControl(act, p, dKeys, dLbls, dim[0], k -> { dim[0] = k; run(); }),
                    new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
                host.addView(segWrap);

                LinearLayout listBox = new LinearLayout(act);
                listBox.setOrientation(LinearLayout.VERTICAL);
                if ("node".equals(dim[0])) {
                    LinearLayout sw = new LinearLayout(act);
                    sw.setPadding(FlxUiKit.dp(act, 6), 0, FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 4));
                    EditText et = FlxUiKit.inputField(act, p, s.isZh() ? "\u641C\u7D22\u8282\u70B9..." : "Search nodes...", query[0]);
                    et.setMinHeight(FlxUiKit.dp(act, 30));
                    et.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
                    et.setPadding(FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 4), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 4));
                    et.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
                    et.addTextChangedListener(new TextWatcher() {
                        @Override public void beforeTextChanged(CharSequence cs, int a, int b, int c) { }
                        @Override public void onTextChanged(CharSequence cs, int a, int b, int c) { }
                        @Override public void afterTextChanged(Editable e) {
                            query[0] = e == null ? "" : e.toString();
                            fillExitNodes(act, p, s, store, nodes, query[0], curScope, selNodeId, listBox, ref, refresh);
                        }
                    });
                    sw.addView(et);
                    host.addView(sw);
                    fillExitNodes(act, p, s, store, nodes, query[0], curScope, selNodeId, listBox, ref, refresh);
                } else {
                    fillExitGroups(act, p, s, store, nodes, dim[0], curScope, listBox, ref, refresh);
                }
                host.addView(listBox);
            }
        };
        rebuild.run();

        ref[0] = showAnchored(anchor, act, p, host, widthPx, FlxUiKit.dp(act, 268), true);
    }

    /** Home `节点策略` anchored popover (`速度优先 / 故障转移 / 随机均衡 / 手动指定`). */
    static void showStrategyPopover(
        View anchor, Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, Runnable refresh
    ) {
        if (anchor == null) return;
        dismissActive();
        int widthPx = FlxUiKit.dp(act, 244);
        LinearLayout host = new LinearLayout(act);
        host.setOrientation(LinearLayout.VERTICAL);
        final PopupWindow[] ref = new PopupWindow[1];

        String cur = store.getExitStrategy();
        String[][] opts = {
            {"fastest", s.t("home.strat_fastest"), s.t("home.strat_fastest_desc")},
            {"order", s.t("home.strat_order"), s.t("home.strat_order_desc")},
            {"random", s.t("home.strat_random"), s.t("home.strat_random_desc")},
            {"manual", s.t("home.strat_manual"), s.t("home.strat_manual_desc")}
        };
        for (String[] o : opts) {
            final String k = o[0];
            host.addView(popOptionRow(act, p, o[1], o[2], k.equals(cur), v -> {
                store.setExitStrategy(k);
                if (!"manual".equals(k) && store.getExitScope().startsWith("node:")) store.setExitScope("auto");
                if (ref[0] != null) ref[0].dismiss();
                refresh.run();
            }));
        }
        ref[0] = showAnchored(anchor, act, p, host, widthPx, FlxUiKit.dp(act, 268), false);
    }

    private static void fillExitNodes(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, List<FlxNode> nodes,
        String qRaw, String curScope, String selNodeId, LinearLayout listBox, PopupWindow[] ref, Runnable refresh
    ) {
        listBox.removeAllViews();
        String q = qRaw == null ? "" : qRaw.trim().toLowerCase(Locale.US);
        for (FlxNode n : nodes) {
            if (!q.isEmpty() && !(n.name + " " + n.iso + " " + n.protocol).toLowerCase(Locale.US).contains(q)) continue;
            boolean active = (!store.isAutoSelectExit() && n.id.equals(selNodeId)) || ("node:" + n.id).equals(curScope);
            LinearLayout row = new LinearLayout(act);
            row.setOrientation(LinearLayout.HORIZONTAL); row.setGravity(Gravity.CENTER_VERTICAL);
            row.setBackgroundColor(active ? p.bgSidebarActive : Color.TRANSPARENT);
            row.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 7), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 7));
            row.setOnClickListener(v -> { store.setSelectedNodeId(n.id); store.setExitScope("node:" + n.id); store.setExitStrategy("manual"); if (ref[0] != null) ref[0].dismiss(); refresh.run(); });
            TextView iso = FlxUiKit.monoBadge(act, p, n.iso == null ? "XX" : n.iso, p.bgSubtle, p.textSecondary);
            LinearLayout.LayoutParams iLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
            iLp.setMarginEnd(FlxUiKit.dp(act, 6)); iso.setLayoutParams(iLp); row.addView(iso);
            TextView nm = FlxUiKit.label(act, p, n.name, 12, false);
            if (active) nm.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
            nm.setSingleLine(true); nm.setEllipsize(TextUtils.TruncateAt.END);
            nm.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)); row.addView(nm);
            String rttStr = n.rttMs == -2 ? s.t("nodes.timeout") : FlxFfiBridge.formatLatencyMs(n.rttMs);
            TextView rtt = new TextView(act); rtt.setText(rttStr); rtt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 10); rtt.setTypeface(Typeface.MONOSPACE);
            rtt.setTextColor(n.rttMs == -2 ? p.statusDanger : (n.rttMs <= 0 ? p.textMuted : (n.rttMs < 80 ? p.statusSuccess : (n.rttMs < 200 ? p.statusAmber : p.statusDanger))));
            rtt.setPadding(FlxUiKit.dp(act, 6), 0, active ? FlxUiKit.dp(act, 4) : 0, 0); row.addView(rtt);
            if (active) addCheckIcon(act, p, row);
            listBox.addView(row);
        }
    }

    private static void fillExitGroups(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, List<FlxNode> nodes,
        String kind, String curScope, LinearLayout listBox, PopupWindow[] ref, Runnable refresh
    ) {
        listBox.removeAllViews();
        Map<String, List<FlxNode>> map = new LinkedHashMap<>();
        for (FlxNode n : nodes) {
            String key = "sub".equals(kind) ? ((n.group == null || n.group.isEmpty()) ? "Default" : n.group)
                : ("country".equals(kind) ? ((n.iso == null || n.iso.isEmpty()) ? "XX" : n.iso)
                : (n.protocol == null ? "VLESS" : n.protocol.toUpperCase(Locale.US)));
            map.computeIfAbsent(key, k -> new ArrayList<>()).add(n);
        }
        for (Map.Entry<String, List<FlxNode>> e : map.entrySet()) {
            String scopeId = kind + ":" + e.getKey();
            String label = ("sub".equals(kind) && "Default".equals(e.getKey())) ? s.t("nodes.default_sub") : e.getKey();
            listBox.addView(popOptionRow(act, p, label + " (" + e.getValue().size() + ")", null, scopeId.equals(curScope), v -> {
                store.setExitScope(scopeId); store.setAutoSelectExit(true);
                if ("manual".equals(store.getExitStrategy())) store.setExitStrategy("fastest");
                if (!e.getValue().isEmpty()) store.setSelectedNodeId(e.getValue().get(0).id);
                if (ref[0] != null) ref[0].dismiss(); refresh.run();
            }));
        }
    }

    private static PopupWindow showAnchored(
        View anchor, Activity act, FlxPalette p, View content, int widthPx, int capHeightPx, boolean alignRight
    ) {
        int[] loc = new int[2]; anchor.getLocationOnScreen(loc);
        int bottomSafeY = FlxUiBars.computeVisibleHeightPx(act) - FlxUiBars.resolveNavBarInsetPx(act) - FlxUiKit.dp(act, 72);
        int maxH = Math.min(capHeightPx, Math.max(FlxUiKit.dp(act, 140), bottomSafeY - (loc[1] + anchor.getHeight()) - FlxUiKit.dp(act, 6)));
        LinearLayout menu = new LinearLayout(act); menu.setOrientation(LinearLayout.VERTICAL);
        menu.setBackground(FlxUiKit.roundedRect(act, p.bgCard, p.borderStrong, 10));
        int vPad = FlxUiKit.dp(act, 4); menu.setPadding(FlxUiKit.hairlinePx(act), vPad, FlxUiKit.hairlinePx(act), vPad);
        menu.setElevation(FlxUiKit.dp(act, 6)); menu.setClipToOutline(true);
        BoundedScrollView sv = new BoundedScrollView(act, maxH);
        sv.addView(content, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        menu.addView(sv, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        PopupWindow pop = new PopupWindow(menu, widthPx, ViewGroup.LayoutParams.WRAP_CONTENT, true);
        pop.setOutsideTouchable(true); pop.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT)); pop.setElevation(FlxUiKit.dp(act, 6));
        ImageView caret = anchor.getTag() instanceof ImageView ? (ImageView) anchor.getTag() : null;
        pop.setOnDismissListener(() -> { if (activePopup == pop) activePopup = null; if (caret != null) caret.setRotation(0f); });
        activePopup = pop;
        Runnable showNow = () -> {
            if (act.isFinishing() || act.isDestroyed() || !anchor.isAttachedToWindow() || anchor.getWindowToken() == null) return;
            if (caret != null) caret.setRotation(180f);
            try { pop.showAsDropDown(anchor, alignRight ? (anchor.getWidth() - widthPx) : 0, FlxUiKit.dp(act, 4)); }
            catch (Throwable ignored) { if (caret != null) caret.setRotation(0f); }
        };
        if (anchor.isAttachedToWindow() && anchor.getWindowToken() != null) showNow.run(); else anchor.post(showNow);
        return pop;
    }

    private static View plusMenuItem(Activity act, FlxPalette p, FlxIcons.Kind icon, int iconColor, String title, String sub, View.OnClickListener onClick) {
        LinearLayout row = new LinearLayout(act); row.setOrientation(LinearLayout.HORIZONTAL); row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 8)); row.setOnClickListener(onClick);
        ImageView iv = new ImageView(act); int sz = FlxUiKit.dp(act, 16); iv.setImageDrawable(FlxIcons.create(icon, iconColor, sz));
        LinearLayout.LayoutParams iLp = new LinearLayout.LayoutParams(sz, sz); iLp.setMarginEnd(FlxUiKit.dp(act, 10)); iv.setLayoutParams(iLp); row.addView(iv);
        LinearLayout col = new LinearLayout(act); col.setOrientation(LinearLayout.VERTICAL); col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        TextView t = FlxUiKit.label(act, p, title, 13, false); t.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        col.addView(t); col.addView(FlxUiKit.muted(act, p, sub, 10)); row.addView(col);
        return row;
    }

    private static View popOptionRow(Activity act, FlxPalette p, String title, String sub, boolean selected, View.OnClickListener onClick) {
        LinearLayout row = new LinearLayout(act); row.setOrientation(LinearLayout.HORIZONTAL); row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor(selected ? p.bgSidebarActive : Color.TRANSPARENT);
        row.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 7), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 7)); row.setOnClickListener(onClick);
        LinearLayout col = new LinearLayout(act); col.setOrientation(LinearLayout.VERTICAL); col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        TextView t = FlxUiKit.label(act, p, title, 12, false); if (selected) t.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        col.addView(t); if (sub != null && !sub.isEmpty()) col.addView(FlxUiKit.muted(act, p, sub, 10)); row.addView(col);
        if (selected) addCheckIcon(act, p, row);
        return row;
    }

    private static void addCheckIcon(Activity act, FlxPalette p, LinearLayout row) {
        ImageView chk = new ImageView(act); int sz = FlxUiKit.dp(act, 14); chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, sz));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(sz, sz); lp.setMarginStart(FlxUiKit.dp(act, 6)); chk.setLayoutParams(lp); row.addView(chk);
    }

    private static final class BoundedScrollView extends ScrollView {
        private final int maxH;
        BoundedScrollView(Activity ctx, int maxH) { super(ctx); this.maxH = maxH; }
        @Override protected void onMeasure(int wSpec, int hSpec) { super.onMeasure(wSpec, MeasureSpec.makeMeasureSpec(maxH, MeasureSpec.AT_MOST)); }
    }
}
