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
import android.widget.TextView;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

/**
 * Pixel-faithful `flx-design.html` Mobile Proxy -> Nodes sub-tab (`L16439-L16470`):
 * - Unified filter bar (`全部订阅 v | 搜索订阅或节点... | 默认排序 v`).
 * - Expandable Subscription Cards with chevron, count badge, host + usage/expiry sub-row,
 *   right quick actions (`speed | refresh | more`), and flush 2dp usage progress hairline.
 * - Expanded node rows with status dot, clean name, protocol badge, `出口` tag, RTT color, and `...` menu.
 */
public final class NodesTabView {
    public interface Callbacks {
        void onSearchChanged(String query);
        void onFilterChanged(String groupFilter);
        void onSortChanged(String sortMode);
        void onToggleGroupExpand(String groupKey);
        void onOpenAddSheet();
        void onImportInput(String rawInput);
        void onScanQr();
        void onPickQrImage();
        void onPingAll();
        void onRefreshSub(String groupKey);
        void onOpenSubMenu(View anchor, String groupKey);
        void onOpenNodeMenu(View anchor, FlxNode node);
        void onSelectNode(String nodeId);
        void onRemoveNode(String nodeId);
    }

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        String searchQuery,
        String groupFilter,
        String sortMode,
        Set<String> collapsedGroups,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        List<FlxNode> allNodes = store.getNodes();
        if (allNodes.isEmpty()) {
            LinearLayout emptyCard = FlxUiKit.card(ctx, p, 24);
            emptyCard.setGravity(Gravity.CENTER_HORIZONTAL);
            ImageView globe = new ImageView(ctx);
            globe.setImageDrawable(FlxIcons.create(FlxIcons.Kind.NODES, p.textMuted, FlxUiKit.dp(ctx, 28)));
            LinearLayout.LayoutParams gLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 28), FlxUiKit.dp(ctx, 28));
            gLp.bottomMargin = FlxUiKit.dp(ctx, 10);
            globe.setLayoutParams(gLp);
            emptyCard.addView(globe);
            emptyCard.addView(FlxUiKit.heading(ctx, p, s.t("nodes.empty"), 14));
            TextView sub = FlxUiKit.muted(ctx, p, s.t("nodes.empty_sub"), 12);
            sub.setGravity(Gravity.CENTER);
            LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            sLp.topMargin = FlxUiKit.dp(ctx, 4);
            sLp.bottomMargin = FlxUiKit.dp(ctx, 14);
            sub.setLayoutParams(sLp);
            emptyCard.addView(sub);
            emptyCard.addView(FlxUiKit.primaryButton(ctx, p, "+ " + s.t("nodes.title"), v -> cb.onOpenAddSheet()));
            root.addView(emptyCard);
            return root;
        }

        // Collect distinct subscription groups
        Map<String, List<FlxNode>> rawGroups = new LinkedHashMap<>();
        for (FlxNode n : allNodes) {
            String g = (n.group == null || n.group.isEmpty()) ? "Default" : n.group;
            List<FlxNode> bucket = rawGroups.get(g);
            if (bucket == null) { bucket = new ArrayList<>(); rawGroups.put(g, bucket); }
            bucket.add(n);
        }

        String curFilter = (groupFilter == null || groupFilter.isEmpty()) ? "all" : groupFilter;
        String filterLabel = "all".equals(curFilter) ? s.t("nodes.filter_all")
            : (curFilter.startsWith("country:") || curFilter.startsWith("proto:")
                ? curFilter.substring(curFilter.indexOf(':') + 1) : displayGroupName(s, curFilter));
        String curSort = (sortMode == null || sortMode.isEmpty()) ? "default" : sortMode;
        String sortLabel = "rtt".equals(curSort) ? (s.isZh() ? "\u5EF6\u8FDF\u4F18\u5148" : "Lowest Latency")
            : ("name".equals(curSort) ? s.t("nodes.sort_name")
                : ("proto".equals(curSort) ? (s.isZh() ? "\u6309\u534F\u8BAE" : "By Protocol") : s.t("nodes.sort_default")));

        root.addView(FlxUiKit.unifiedFilterBar(
            ctx, p,
            filterLabel, anchor -> FlxSearchPopovers.showNodeFilterPopover(anchor, p, s, allNodes, curFilter, cb::onFilterChanged, cb::onOpenAddSheet),
            s.t("nodes.search_hint"), searchQuery, cb::onSearchChanged,
            sortLabel, anchor -> FlxSearchPopovers.showNodeSortPopover(anchor, p, s, curSort, cb::onSortChanged)
        ));

        String q = searchQuery == null ? "" : searchQuery.trim().toLowerCase(Locale.US);
        String selectedId = store.getSelectedNodeId();

        for (Map.Entry<String, List<FlxNode>> entry : rawGroups.entrySet()) {
            String grpKey = entry.getKey();
            if (!"all".equals(curFilter) && !curFilter.startsWith("country:") && !curFilter.startsWith("proto:") && !curFilter.equals(grpKey)) continue;
            String dispName = displayGroupName(s, grpKey);
            boolean groupSelfMatch = q.isEmpty() || dispName.toLowerCase(Locale.US).contains(q);
            List<FlxNode> visible = new ArrayList<>();
            for (FlxNode n : entry.getValue()) {
                if (curFilter.startsWith("country:") && !curFilter.substring(8).equalsIgnoreCase(n.iso == null ? "XX" : n.iso)) continue;
                if (curFilter.startsWith("proto:") && !curFilter.substring(6).equalsIgnoreCase(formatProto(n.protocol))) continue;
                if (groupSelfMatch) {
                    visible.add(n);
                } else {
                    String hay = (n.name + " " + n.iso + " " + n.protocol + " " + n.server).toLowerCase(Locale.US);
                    if (hay.contains(q)) visible.add(n);
                }
            }
            if (visible.isEmpty()) continue;
            sortNodes(visible, curSort);

            boolean expanded = collapsedGroups == null || !collapsedGroups.contains(grpKey);
            root.addView(buildSubscriptionCard(ctx, p, s, grpKey, dispName, visible, selectedId, expanded, cb));
        }
        return root;
    }

    private static View buildSubscriptionCard(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        String grpKey,
        String dispName,
        List<FlxNode> grpNodes,
        String selectedId,
        boolean expanded,
        Callbacks cb
    ) {
        LinearLayout card = FlxUiKit.mobCard(ctx, p);

        // Header container
        LinearLayout hdrWrap = new LinearLayout(ctx);
        hdrWrap.setOrientation(LinearLayout.VERTICAL);
        hdrWrap.setOnClickListener(v -> cb.onToggleGroupExpand(grpKey));

        LinearLayout topRow = new LinearLayout(ctx);
        topRow.setOrientation(LinearLayout.HORIZONTAL);
        topRow.setGravity(Gravity.CENTER_VERTICAL);
        topRow.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 4));

        ImageView chev = new ImageView(ctx);
        chev.setImageDrawable(FlxIcons.create(
            expanded ? FlxIcons.Kind.CHEVRON_DOWN : FlxIcons.Kind.CHEVRON_RIGHT, p.textSecondary, FlxUiKit.dp(ctx, 14)
        ));
        LinearLayout.LayoutParams chLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));
        chLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
        chev.setLayoutParams(chLp);
        topRow.addView(chev);

        LinearLayout titleWrap = new LinearLayout(ctx);
        titleWrap.setOrientation(LinearLayout.HORIZONTAL);
        titleWrap.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams twLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        twLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
        titleWrap.setLayoutParams(twLp);

        LinearLayout innerRow = new LinearLayout(ctx);
        innerRow.setOrientation(LinearLayout.HORIZONTAL);
        innerRow.setGravity(Gravity.CENTER_VERTICAL);
        innerRow.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));

        TextView title = FlxUiKit.heading(ctx, p, dispName, 14);
        title.setSingleLine(true);
        title.setEllipsize(TextUtils.TruncateAt.END);
        title.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
        ));
        innerRow.addView(title);

        TextView cnt = FlxUiKit.tagBadge(ctx, p, grpNodes.size() + s.t("nodes.count_suffix"), false);
        LinearLayout.LayoutParams cntLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        cntLp.setMarginStart(FlxUiKit.dp(ctx, 6));
        cnt.setLayoutParams(cntLp);
        innerRow.addView(cnt);
        titleWrap.addView(innerRow);
        topRow.addView(titleWrap);

        topRow.addView(miniIconBtn(ctx, p, FlxIcons.Kind.SPEED, v -> cb.onPingAll()));
        topRow.addView(miniIconBtn(ctx, p, FlxIcons.Kind.REFRESH, v -> cb.onRefreshSub(grpKey)));
        topRow.addView(miniIconBtn(ctx, p, FlxIcons.Kind.MORE, v -> cb.onOpenSubMenu(v, grpKey)));
        hdrWrap.addView(topRow);

        // Sub-row: host + usage/expiry
        String host = grpNodes.get(0).server;
        LinearLayout metaRow = new LinearLayout(ctx);
        metaRow.setOrientation(LinearLayout.HORIZONTAL);
        metaRow.setGravity(Gravity.CENTER_VERTICAL);
        metaRow.setPadding(FlxUiKit.dp(ctx, 30), 0, FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 9));
        TextView hostTv = FlxUiKit.muted(ctx, p, host + "  \u00B7  " + s.t("nodes.usage_meta"), 10);
        hostTv.setTypeface(Typeface.MONOSPACE);
        hostTv.setSingleLine(true);
        hostTv.setEllipsize(TextUtils.TruncateAt.END);
        metaRow.addView(hostTv);
        hdrWrap.addView(metaRow);

        // Flush 2dp usage bar at bottom of header
        FrameLayout barTrack = new FrameLayout(ctx);
        barTrack.setBackgroundColor(p.bgTrack);
        barTrack.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, FlxUiKit.dp(ctx, 2)));
        View barFill = new View(ctx);
        barFill.setBackgroundColor(p.statusSuccess);
        LinearLayout barRow = new LinearLayout(ctx);
        barRow.setOrientation(LinearLayout.HORIZONTAL);
        barRow.setLayoutParams(new FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));
        barFill.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 18f));
        View barRest = new View(ctx);
        barRest.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 82f));
        barRow.addView(barFill);
        barRow.addView(barRest);
        barTrack.addView(barRow);
        hdrWrap.addView(barTrack);
        card.addView(hdrWrap);

        if (expanded) {
            for (int i = 0; i < grpNodes.size(); i++) {
                if (i > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
                FlxNode node = grpNodes.get(i);
                card.addView(buildNodeRow(ctx, p, s, node, node.id.equals(selectedId), cb));
            }
        }
        return card;
    }

    private static View buildNodeRow(
        Context ctx, FlxPalette p, FlxStrings s, FlxNode node, boolean selected, Callbacks cb
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackground(FlxUiKit.pressableRect(ctx, selected ? p.bgExpand : p.bgCard, 0, 0, !p.isLightSurface, false));
        row.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10));
        row.setOnClickListener(v -> cb.onSelectNode(node.id));

        int dotCol = selected ? p.statusSuccess : (node.rttMs > 0 ? p.borderStrong : p.textMuted);
        View dot = FlxUiKit.statusDot(ctx, dotCol, 7);
        ((LinearLayout.LayoutParams) dot.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 10));
        row.addView(dot);

        LinearLayout leftWrap = new LinearLayout(ctx);
        leftWrap.setOrientation(LinearLayout.HORIZONTAL);
        leftWrap.setGravity(Gravity.CENTER_VERTICAL);
        leftWrap.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));

        LinearLayout inner = new LinearLayout(ctx);
        inner.setOrientation(LinearLayout.HORIZONTAL);
        inner.setGravity(Gravity.CENTER_VERTICAL);
        inner.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));

        TextView nm = FlxUiKit.label(ctx, p, node.name, 13, false);
        if (selected) nm.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        nm.setSingleLine(true);
        nm.setEllipsize(TextUtils.TruncateAt.END);
        nm.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
        ));
        inner.addView(nm);

        TextView proto = FlxUiKit.monoBadge(ctx, p, formatProto(node.protocol), p.bgSubtle, p.textSecondary);
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        pLp.setMarginStart(FlxUiKit.dp(ctx, 6));
        proto.setLayoutParams(pLp);
        inner.addView(proto);

        if (selected) {
            TextView exitTag = FlxUiKit.tagBadge(ctx, p, s.t("nodes.exit_tag"), true);
            LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            eLp.setMarginStart(FlxUiKit.dp(ctx, 5));
            exitTag.setLayoutParams(eLp);
            inner.addView(exitTag);
        }
        leftWrap.addView(inner);
        row.addView(leftWrap);

        String rttStr = node.rttMs == -2 ? s.t("nodes.timeout") : FlxFfiBridge.formatLatencyMs(node.rttMs);
        TextView rtt = new TextView(ctx);
        rtt.setText(rttStr);
        rtt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        rtt.setTypeface(Typeface.MONOSPACE);
        int rttColor = node.rttMs == -2 ? p.statusDanger
            : (node.rttMs <= 0 ? p.textMuted : (node.rttMs < 80 ? p.statusSuccess : (node.rttMs < 200 ? p.statusAmber : p.statusDanger)));
        rtt.setTextColor(rttColor);
        rtt.setPadding(FlxUiKit.dp(ctx, 6), 0, FlxUiKit.dp(ctx, 4), 0);
        row.addView(rtt);

        row.addView(miniIconBtn(ctx, p, FlxIcons.Kind.MORE, v -> cb.onOpenNodeMenu(v, node)));
        return row;
    }

    private static View miniIconBtn(Context ctx, FlxPalette p, FlxIcons.Kind kind, View.OnClickListener onClick) {
        FrameLayout f = new FrameLayout(ctx);
        f.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 28), FlxUiKit.dp(ctx, 28)));
        f.setBackground(FlxUiKit.pressableOval(ctx, android.graphics.Color.TRANSPARENT, 0, !p.isLightSurface, false));
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(kind, p.textSecondary, FlxUiKit.dp(ctx, 14)));
        iv.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), Gravity.CENTER));
        f.addView(iv);
        f.setOnClickListener(onClick);
        return f;
    }

    private static String displayGroupName(FlxStrings s, String raw) {
        if ("Default".equals(raw)) return s.t("nodes.default_sub");
        if ("Manual".equals(raw)) return s.t("nodes.manual_sub");
        return raw;
    }

    private static String formatProto(String proto) {
        if ("hysteria2".equalsIgnoreCase(proto)) return "Hysteria2";
        if ("anytls".equalsIgnoreCase(proto)) return "AnyTLS";
        if ("vless".equalsIgnoreCase(proto)) return "VLESS";
        return proto.toUpperCase(Locale.US);
    }

    private static void sortNodes(List<FlxNode> list, String mode) {
        if ("rtt".equals(mode)) {
            Collections.sort(list, Comparator.comparingInt(n -> n.rttMs <= 0 ? 99999 : n.rttMs));
        } else if ("name".equals(mode)) {
            Collections.sort(list, Comparator.comparing(n -> n.name.toLowerCase(Locale.US)));
        } else if ("proto".equals(mode)) {
            Collections.sort(list, Comparator.comparing(n -> formatProto(n.protocol).toLowerCase(Locale.US)));
        }
    }
}
