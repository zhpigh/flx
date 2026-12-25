// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.TextView;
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
 * 1:1 `flx-design.html` rich anchored search-bar dropdowns backed by `FlxPopoverBubble`
 * (5dp padded bubble + 6dp inset rounded pills + seamless top arrow + soft shadow + scrim):
 * 1. Proxy Nodes `默认排序` (`renderSortDropdown`, L3566-3595)
 * 2. Proxy Nodes `全部订阅` (`node-group-dd`, L6343-6415)
 * 3. Proxy Rules `默认规则` (`rule-group-dd`, L7479-7540)
 * 4. Mesh `全部设备 / 我的局域网` (`mesh-circle-dd`, L16886-16912).
 */
final class FlxSearchPopovers {
    interface OnPick { void onPick(String key); }

    private FlxSearchPopovers() { }

    /** Proxy -> Nodes -> Right `默认排序` 4-item 2-line dropdown (`flx-design.html:3566-3595`). */
    static void showNodeSortPopover(
        View anchor, FlxPalette p, FlxStrings s, String activeSort, OnPick onPick
    ) {
        if (anchor == null) return;
        Context ctx = anchor.getContext();
        boolean zh = s.isZh();
        LinearLayout host = new LinearLayout(ctx);
        host.setOrientation(LinearLayout.VERTICAL);
        final PopupWindow[] ref = new PopupWindow[1];

        host.addView(sectionHeader(ctx, p, zh ? "\u8282\u70B9\u6392\u5E8F\u65B9\u5F0F" : "Sort Nodes", null));
        String[][] items = {
            {"default", s.t("nodes.sort_default"), zh ? "\u6309\u8BA2\u9605\u4E0E\u6DFB\u52A0\u539F\u59CB\u987A\u5E8F" : "Original subscription and added order"},
            {"rtt", zh ? "\u5EF6\u8FDF\u4F18\u5148" : "Lowest Latency", zh ? "\u5EF6\u8FDF\u4ECE\u4F4E\u5230\u9AD8\uFF0C\u8D85\u65F6\u6C89\u5E95" : "Fastest first, timeouts last"},
            {"name", s.t("nodes.sort_name"), zh ? "\u6309\u8282\u70B9\u540D\u79F0\u5B57\u6BCD/\u62FC\u97F3\u6392\u5E8F" : "Alphabetical node name order"},
            {"proto", zh ? "\u6309\u534F\u8BAE" : "By Protocol", zh ? "\u6309 VLESS / Hysteria2 \u7B49\u5F52\u7C7B" : "Group by VLESS, Hysteria2, etc."}
        };
        for (String[] it : items) {
            final String k = it[0];
            boolean sel = k.equals(activeSort);
            host.addView(twoLineItem(ctx, p, it[1], it[2], sel, v -> {
                if (ref[0] != null) ref[0].dismiss();
                if (onPick != null) onPick.onPick(k);
            }));
        }
        ref[0] = FlxPopoverBubble.showAnchored(anchor, p, host, FlxUiKit.dp(ctx, 228), FlxUiKit.dp(ctx, 260), true);
    }

