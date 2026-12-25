// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.text.TextUtils;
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
import java.util.Set;

/**
 * Pixel-faithful `flx-design.html` Mobile Proxy -> Nodes sub-tab:
 * single-column unified search bar + expandable subscription group cards + monochrome ISO badges
 * + zero-fake-0ms RTT formatting (`—` when unmeasured).
 */
public final class NodesTabView {
    public interface Callbacks {
        void onSearchChanged(String query);
        void onToggleGroupExpand(String groupKey);
        void onOpenAddSheet();
        void onImportInput(String rawInput);
        void onScanQr();
        void onPingAll();
        void onSelectNode(String nodeId);
        void onRemoveNode(String nodeId);
    }

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        String searchQuery,
        Set<String> collapsedGroups,
        FlxWave3031Controller w31,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        // Unified Search Bar
        LinearLayout searchBar = new LinearLayout(ctx);
        searchBar.setOrientation(LinearLayout.HORIZONTAL);
        searchBar.setGravity(Gravity.CENTER_VERTICAL);
        searchBar.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderHairline, 10));
        searchBar.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 2));
        LinearLayout.LayoutParams sbLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, FlxUiKit.dp(ctx, 38)
        );
        sbLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        searchBar.setLayoutParams(sbLp);

        ImageView searchIc = new ImageView(ctx);
        searchIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.SEARCH, p.textMuted, FlxUiKit.dp(ctx, 15)));
        LinearLayout.LayoutParams siLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15));
        siLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
        searchIc.setLayoutParams(siLp);
        searchBar.addView(searchIc);

        EditText qInput = new EditText(ctx);
        qInput.setHint(s.t("nodes.search_hint"));
        qInput.setText(searchQuery == null ? "" : searchQuery);
        qInput.setTextColor(p.textPrimary);
        qInput.setHintTextColor(p.textMuted);
        qInput.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        qInput.setSingleLine(true);
        qInput.setBackground(null);
        qInput.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f));
        searchBar.addView(qInput);

        TextView filterBtn = FlxUiKit.ghostAction(ctx, p, s.t("nodes.ping_all"), v -> {
            String cur = qInput.getText().toString().trim();
            if (!cur.equals(searchQuery == null ? "" : searchQuery)) {
                cb.onSearchChanged(cur);
            } else {
                cb.onPingAll();
            }
        });
        searchBar.addView(filterBtn);
        root.addView(searchBar);

        // Filter & Group Nodes by Subscription Group
        List<FlxNode> nodes = store.getNodes();
        String q = searchQuery == null ? "" : searchQuery.trim().toLowerCase(Locale.US);
        Map<String, List<FlxNode>> grouped = new LinkedHashMap<>();
        for (FlxNode n : nodes) {
            if (!q.isEmpty()) {
                String hay = (n.name + " " + n.iso + " " + n.protocol + " " + n.group + " " + n.server).toLowerCase(Locale.US);
                if (!hay.contains(q)) continue;
            }
            String g = (n.group == null || n.group.isEmpty()) ? "Default" : n.group;
            List<FlxNode> bucket = grouped.get(g);
            if (bucket == null) {
                bucket = new ArrayList<>();
                grouped.put(g, bucket);
            }
            bucket.add(n);
        }

        String selectedId = store.getSelectedNodeId();
        if (grouped.isEmpty()) {
            LinearLayout emptyCard = FlxUiKit.card(ctx, p, 20);
            emptyCard.setGravity(Gravity.CENTER_HORIZONTAL);
            emptyCard.addView(FlxUiKit.heading(ctx, p, s.t("nodes.empty"), 14));
            TextView addBtn = FlxUiKit.primaryButton(ctx, p, "+ " + s.t("nodes.title"), v -> cb.onOpenAddSheet());
            LinearLayout.LayoutParams aLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            aLp.topMargin = FlxUiKit.dp(ctx, 12);
            addBtn.setLayoutParams(aLp);
            emptyCard.addView(addBtn);
            root.addView(emptyCard);
        } else {
            for (Map.Entry<String, List<FlxNode>> entry : grouped.entrySet()) {
                String grpName = entry.getKey();
                List<FlxNode> grpNodes = entry.getValue();
                boolean expanded = collapsedGroups == null || !collapsedGroups.contains(grpName);

                LinearLayout subCard = FlxUiKit.mobCard(ctx, p);
                LinearLayout hdr = new LinearLayout(ctx);
                hdr.setOrientation(LinearLayout.HORIZONTAL);
                hdr.setGravity(Gravity.CENTER_VERTICAL);
                hdr.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
                hdr.setOnClickListener(v -> cb.onToggleGroupExpand(grpName));

                ImageView chev = new ImageView(ctx);
                chev.setImageDrawable(FlxIcons.create(
                    expanded ? FlxIcons.Kind.CHEVRON_DOWN : FlxIcons.Kind.CHEVRON_RIGHT, p.textSecondary, FlxUiKit.dp(ctx, 14)
                ));
                LinearLayout.LayoutParams chLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));
                chLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
                chev.setLayoutParams(chLp);
                hdr.addView(chev);

                String displayGroup = "Default".equals(grpName) ? s.t("nodes.default_group") : grpName;
                TextView gTitle = FlxUiKit.heading(ctx, p, displayGroup, 13);
                gTitle.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                hdr.addView(gTitle);

                TextView cntTag = FlxUiKit.tagBadge(ctx, p, String.valueOf(grpNodes.size()), false);
                hdr.addView(cntTag);
                subCard.addView(hdr);

                if (expanded) {
                    for (FlxNode node : grpNodes) {
                        subCard.addView(FlxUiKit.hairline(ctx, p, 0));
                        subCard.addView(buildNodeRow(ctx, p, s, node, node.id.equals(selectedId), cb));
                    }
                }
                root.addView(subCard);
            }
        }

        if (w31 != null && (!w31.getStore().getOutboundGroups().isEmpty() || w31.showGroupBuilder)) {
            root.addView(FlxWave3031Views.buildOutboundGroupsCard(
                ctx, p, s, w31.getStore(), nodes,
                w31.draftPoolNodeIds, w31.draftStrictHold, w31.showGroupBuilder,
                w31.groupCallbacks()
            ));
        }
        return root;
    }

    private static View buildNodeRow(
        Context ctx, FlxPalette p, FlxStrings s, FlxNode node, boolean selected, Callbacks cb
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 10));
        if (selected) row.setBackgroundColor(p.bgExpand);
        row.setOnClickListener(v -> cb.onSelectNode(node.id));

        TextView iso = FlxUiKit.monoBadge(
            ctx, p, node.iso,
            selected ? p.accent : p.bgExpand,
            selected ? p.accentContrast : p.textPrimary
        );
        LinearLayout.LayoutParams isoLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        isoLp.setMarginEnd(FlxUiKit.dp(ctx, 10));
        iso.setLayoutParams(isoLp);
        row.addView(iso);

        LinearLayout info = new LinearLayout(ctx);
        info.setOrientation(LinearLayout.VERTICAL);
        info.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        TextView nm = FlxUiKit.heading(ctx, p, node.name, 13);
        nm.setSingleLine(true);
        nm.setEllipsize(TextUtils.TruncateAt.END);
        info.addView(nm);

        TextView meta = FlxUiKit.muted(ctx, p, node.protocol.toUpperCase(Locale.US) + " \u00B7 " + node.server + ":" + node.port, 10);
        meta.setTypeface(Typeface.MONOSPACE);
        meta.setSingleLine(true);
        meta.setEllipsize(TextUtils.TruncateAt.END);
        info.addView(meta);
        row.addView(info);

        String rttStr = FlxFfiBridge.formatLatencyMs(node.rttMs);
        TextView rtt = new TextView(ctx);
        rtt.setText(rttStr);
        rtt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        rtt.setTypeface(Typeface.MONOSPACE);
        int rttColor = node.rttMs <= 0 ? p.textMuted : (node.rttMs < 80 ? p.statusSuccess : (node.rttMs < 200 ? p.statusAmber : p.statusDanger));
        rtt.setTextColor(rttColor);
        rtt.setPadding(FlxUiKit.dp(ctx, 6), 0, FlxUiKit.dp(ctx, 6), 0);
        row.addView(rtt);

        if (selected) {
            ImageView chk = new ImageView(ctx);
            chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, FlxUiKit.dp(ctx, 15)));
            LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15));
            cLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
            chk.setLayoutParams(cLp);
            row.addView(chk);
        }

        TextView rm = FlxUiKit.muted(ctx, p, s.t("nodes.remove"), 11);
        rm.setPadding(FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 6));
        rm.setOnClickListener(v -> cb.onRemoveNode(node.id));
        row.addView(rm);
        return row;
    }

    public static View buildAddSubSheetContent(Context ctx, FlxPalette p, FlxStrings s, Callbacks cb, Runnable dismiss) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        box.addView(FlxUiKit.muted(ctx, p, "VLESS / Hysteria2 / AnyTLS / Subscription URL (local parse only)", 11));

        EditText input = FlxUiKit.inputField(ctx, p, s.t("nodes.input_hint"), "");
        LinearLayout.LayoutParams inLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        inLp.topMargin = FlxUiKit.dp(ctx, 10);
        inLp.bottomMargin = FlxUiKit.dp(ctx, 12);
        input.setLayoutParams(inLp);
        box.addView(input);

        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        TextView imp = FlxUiKit.primaryButton(ctx, p, s.t("nodes.import"), v -> {
            String raw = input.getText().toString().trim();
            if (!raw.isEmpty()) {
                cb.onImportInput(raw);
                dismiss.run();
            }
        });
        LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        b1.setMarginEnd(FlxUiKit.dp(ctx, 8));
        imp.setLayoutParams(b1);
        row.addView(imp);

        TextView qr = FlxUiKit.secondaryButton(ctx, p, s.t("nodes.scan_qr"), v -> {
            dismiss.run();
            cb.onScanQr();
        });
        qr.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(qr);
        box.addView(row);
        return box;
    }
}
