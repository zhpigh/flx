// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import java.util.List;

/**
 * Nodes & Subscriptions tab: supports pasting subscription URLs (`http/https`),
 * node share URIs, QR scan import, live TCP latency testing, and clean text-action removal
 * (zero raw trash can icon).
 */
public final class NodesTabView {
    public interface Callbacks {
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
        FlxWave3031Controller w31,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        // Import Card
        LinearLayout importCard = FlxUiKit.card(ctx, p, 18);
        importCard.addView(FlxUiKit.heading(ctx, p, s.t("nodes.title"), 18));

        EditText input = FlxUiKit.inputField(ctx, p, s.t("nodes.input_hint"), "");
        LinearLayout.LayoutParams inLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        inLp.topMargin = FlxUiKit.dp(ctx, 12);
        inLp.bottomMargin = FlxUiKit.dp(ctx, 12);
        input.setLayoutParams(inLp);
        importCard.addView(input);

        LinearLayout btnRow = new LinearLayout(ctx);
        btnRow.setOrientation(LinearLayout.HORIZONTAL);

        TextView importBtn = FlxUiKit.primaryButton(ctx, p, s.t("nodes.import"), v -> {
            String raw = input.getText().toString().trim();
            if (!raw.isEmpty()) {
                cb.onImportInput(raw);
            }
        });
        LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        b1.rightMargin = FlxUiKit.dp(ctx, 8);
        importBtn.setLayoutParams(b1);
        btnRow.addView(importBtn);

        TextView qrBtn = FlxUiKit.secondaryButton(ctx, p, s.t("nodes.scan_qr"), v -> cb.onScanQr());
        LinearLayout.LayoutParams b2 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        b2.rightMargin = FlxUiKit.dp(ctx, 8);
        qrBtn.setLayoutParams(b2);
        btnRow.addView(qrBtn);

        TextView pingBtn = FlxUiKit.secondaryButton(ctx, p, s.t("nodes.ping_all"), v -> cb.onPingAll());
        LinearLayout.LayoutParams b3 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        pingBtn.setLayoutParams(b3);
        btnRow.addView(pingBtn);

        importCard.addView(btnRow);

        List<String> subs = store.getSubscriptions();
        if (!subs.isEmpty()) {
            importCard.addView(FlxUiKit.hairline(ctx, p, 12));
            for (String sub : subs) {
                TextView subLine = FlxUiKit.label(ctx, p, "SUB  " + sub, 12, true);
                subLine.setTypeface(Typeface.MONOSPACE);
                importCard.addView(subLine);
            }
        }
        root.addView(importCard);

        // Node List Card
        LinearLayout listCard = FlxUiKit.card(ctx, p, 16);
        List<FlxNode> nodes = store.getNodes();
        String selectedId = store.getSelectedNodeId();
        if (nodes.isEmpty()) {
            listCard.addView(FlxUiKit.label(ctx, p, s.t("nodes.empty"), 14, true));
        } else {
            for (int i = 0; i < nodes.size(); i++) {
                FlxNode node = nodes.get(i);
                if (i > 0) {
                    listCard.addView(FlxUiKit.hairline(ctx, p, 8));
                }
                boolean selected = node.id.equals(selectedId);
                LinearLayout row = new LinearLayout(ctx);
                row.setOrientation(LinearLayout.HORIZONTAL);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setMinimumHeight(FlxUiKit.dp(ctx, 56));
                row.setOnClickListener(v -> cb.onSelectNode(node.id));

                TextView iso = FlxUiKit.monoBadge(
                    ctx, p, node.iso,
                    selected ? p.accentSoft : p.bgSubtle,
                    selected ? p.accent : p.textPrimary
                );
                LinearLayout.LayoutParams isoLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                isoLp.rightMargin = FlxUiKit.dp(ctx, 12);
                iso.setLayoutParams(isoLp);
                row.addView(iso);

                LinearLayout info = new LinearLayout(ctx);
                info.setOrientation(LinearLayout.VERTICAL);
                info.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                info.addView(FlxUiKit.heading(ctx, p, node.name, 15));
                String rttStr = FlxFfiBridge.formatLatencyMs(node.rttMs);
                TextView sub = FlxUiKit.label(
                    ctx, p, node.protocol.toUpperCase() + "  " + node.server + ":" + node.port + "  " + rttStr, 12, true
                );
                sub.setTypeface(Typeface.MONOSPACE);
                info.addView(sub);
                row.addView(info);

                if (selected) {
                    TextView activeBadge = FlxUiKit.monoBadge(ctx, p, s.t("nodes.selected"), p.accentSoft, p.accent);
                    LinearLayout.LayoutParams abLp = new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
                    );
                    abLp.rightMargin = FlxUiKit.dp(ctx, 8);
                    activeBadge.setLayoutParams(abLp);
                    row.addView(activeBadge);
                }

                // Clean text action button (no raw trash can icon)
                TextView removeBtn = FlxUiKit.label(ctx, p, s.t("nodes.remove"), 13, true);
                removeBtn.setMinHeight(FlxUiKit.dp(ctx, 44));
                removeBtn.setGravity(Gravity.CENTER);
                removeBtn.setPadding(FlxUiKit.dp(ctx, 10), 0, FlxUiKit.dp(ctx, 6), 0);
                removeBtn.setOnClickListener(v -> cb.onRemoveNode(node.id));
                row.addView(removeBtn);

                listCard.addView(row);
            }
        }
        root.addView(listCard);
        if (w31 != null) {
            root.addView(FlxWave3031Views.buildOutboundGroupsCard(
                ctx, p, s, w31.getStore(), nodes,
                w31.draftPoolNodeIds, w31.draftStrictHold, w31.showGroupBuilder,
                w31.groupCallbacks()
            ));
        }
        return root;
    }
}