    /** Proxy -> Nodes -> Left `全部订阅` 4-dim sectioned dropdown (`flx-design.html:6343-6415`). */
    static void showNodeFilterPopover(
        View anchor, FlxPalette p, FlxStrings s, List<FlxNode> allNodes,
        String activeFilter, OnPick onPick, Runnable onAddGroup
    ) {
        if (anchor == null) return;
        Context ctx = anchor.getContext();
        boolean zh = s.isZh();
        final String[] dim = {
            activeFilter != null && activeFilter.startsWith("country:") ? "country"
                : (activeFilter != null && activeFilter.startsWith("proto:") ? "proto" : "sub")
        };
        final PopupWindow[] ref = new PopupWindow[1];
        LinearLayout host = new LinearLayout(ctx);
        host.setOrientation(LinearLayout.VERTICAL);

        Runnable rebuild = new Runnable() {
            @Override public void run() {
                host.removeAllViews();
                boolean isAll = activeFilter == null || activeFilter.isEmpty() || "all".equals(activeFilter);
                host.addView(countItem(ctx, p, s.t("nodes.filter_all"), String.valueOf(allNodes.size()), isAll, false, null, v -> {
                    if (ref[0] != null) ref[0].dismiss();
                    if (onPick != null) onPick.onPick("all");
                }));

                // Compact 4-way dimension segment (订阅 | 地区 | 协议 | 节点)
                LinearLayout segWrap = new LinearLayout(ctx);
                segWrap.setPadding(FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 4));
                String[] dKeys = {"sub", "country", "proto", "node"};
                String[] dLbls = zh
                    ? new String[]{"\u8BA2\u9605", "\u5730\u533A", "\u534F\u8BAE", "\u8282\u70B9"}
                    : new String[]{"Sub", "Region", "Proto", "Node"};
                segWrap.addView(FlxUiKit.segmentedControl(ctx, p, dKeys, dLbls, dim[0], k -> {
                    dim[0] = k;
                    if ("node".equals(k)) {
                        if (ref[0] != null) ref[0].dismiss();
                        if (onPick != null) onPick.onPick("all");
                    } else {
                        run();
                    }
                }), new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
                host.addView(segWrap);

                // Section: My Groups + [+]
                host.addView(sectionHeader(ctx, p, zh ? "\u6211\u7684\u5206\u7EC4" : "My Groups", v -> {
                    if (ref[0] != null) ref[0].dismiss();
                    if (onAddGroup != null) onAddGroup.run();
                }));
                host.addView(emptyHint(ctx, p, zh ? "\u6682\u65E0\u81EA\u5EFA\u5206\u7EC4" : "No custom groups"));

                // Dynamic section by Sub / Region / Proto
                if (!"node".equals(dim[0])) {
                    String secTitle = "sub".equals(dim[0]) ? (zh ? "\u6309\u8BA2\u9605" : "By Subscription")
                        : ("country".equals(dim[0]) ? (zh ? "\u6309\u5730\u533A" : "By Region")
                            : (zh ? "\u6309\u534F\u8BAE" : "By Protocol"));
                    host.addView(sectionHeader(ctx, p, secTitle, null));
                    Map<String, Integer> counts = new LinkedHashMap<>();
                    for (FlxNode n : allNodes) {
                        String key = "sub".equals(dim[0]) ? ((n.group == null || n.group.isEmpty()) ? "Default" : n.group)
                            : ("country".equals(dim[0]) ? ((n.iso == null || n.iso.isEmpty()) ? "XX" : n.iso)
                                : formatProto(n.protocol));
                        counts.put(key, counts.getOrDefault(key, 0) + 1);
                    }
                    for (Map.Entry<String, Integer> e : counts.entrySet()) {
                        String filterVal = "sub".equals(dim[0]) ? e.getKey() : (dim[0] + ":" + e.getKey());
                        String label = ("sub".equals(dim[0]) && "Default".equals(e.getKey())) ? s.t("nodes.default_sub")
                            : (("sub".equals(dim[0]) && "Manual".equals(e.getKey())) ? s.t("nodes.manual_sub") : e.getKey());
                        boolean sel = filterVal.equals(activeFilter);
                        host.addView(countItem(ctx, p, label, String.valueOf(e.getValue()), sel, "proto".equals(dim[0]), null, v -> {
                            if (ref[0] != null) ref[0].dismiss();
                            if (onPick != null) onPick.onPick(filterVal);
                        }));
                    }
                }
            }
        };
        rebuild.run();
        ref[0] = FlxPopoverBubble.showAnchored(anchor, p, host, FlxUiKit.dp(ctx, 248), FlxUiKit.dp(ctx, 290), false);
    }

