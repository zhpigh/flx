// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.os.Build;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import java.util.List;
import java.util.Locale;

/**
 * Pixel-faithful `flx-design.html` Mobile Mesh (`组网`) tab:
 * - Single-column device list with 32dp corner-dot tiles and NO toggle on self (`本机`).
 * - Unified search + status filter (`全部` / `在线` / `已断开`).
 * - Direct LAN/USB pairing (`MeshLocalServer` + `PairingCodec`) & BLAKE3-verified file transfer.
 */
public final class MeshTabView {
    public interface Callbacks {
        void onSearchChanged(String query);
        void onStatusFilterChanged(String filter);
        void onToggleCircleEnabled();
        void onTogglePeerConnected();
        void onForgetPeer();
        void onProbeAndPair(String input, String pin);
        void onGenerateLocalPair();
        void onCopyLocalPair(String text);
        void onPickFileToSend(String endpointInput, String pin);
        void onReceiveFromPeer(String endpointInput, String pin);
    }

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        MeshLocalServer localServer,
        String statusNote,
        String searchQuery,
        String statusFilter,
        boolean circleEnabled,
        FlxWave3031Controller w31,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        // Unified Search + Status Filter Bar
        LinearLayout bar = new LinearLayout(ctx);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderHairline, 10));
        bar.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 2));
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, FlxUiKit.dp(ctx, 38)
        );
        bLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        bar.setLayoutParams(bLp);

        ImageView searchIc = new ImageView(ctx);
        searchIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.SEARCH, p.textMuted, FlxUiKit.dp(ctx, 15)));
        LinearLayout.LayoutParams siLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15));
        siLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
        searchIc.setLayoutParams(siLp);
        bar.addView(searchIc);

        EditText qInput = new EditText(ctx);
        qInput.setHint(s.t("mesh.search_hint"));
        qInput.setText(searchQuery == null ? "" : searchQuery);
        qInput.setTextColor(p.textPrimary);
        qInput.setHintTextColor(p.textMuted);
        qInput.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        qInput.setSingleLine(true);
        qInput.setBackground(null);
        qInput.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f));
        bar.addView(qInput);

        String curFilter = statusFilter == null ? "all" : statusFilter;
        String nextFilter = "all".equals(curFilter) ? "online" : ("online".equals(curFilter) ? "offline" : "all");
        String filterLbl = "online".equals(curFilter) ? s.t("mesh.filter_online")
            : ("offline".equals(curFilter) ? s.t("mesh.filter_offline") : s.t("mesh.filter_all"));
        bar.addView(FlxUiKit.ghostAction(ctx, p, filterLbl + " \u25BE", v -> {
            cb.onSearchChanged(qInput.getText().toString().trim());
            cb.onStatusFilterChanged(nextFilter);
        }));
        root.addView(bar);

        if (statusNote != null && !statusNote.isEmpty()) {
            LinearLayout banner = FlxUiKit.card(ctx, p, 12);
            TextView tv = FlxUiKit.label(ctx, p, statusNote, 11, false);
            tv.setTypeface(Typeface.MONOSPACE);
            banner.addView(tv);
            root.addView(banner);
        }

        // Single-Column LAN Devices Card
        CircleItem activeCircle = w31 != null ? w31.getStore().getSelectedCircle() : CircleItem.createDefaultPersonal();
        boolean hasPeer = !store.getPeerName().isEmpty();
        boolean peerOn = circleEnabled && "CONNECTED".equals(store.getPeerLifecycleState());
        int totalDevs = hasPeer ? 2 : 1;
        int onlineDevs = circleEnabled ? (hasPeer && peerOn ? 2 : 1) : 0;

        LinearLayout devCard = FlxUiKit.mobCard(ctx, p);
        LinearLayout lanHdr = new LinearLayout(ctx);
        lanHdr.setOrientation(LinearLayout.HORIZONTAL);
        lanHdr.setGravity(Gravity.CENTER_VERTICAL);
        lanHdr.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10));

        LinearLayout lhMeta = new LinearLayout(ctx);
        lhMeta.setOrientation(LinearLayout.VERTICAL);
        lhMeta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        LinearLayout titleRow = new LinearLayout(ctx);
        titleRow.setOrientation(LinearLayout.HORIZONTAL);
        titleRow.setGravity(Gravity.CENTER_VERTICAL);
        titleRow.addView(FlxUiKit.heading(ctx, p, s.t("mesh.default_lan"), 13));
        TextView cidr = FlxUiKit.tagBadge(ctx, p, activeCircle.subnetCidr, false);
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        cLp.setMarginStart(FlxUiKit.dp(ctx, 6));
        cidr.setLayoutParams(cLp);
        titleRow.addView(cidr);
        lhMeta.addView(titleRow);
        lhMeta.addView(FlxUiKit.muted(ctx, p, onlineDevs + "/" + totalDevs + " " + s.t("common.online"), 10));
        lanHdr.addView(lhMeta);
        lanHdr.addView(FlxUiKit.pillSwitch(ctx, p, circleEnabled, true, 0, v -> cb.onToggleCircleEnabled()));
        devCard.addView(lanHdr);

        String q = searchQuery == null ? "" : searchQuery.trim().toLowerCase(Locale.US);
        String selfModel = (Build.MODEL != null && !Build.MODEL.isEmpty()) ? Build.MODEL : "Android";
        String selfOs = "Android " + Build.VERSION.RELEASE;
        boolean showSelf = ("all".equals(curFilter) || ("online".equals(curFilter) && circleEnabled)
            || ("offline".equals(curFilter) && !circleEnabled))
            && (q.isEmpty() || selfModel.toLowerCase(Locale.US).contains(q) || store.getMeshVirtualIp().contains(q));

        if (showSelf) {
            devCard.addView(FlxUiKit.hairline(ctx, p, 0));
            devCard.addView(HomeTabView.buildDeviceRow(
                ctx, p, s, FlxIcons.Kind.PHONE, selfModel, selfOs,
                store.getMeshVirtualIp(), true, circleEnabled, null
            ));
        }

        if (hasPeer) {
            boolean showPeer = ("all".equals(curFilter) || ("online".equals(curFilter) && peerOn)
                || ("offline".equals(curFilter) && !peerOn))
                && (q.isEmpty() || store.getPeerName().toLowerCase(Locale.US).contains(q)
                    || store.getPeerEndpoint().contains(q));
            if (showPeer) {
                devCard.addView(FlxUiKit.hairline(ctx, p, 0));
                devCard.addView(HomeTabView.buildDeviceRow(
                    ctx, p, s, FlxIcons.Kind.LAPTOP, store.getPeerName(), store.getPeerTag(),
                    store.getPeerEndpoint(), false, peerOn, v -> cb.onTogglePeerConnected()
                ));
            }
        } else {
            devCard.addView(FlxUiKit.hairline(ctx, p, 0));
            LinearLayout emptyBox = new LinearLayout(ctx);
            emptyBox.setOrientation(LinearLayout.VERTICAL);
            emptyBox.setGravity(Gravity.CENTER_HORIZONTAL);
            emptyBox.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 16));
            emptyBox.addView(FlxUiKit.heading(ctx, p, s.t("mesh.only_self"), 13));
            TextView sub = FlxUiKit.muted(ctx, p, s.t("mesh.only_self_sub"), 11);
            sub.setGravity(Gravity.CENTER);
            LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            sLp.topMargin = FlxUiKit.dp(ctx, 4);
            sub.setLayoutParams(sLp);
            emptyBox.addView(sub);
            devCard.addView(emptyBox);
        }
        root.addView(devCard);

        // Card 2: Pair & Local Code
        LinearLayout pairCard = FlxUiKit.card(ctx, p, 14);
        pairCard.addView(FlxUiKit.heading(ctx, p, s.t("mesh.pair_card"), 14));
        EditText peerInput = FlxUiKit.inputField(ctx, p, s.t("mesh.pair_hint"), store.getPeerEndpoint());
        LinearLayout.LayoutParams p1 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        p1.topMargin = FlxUiKit.dp(ctx, 8);
        peerInput.setLayoutParams(p1);
        pairCard.addView(peerInput);

        EditText pinInput = FlxUiKit.inputField(ctx, p, s.t("mesh.pin_hint"), store.getPeerPin());
        LinearLayout.LayoutParams p2 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        p2.topMargin = FlxUiKit.dp(ctx, 8);
        p2.bottomMargin = FlxUiKit.dp(ctx, 10);
        pinInput.setLayoutParams(p2);
        pairCard.addView(pinInput);

        LinearLayout pBtns = new LinearLayout(ctx);
        pBtns.setOrientation(LinearLayout.HORIZONTAL);
        TextView probeBtn = FlxUiKit.primaryButton(ctx, p, s.t("mesh.probe_pair"), v ->
            cb.onProbeAndPair(peerInput.getText().toString().trim(), pinInput.getText().toString().trim())
        );
        LinearLayout.LayoutParams pb1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        pb1.setMarginEnd(FlxUiKit.dp(ctx, 8));
        probeBtn.setLayoutParams(pb1);
        pBtns.addView(probeBtn);

        PairingCodec.PairingSession sess = localServer != null ? localServer.getActiveSession() : null;
        TextView genBtn = FlxUiKit.secondaryButton(ctx, p,
            sess != null ? s.t("mesh.copy_pair") : s.t("mesh.generate_pair"),
            v -> { if (sess != null) cb.onCopyLocalPair(sess.uri); else cb.onGenerateLocalPair(); }
        );
        genBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        pBtns.addView(genBtn);
        pairCard.addView(pBtns);

        if (sess != null) {
            TextView codeLine = FlxUiKit.muted(ctx, p,
                "CODE " + sess.shortCode + "  PIN " + sess.pin + "  " + sess.host + ":" + sess.port, 11
            );
            codeLine.setTypeface(Typeface.MONOSPACE);
            LinearLayout.LayoutParams clLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            clLp.topMargin = FlxUiKit.dp(ctx, 8);
            codeLine.setLayoutParams(clLp);
            pairCard.addView(codeLine);
        }
        root.addView(pairCard);

        // Card 3: Direct File Transfer + History
        LinearLayout xferCard = FlxUiKit.card(ctx, p, 14);
        xferCard.addView(FlxUiKit.heading(ctx, p, s.t("mesh.transfer_card"), 14));
        LinearLayout xRow = new LinearLayout(ctx);
        xRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams xrLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        xrLp.topMargin = FlxUiKit.dp(ctx, 10);
        xRow.setLayoutParams(xrLp);

        TextView sendBtn = FlxUiKit.secondaryButton(ctx, p, s.t("mesh.send_file"), v ->
            cb.onPickFileToSend(peerInput.getText().toString().trim(), pinInput.getText().toString().trim())
        );
        LinearLayout.LayoutParams sb1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        sb1.setMarginEnd(FlxUiKit.dp(ctx, 8));
        sendBtn.setLayoutParams(sb1);
        xRow.addView(sendBtn);

        TextView recvBtn = FlxUiKit.secondaryButton(ctx, p, s.t("mesh.recv_file"), v ->
            cb.onReceiveFromPeer(peerInput.getText().toString().trim(), pinInput.getText().toString().trim())
        );
        recvBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        xRow.addView(recvBtn);
        xferCard.addView(xRow);

        List<FlxStateStore.TransferRecord> list = store.getTransfers();
        for (int i = 0; i < Math.min(list.size(), 4); i++) {
            FlxStateStore.TransferRecord r = list.get(i);
            xferCard.addView(FlxUiKit.hairline(ctx, p, 8));
            TextView line = FlxUiKit.muted(ctx, p,
                r.direction.toUpperCase(Locale.US) + "  " + r.filename + " (" + r.sizeBytes + " B)", 11
            );
            line.setTypeface(Typeface.MONOSPACE);
            xferCard.addView(line);
        }
        root.addView(xferCard);

        if (w31 != null && (w31.getStore().getCircles().size() > 1 || w31.showAdvancedCircle)) {
            root.addView(FlxWave3031Views.buildCircleCard(
                ctx, p, s, w31.getStore(), w31.showAdvancedCircle, w31.circleCallbacks()
            ));
        }
        return root;
    }
}
