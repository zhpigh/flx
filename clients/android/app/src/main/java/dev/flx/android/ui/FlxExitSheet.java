// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Typeface;
import android.text.Editable;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * 1:1 `flx-design.html` Mobile Exit Picker Bottom Sheet (`m.sheet === 'exit'`):
 * - Header: `出口范围` + top-right `测速` button
 * - Top `全部节点` automatic row with node count & active checkmark
 * - 4-way dimension segmented control (`节点 | 订阅 | 地区 | 协议`)
 * - Search box in `节点` dimension + latency/protocol badges + instant selection
 */
final class FlxExitSheet {
    private FlxExitSheet() { }

    static Dialog show(
        Activity act,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        Runnable onPingAll,
        Runnable onChanged
    ) {
        final String[] dim = {"node"};
        final String[] query = {""};
        final Dialog[] dlg = new Dialog[1];

        LinearLayout container = new LinearLayout(act);
        container.setOrientation(LinearLayout.VERTICAL);

        TextView testBtn = FlxUiKit.secondaryButton(act, p, s.isZh() ? "\u6D4B\u901F" : "Test", v -> {
            if (onPingAll != null) onPingAll.run();
        });
        testBtn.setMinHeight(FlxUiKit.dp(act, 28));
        testBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        testBtn.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4));

        Runnable rebuild = new Runnable() {
            @Override
            public void run() {
                container.removeAllViews();
                List<FlxNode> nodes = store.getNodes();
                String curScope = store.getExitScope();
                String selNodeId = store.getSelectedNodeId();
                boolean isAll = "auto".equals(curScope) && store.isAutoSelectExit();

                LinearLayout card = FlxUiKit.mobCard(act, p);

                // Row 0: All Nodes (auto)
                card.addView(scopeRow(act, p, s.t("home.all_nodes"), String.valueOf(nodes.size()), isAll, v -> {
                    store.setExitScope("auto");
                    store.setAutoSelectExit(true);
                    if ("manual".equals(store.getExitStrategy())) store.setExitStrategy("fastest");
                    if (dlg[0] != null) dlg[0].dismiss();
                    onChanged.run();
                }));
                card.addView(FlxUiKit.hairline(act, p, 0));

                // 4-way Dimension Segmented Control
                LinearLayout segWrap = new LinearLayout(act);
                segWrap.setPadding(FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 8));
                String[] dimKeys = {"node", "sub", "country", "proto"};
                String[] dimLabels = s.isZh()
                    ? new String[]{"\u8282\u70B9", "\u8BA2\u9605", "\u5730\u533A", "\u534F\u8BAE"}
                    : new String[]{"Node", "Sub", "Region", "Proto"};
                segWrap.addView(FlxUiKit.segmentedControl(act, p, dimKeys, dimLabels, dim[0], k -> {
                    dim[0] = k;
                    run();
                }), new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                ));
                card.addView(segWrap);

                // List container (allows searching without losing EditText focus)
                LinearLayout listBox = new LinearLayout(act);
                listBox.setOrientation(LinearLayout.VERTICAL);

                if ("node".equals(dim[0])) {
                    LinearLayout searchWrap = new LinearLayout(act);
                    searchWrap.setPadding(FlxUiKit.dp(act, 8), 0, FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 8));
                    EditText searchEt = FlxUiKit.inputField(act, p,
                        s.isZh() ? "\u641C\u7D22\u8282\u70B9\u3001\u5730\u533A\u6216\u534F\u8BAE..." : "Search node, region or protocol...",
                        query[0]);
                    searchEt.setMinHeight(FlxUiKit.dp(act, 34));
                    searchEt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
                    searchEt.setLayoutParams(new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                    ));
                    searchEt.addTextChangedListener(new TextWatcher() {
                        @Override public void beforeTextChanged(CharSequence cs, int a, int b, int c) { }
                        @Override public void onTextChanged(CharSequence cs, int a, int b, int c) { }
                        @Override public void afterTextChanged(Editable e) {
                            query[0] = e == null ? "" : e.toString();
                            populateNodes(act, p, s, store, nodes, query[0], curScope, selNodeId, listBox, dlg, onChanged);
                        }
                    });
                    searchWrap.addView(searchEt);
                    card.addView(searchWrap);
                    populateNodes(act, p, s, store, nodes, query[0], curScope, selNodeId, listBox, dlg, onChanged);
                } else if ("sub".equals(dim[0])) {
                    populateGroups(act, p, s, store, nodes, "sub", curScope, listBox, dlg, onChanged);
                } else if ("country".equals(dim[0])) {
                    populateGroups(act, p, s, store, nodes, "country", curScope, listBox, dlg, onChanged);
                } else {
                    populateGroups(act, p, s, store, nodes, "proto", curScope, listBox, dlg, onChanged);
                }

                card.addView(listBox);
                container.addView(card);
            }
        };
        rebuild.run();

        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("home.cell_scope"), testBtn, container, null, false);
        return dlg[0];
    }

    private static void populateNodes(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store,
        List<FlxNode> nodes, String qRaw, String curScope, String selNodeId,
        LinearLayout listBox, Dialog[] dlg, Runnable onChanged
    ) {
        listBox.removeAllViews();
        String q = qRaw == null ? "" : qRaw.trim().toLowerCase(Locale.US);
        int shown = 0;
        for (FlxNode n : nodes) {
            if (!q.isEmpty()) {
                String hay = (n.name + " " + n.iso + " " + n.protocol + " " + n.group).toLowerCase(Locale.US);
                if (!hay.contains(q)) continue;
            }
            listBox.addView(FlxUiKit.hairline(act, p, 0));
            boolean active = (!store.isAutoSelectExit() && n.id.equals(selNodeId)) || ("node:" + n.id).equals(curScope);
            listBox.addView(nodeRow(act, p, s, n, active, v -> {
                store.setSelectedNodeId(n.id);
                store.setExitScope("node:" + n.id);
                store.setExitStrategy("manual");
                if (dlg[0] != null) dlg[0].dismiss();
                onChanged.run();
            }));
            shown++;
        }
        if (shown == 0) {
            listBox.addView(FlxUiKit.hairline(act, p, 0));
            TextView empty = FlxUiKit.muted(act, p, s.isZh() ? "\u6682\u65E0\u5339\u914D\u8282\u70B9" : "No matching nodes", 12);
            empty.setGravity(Gravity.CENTER);
            empty.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 16));
            listBox.addView(empty);
        }
    }

    private static void populateGroups(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store,
        List<FlxNode> nodes, String kind, String curScope,
        LinearLayout listBox, Dialog[] dlg, Runnable onChanged
    ) {
        listBox.removeAllViews();
        Map<String, List<FlxNode>> map = new LinkedHashMap<>();
        for (FlxNode n : nodes) {
            String key;
            if ("sub".equals(kind)) key = (n.group == null || n.group.isEmpty()) ? "Default" : n.group;
            else if ("country".equals(kind)) key = (n.iso == null || n.iso.isEmpty()) ? "XX" : n.iso;
            else key = n.protocol == null ? "VLESS" : n.protocol.toUpperCase(Locale.US);
            List<FlxNode> bucket = map.get(key);
            if (bucket == null) { bucket = new ArrayList<>(); map.put(key, bucket); }
            bucket.add(n);
        }
        for (Map.Entry<String, List<FlxNode>> e : map.entrySet()) {
            listBox.addView(FlxUiKit.hairline(act, p, 0));
            String scopeId = kind + ":" + e.getKey();
            String label = ("sub".equals(kind) && "Default".equals(e.getKey())) ? s.t("nodes.default_sub") : e.getKey();
            boolean active = scopeId.equals(curScope);
            listBox.addView(scopeRow(act, p, label, String.valueOf(e.getValue().size()), active, v -> {
                store.setExitScope(scopeId);
                store.setAutoSelectExit(true);
                if ("manual".equals(store.getExitStrategy())) store.setExitStrategy("fastest");
                if (!e.getValue().isEmpty()) store.setSelectedNodeId(e.getValue().get(0).id);
                if (dlg[0] != null) dlg[0].dismiss();
                onChanged.run();
            }));
        }
    }

    private static View scopeRow(
        Activity act, FlxPalette p, String title, String count, boolean selected, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor(selected ? p.bgSidebarActive : p.bgCard);
        row.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 11));
        row.setOnClickListener(onClick);

        TextView tv = FlxUiKit.label(act, p, title, 13, false);
        if (selected) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        tv.setSingleLine(true);
        tv.setEllipsize(TextUtils.TruncateAt.END);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(tv);

        TextView cnt = FlxUiKit.muted(act, p, count, 11);
        cnt.setTypeface(Typeface.MONOSPACE);
        cnt.setPadding(FlxUiKit.dp(act, 8), 0, selected ? FlxUiKit.dp(act, 8) : 0, 0);
        row.addView(cnt);

        if (selected) {
            ImageView chk = new ImageView(act);
            chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, FlxUiKit.dp(act, 15)));
            chk.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 15), FlxUiKit.dp(act, 15)));
            row.addView(chk);
        }
        return row;
    }

    private static View nodeRow(
        Activity act, FlxPalette p, FlxStrings s, FlxNode n, boolean selected, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor(selected ? p.bgSidebarActive : p.bgCard);
        row.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 10));
        row.setOnClickListener(onClick);

        TextView iso = FlxUiKit.monoBadge(act, p, n.iso == null ? "XX" : n.iso, p.bgSubtle, p.textSecondary);
        LinearLayout.LayoutParams iLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        iLp.setMarginEnd(FlxUiKit.dp(act, 8));
        iso.setLayoutParams(iLp);
        row.addView(iso);

        TextView nm = FlxUiKit.label(act, p, n.name, 13, false);
        if (selected) nm.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        nm.setSingleLine(true);
        nm.setEllipsize(TextUtils.TruncateAt.END);
        nm.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(nm);

        TextView proto = FlxUiKit.monoBadge(act, p, n.protocol.toUpperCase(Locale.US), p.bgSubtle, p.textMuted);
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        pLp.setMarginStart(FlxUiKit.dp(act, 6));
        proto.setLayoutParams(pLp);
        row.addView(proto);

        String rttStr = n.rttMs == -2 ? s.t("nodes.timeout") : FlxFfiBridge.formatLatencyMs(n.rttMs);
        TextView rtt = new TextView(act);
        rtt.setText(rttStr);
        rtt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        rtt.setTypeface(Typeface.MONOSPACE);
        int col = n.rttMs == -2 ? p.statusDanger
            : (n.rttMs <= 0 ? p.textMuted : (n.rttMs < 80 ? p.statusSuccess : (n.rttMs < 200 ? p.statusAmber : p.statusDanger)));
        rtt.setTextColor(col);
        rtt.setPadding(FlxUiKit.dp(act, 8), 0, selected ? FlxUiKit.dp(act, 6) : 0, 0);
        row.addView(rtt);

        if (selected) {
            ImageView chk = new ImageView(act);
            chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, FlxUiKit.dp(act, 15)));
            chk.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 15), FlxUiKit.dp(act, 15)));
            row.addView(chk);
        }
        return row;
    }
}