    /** Proxy -> Rules -> Left `默认规则` sectioned dropdown (`flx-design.html:7479-7540`). */
    static void showRuleGroupPopover(
        View anchor, FlxPalette p, FlxStrings s, FlxStateStore store,
        FlxRulesAuditStore rulesStore, V1RuntimeState v1State, OnPick onPick, Runnable onAddGroup
    ) {
        if (anchor == null) return;
        Context ctx = anchor.getContext();
        boolean zh = s.isZh();
        String cur = store.getRuleGroupId();
        int ruleCnt = rulesStore != null ? rulesStore.getRules().size() : 4;
        LinearLayout host = new LinearLayout(ctx);
        host.setOrientation(LinearLayout.VERTICAL);
        final PopupWindow[] ref = new PopupWindow[1];

        host.addView(sectionHeader(ctx, p, zh ? "\u7CFB\u7EDF\u5185\u7F6E" : "Built-in", null));
        List<String[]> builtins = new ArrayList<>();
        builtins.add(new String[]{"default", s.t("rules.group_default")});
        if ("cn_lite".equals(cur)) builtins.add(new String[]{"cn_lite", zh ? "\u7CBE\u7B80\u5206\u6D41" : "Lite Split"});
        builtins.add(new String[]{"work_dev", zh ? "\u529E\u516C\u5F00\u53D1" : "Work & Dev"});
        for (String[] bg : builtins) {
            final String id = bg[0];
            host.addView(countItem(ctx, p, bg[1], String.valueOf(ruleCnt), id.equals(cur), false, FlxIcons.Kind.COPY, v -> {
                if (ref[0] != null) ref[0].dismiss();
                if (onPick != null) onPick.onPick(id);
            }));
        }

        host.addView(sectionHeader(ctx, p, zh ? "\u6211\u7684\u5206\u7EC4" : "My Groups", v -> {
            if (ref[0] != null) ref[0].dismiss();
            if (onAddGroup != null) onAddGroup.run();
        }));
        if (v1State == null || v1State.customRuleGroups.isEmpty()) {
            host.addView(emptyHint(ctx, p, zh ? "\u6682\u65E0\u81EA\u5EFA\u5206\u7EC4" : "No custom groups"));
        } else {
            for (String cg : v1State.customRuleGroups) {
                host.addView(countItem(ctx, p, cg, String.valueOf(ruleCnt), cg.equals(cur), false, null, v -> {
                    if (ref[0] != null) ref[0].dismiss();
                    if (onPick != null) onPick.onPick(cg);
                }));
            }
        }

        List<FlxNode> nodes = store.getNodes();
        if (!nodes.isEmpty()) {
            host.addView(sectionHeader(ctx, p, zh ? "\u8BA2\u9605\u81EA\u5E26" : "From Subscriptions", null));
            host.addView(countItem(ctx, p, s.t("nodes.default_sub"), String.valueOf(nodes.size()), false, false, null, v -> {
                if (ref[0] != null) ref[0].dismiss();
                if (onPick != null) onPick.onPick("default");
            }));
        }
        ref[0] = FlxPopoverBubble.showAnchored(anchor, p, host, FlxUiKit.dp(ctx, 244), FlxUiKit.dp(ctx, 280), false);
    }

    /** Mesh -> Left `全部设备 / 我的局域网` dropdown (`flx-design.html:16886-16912`). */
    static void showMeshCirclePopover(
        View anchor, FlxPalette p, FlxStrings s, String activeCircle,
        int totalDevs, OnPick onPick, Runnable onAddLan
    ) {
        if (anchor == null) return;
        Context ctx = anchor.getContext();
        boolean zh = s.isZh();
        boolean isAll = activeCircle == null || activeCircle.isEmpty() || "all".equals(activeCircle);
        LinearLayout host = new LinearLayout(ctx);
        host.setOrientation(LinearLayout.VERTICAL);
        final PopupWindow[] ref = new PopupWindow[1];

        host.addView(countItem(ctx, p, s.t("mesh.all_devices"), String.valueOf(totalDevs), isAll, false, null, v -> {
            if (ref[0] != null) ref[0].dismiss();
            if (onPick != null) onPick.onPick("all");
        }));
        host.addView(sectionHeader(ctx, p, zh ? "\u6211\u7684\u5C40\u57DF\u7F51" : "My LANs", v -> {
            if (ref[0] != null) ref[0].dismiss();
            if (onAddLan != null) onAddLan.run();
        }));
        host.addView(lanEditRow(ctx, p, s.t("mesh.default_lan"), String.valueOf(totalDevs), "default".equals(activeCircle),
            v -> { if (ref[0] != null) ref[0].dismiss(); if (onPick != null) onPick.onPick("default"); },
            v -> { if (ref[0] != null) ref[0].dismiss(); if (onAddLan != null) onAddLan.run(); }));
        ref[0] = FlxPopoverBubble.showAnchored(anchor, p, host, FlxUiKit.dp(ctx, 224), FlxUiKit.dp(ctx, 240), false);
    }

    private static View lanEditRow(
        Context ctx, FlxPalette p, String label, String count, boolean selected,
        View.OnClickListener onRow, View.OnClickListener onEdit
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackground(FlxPopoverBubble.itemBackground(ctx, p, selected));
        row.setPadding(FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 6));
        LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        rLp.bottomMargin = FlxUiKit.dp(ctx, 1);
        row.setLayoutParams(rLp);
        row.setOnClickListener(onRow);

        TextView tv = FlxUiKit.label(ctx, p, label, 12, false);
        if (selected) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        tv.setSingleLine(true);
        tv.setEllipsize(TextUtils.TruncateAt.END);
        row.addView(tv);

        FrameLayout editBtn = new FrameLayout(ctx);
        int sz = FlxUiKit.dp(ctx, 22);
        LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(sz, sz);
        eLp.setMarginStart(FlxUiKit.dp(ctx, 4));
        editBtn.setLayoutParams(eLp);
        ImageView ic = new ImageView(ctx);
        int icSz = FlxUiKit.dp(ctx, 12);
        ic.setImageDrawable(FlxIcons.create(FlxIcons.Kind.EDIT, p.textMuted, icSz));
        ic.setLayoutParams(new FrameLayout.LayoutParams(icSz, icSz, Gravity.CENTER));
        editBtn.addView(ic);
        editBtn.setOnClickListener(onEdit);
        row.addView(editBtn);

        View spacer = new View(ctx);
        spacer.setLayoutParams(new LinearLayout.LayoutParams(0, 1, 1f));
        row.addView(spacer);

        TextView cnt = FlxUiKit.muted(ctx, p, count, 11);
        cnt.setTypeface(Typeface.MONOSPACE);
        row.addView(cnt);
        return row;
    }

    private static View sectionHeader(Context ctx, FlxPalette p, String title, View.OnClickListener onPlus) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 3));
        TextView tv = FlxUiKit.muted(ctx, p, title, 11);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(tv);
        if (onPlus != null) {
            FrameLayout btn = new FrameLayout(ctx);
            int sz = FlxUiKit.dp(ctx, 22);
            btn.setLayoutParams(new LinearLayout.LayoutParams(sz, sz));
            ImageView iv = new ImageView(ctx);
            int ic = FlxUiKit.dp(ctx, 13);
            iv.setImageDrawable(FlxIcons.create(FlxIcons.Kind.PLUS, p.textSecondary, ic));
            iv.setLayoutParams(new FrameLayout.LayoutParams(ic, ic, Gravity.CENTER));
            btn.addView(iv);
            btn.setOnClickListener(onPlus);
            row.addView(btn);
        }
        return row;
    }

    private static View emptyHint(Context ctx, FlxPalette p, String text) {
        TextView tv = FlxUiKit.muted(ctx, p, text, 11);
        tv.setPadding(FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 3), FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 5));
        return tv;
    }

    private static View twoLineItem(
        Context ctx, FlxPalette p, String title, String desc, boolean selected, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackground(FlxPopoverBubble.itemBackground(ctx, p, selected));
        row.setPadding(FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 6));
        LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        rLp.bottomMargin = FlxUiKit.dp(ctx, 1);
        row.setLayoutParams(rLp);
        row.setOnClickListener(onClick);

        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        TextView t = FlxUiKit.label(ctx, p, title, 12, false);
        t.setTypeface(Typeface.create("sans-serif-medium", selected ? Typeface.BOLD : Typeface.NORMAL));
        col.addView(t);
        TextView d = FlxUiKit.muted(ctx, p, desc, 11);
        d.setSingleLine(true);
        d.setEllipsize(TextUtils.TruncateAt.END);
        col.addView(d);
        row.addView(col);

        if (selected) {
            ImageView chk = new ImageView(ctx);
            int sz = FlxUiKit.dp(ctx, 14);
            chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, sz));
            LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(sz, sz);
            cLp.setMarginStart(FlxUiKit.dp(ctx, 6));
            chk.setLayoutParams(cLp);
            row.addView(chk);
        }
        return row;
    }

    private static View countItem(
        Context ctx, FlxPalette p, String label, String count, boolean selected,
        boolean mono, FlxIcons.Kind inlineIcon, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackground(FlxPopoverBubble.itemBackground(ctx, p, selected));
        row.setPadding(FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 6));
        LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        rLp.bottomMargin = FlxUiKit.dp(ctx, 1);
        row.setLayoutParams(rLp);
        row.setOnClickListener(onClick);

        TextView tv = FlxUiKit.label(ctx, p, label, 12, false);
        if (mono) tv.setTypeface(Typeface.MONOSPACE);
        else if (selected) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        tv.setSingleLine(true);
        tv.setEllipsize(TextUtils.TruncateAt.END);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(tv);

        if (inlineIcon != null) {
            ImageView ic = new ImageView(ctx);
            int sz = FlxUiKit.dp(ctx, 12);
            ic.setImageDrawable(FlxIcons.create(inlineIcon, p.textMuted, sz));
            LinearLayout.LayoutParams iLp = new LinearLayout.LayoutParams(sz, sz);
            iLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
            ic.setLayoutParams(iLp);
            row.addView(ic);
        }

        TextView cnt = FlxUiKit.muted(ctx, p, count, 11);
        cnt.setTypeface(Typeface.MONOSPACE);
        cnt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        row.addView(cnt);
        return row;
    }

    private static String formatProto(String proto) {
        if (proto == null) return "VLESS";
        if ("hysteria2".equalsIgnoreCase(proto)) return "Hysteria2";
        if ("anytls".equalsIgnoreCase(proto)) return "AnyTLS";
        if ("vless".equalsIgnoreCase(proto)) return "VLESS";
        return proto.toUpperCase(Locale.US);
    }
}
