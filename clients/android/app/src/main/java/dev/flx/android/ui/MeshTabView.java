// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.model.FlxStateStore;
import java.util.List;

/**
 * Sovereign Mesh & Wireless/USB File Transfer tab:
 * - Zero relay server configuration.
 * - Dual-mode pairing: join peer via `flx://pair?...` / short code / LAN-USB `host:port` + PIN,
 *   or generate local pairing info backed by embedded `MeshLocalServer`.
 * - One-tap file send (Storage Access Framework) and receive with BLAKE3 + SHA-256 verification.
 */
public final class MeshTabView {
    public interface Callbacks {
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
        FlxWave3031Controller w31,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        // Header
        LinearLayout headerBox = new LinearLayout(ctx);
        headerBox.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams hLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        hLp.bottomMargin = FlxUiKit.dp(ctx, 12);
        headerBox.setLayoutParams(hLp);
        headerBox.addView(FlxUiKit.heading(ctx, p, s.t("mesh.title"), 20));
        TextView sub = FlxUiKit.label(ctx, p, s.t("mesh.subtitle"), 13, true);
        LinearLayout.LayoutParams subLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        subLp.topMargin = FlxUiKit.dp(ctx, 4);
        sub.setLayoutParams(subLp);
        headerBox.addView(sub);
        root.addView(headerBox);

        if (w31 != null) {
            root.addView(FlxWave3031Views.buildCircleCard(
                ctx, p, s, w31.getStore(), w31.showAdvancedCircle, w31.circleCallbacks()
            ));
        }

        if (statusNote != null && !statusNote.isEmpty()) {
            LinearLayout banner = FlxUiKit.card(ctx, p, 14);
            banner.setBackground(FlxUiKit.roundedRect(ctx, p.accentSoft, p.accent, 12));
            TextView tv = FlxUiKit.label(ctx, p, statusNote, 13, false);
            tv.setTypeface(Typeface.MONOSPACE);
            banner.addView(tv);
            root.addView(banner);
        }

        // Card 1: Pair Peer Device
        LinearLayout pairCard = FlxUiKit.card(ctx, p, 18);
        pairCard.addView(FlxUiKit.heading(ctx, p, s.t("mesh.pair_card"), 16));

        EditText peerInput = FlxUiKit.inputField(ctx, p, s.t("mesh.pair_hint"), store.getPeerEndpoint());
        LinearLayout.LayoutParams p1 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        p1.topMargin = FlxUiKit.dp(ctx, 10);
        peerInput.setLayoutParams(p1);
        pairCard.addView(peerInput);

        EditText pinInput = FlxUiKit.inputField(ctx, p, s.t("mesh.pin_hint"), store.getPeerPin());
        LinearLayout.LayoutParams p2 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        p2.topMargin = FlxUiKit.dp(ctx, 8);
        p2.bottomMargin = FlxUiKit.dp(ctx, 12);
        pinInput.setLayoutParams(p2);
        pairCard.addView(pinInput);

        TextView probeBtn = FlxUiKit.primaryButton(ctx, p, s.t("mesh.probe_pair"), v ->
            cb.onProbeAndPair(peerInput.getText().toString().trim(), pinInput.getText().toString().trim())
        );
        pairCard.addView(probeBtn);

        dev.flx.android.model.FlxWave3031Models.CircleItem activeCircle =
            w31 != null ? w31.getStore().getSelectedCircle() : null;
        boolean isPersonalCircle = activeCircle == null || activeCircle.isPersonal();

        String peerName = isPersonalCircle ? store.getPeerName() : "";
        String peerTag = isPersonalCircle ? store.getPeerTag() : "";
        if (!peerName.isEmpty() || !peerTag.isEmpty()) {
            TextView pairedLine = FlxUiKit.label(
                ctx, p, "PEER  " + peerName + (peerTag.isEmpty() ? "" : ("  [" + peerTag + "]")), 12, false
            );
            pairedLine.setTypeface(Typeface.MONOSPACE);
            LinearLayout.LayoutParams plLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            plLp.topMargin = FlxUiKit.dp(ctx, 10);
            pairedLine.setLayoutParams(plLp);
            pairCard.addView(pairedLine);
        } else if (!isPersonalCircle) {
            TextView isoLine = FlxUiKit.label(
                ctx, p, "CIRCLE [" + activeCircle.circleId + "]  " + activeCircle.peerCount + " PEERS (HARD_ISOLATED)", 12, true
            );
            isoLine.setTypeface(Typeface.MONOSPACE);
            LinearLayout.LayoutParams ilLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            ilLp.topMargin = FlxUiKit.dp(ctx, 10);
            isoLine.setLayoutParams(ilLp);
            pairCard.addView(isoLine);
        }
        root.addView(pairCard);

        // Card 2: One-Tap Wireless / USB File Transfer
        LinearLayout xferCard = FlxUiKit.card(ctx, p, 18);
        xferCard.addView(FlxUiKit.heading(ctx, p, s.t("mesh.transfer_card"), 16));

        LinearLayout xferRow = new LinearLayout(ctx);
        xferRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams xrLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        xrLp.topMargin = FlxUiKit.dp(ctx, 12);
        xferRow.setLayoutParams(xrLp);

        TextView sendBtn = FlxUiKit.primaryButton(ctx, p, s.t("mesh.send_file"), v ->
            cb.onPickFileToSend(peerInput.getText().toString().trim(), pinInput.getText().toString().trim())
        );
        LinearLayout.LayoutParams sbLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        sbLp.rightMargin = FlxUiKit.dp(ctx, 8);
        sendBtn.setLayoutParams(sbLp);
        xferRow.addView(sendBtn);

        TextView recvBtn = FlxUiKit.secondaryButton(ctx, p, s.t("mesh.recv_file"), v ->
            cb.onReceiveFromPeer(peerInput.getText().toString().trim(), pinInput.getText().toString().trim())
        );
        recvBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        xferRow.addView(recvBtn);
        xferCard.addView(xferRow);
        root.addView(xferCard);

        // Card 3: Local Device Pairing Generator
        LinearLayout localCard = FlxUiKit.card(ctx, p, 18);
        localCard.addView(FlxUiKit.heading(ctx, p, s.t("mesh.local_card"), 16));

        PairingCodec.PairingSession sess = localServer != null ? localServer.getActiveSession() : null;
        if (sess != null) {
            TextView codeView = FlxUiKit.monoBadge(ctx, p, "CODE  " + sess.shortCode + "   PIN  " + sess.pin, p.accentSoft, p.accent);
            LinearLayout.LayoutParams cvLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            cvLp.topMargin = FlxUiKit.dp(ctx, 10);
            codeView.setLayoutParams(cvLp);
            localCard.addView(codeView);

            TextView epView = FlxUiKit.label(
                ctx, p, sess.host + ":" + sess.port + "  (" + sess.tokenFingerprintHex.substring(0, 12) + ")", 12, true
            );
            epView.setTypeface(Typeface.MONOSPACE);
            LinearLayout.LayoutParams evLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            evLp.topMargin = FlxUiKit.dp(ctx, 6);
            epView.setLayoutParams(evLp);
            localCard.addView(epView);
        }

        LinearLayout locBtns = new LinearLayout(ctx);
        locBtns.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams lbLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lbLp.topMargin = FlxUiKit.dp(ctx, 12);
        locBtns.setLayoutParams(lbLp);

        TextView genBtn = FlxUiKit.secondaryButton(ctx, p, s.t("mesh.generate_pair"), v -> cb.onGenerateLocalPair());
        LinearLayout.LayoutParams gLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        gLp.rightMargin = FlxUiKit.dp(ctx, 8);
        genBtn.setLayoutParams(gLp);
        locBtns.addView(genBtn);

        TextView copyBtn = FlxUiKit.secondaryButton(ctx, p, s.t("mesh.copy_pair"), v -> {
            if (sess != null) {
                cb.onCopyLocalPair(sess.uri);
            } else {
                cb.onGenerateLocalPair();
            }
        });
        copyBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        locBtns.addView(copyBtn);
        localCard.addView(locBtns);
        root.addView(localCard);

        // Card 4: Verified Transfer History
        LinearLayout histCard = FlxUiKit.card(ctx, p, 18);
        histCard.addView(FlxUiKit.heading(ctx, p, s.t("mesh.history"), 16));
        List<FlxStateStore.TransferRecord> list = store.getTransfers();
        if (list.isEmpty()) {
            TextView empty = FlxUiKit.label(ctx, p, s.t("mesh.no_transfers"), 13, true);
            LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            eLp.topMargin = FlxUiKit.dp(ctx, 8);
            empty.setLayoutParams(eLp);
            histCard.addView(empty);
        } else {
            for (int i = 0; i < Math.min(list.size(), 6); i++) {
                FlxStateStore.TransferRecord r = list.get(i);
                histCard.addView(FlxUiKit.hairline(ctx, p, 8));
                LinearLayout row = new LinearLayout(ctx);
                row.setOrientation(LinearLayout.HORIZONTAL);
                row.setGravity(Gravity.CENTER_VERTICAL);
                TextView dir = FlxUiKit.monoBadge(
                    ctx, p, r.direction.toUpperCase(),
                    r.verified ? p.statusSuccessSoft : p.bgSubtle,
                    r.verified ? p.statusSuccess : p.statusDanger
                );
                LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                dLp.rightMargin = FlxUiKit.dp(ctx, 10);
                dir.setLayoutParams(dLp);
                row.addView(dir);

                LinearLayout col = new LinearLayout(ctx);
                col.setOrientation(LinearLayout.VERTICAL);
                col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                col.addView(FlxUiKit.heading(ctx, p, r.filename + " (" + r.sizeBytes + " B)", 14));
                String shortB3 = r.blake3Hex.length() >= 16 ? r.blake3Hex.substring(0, 16) : r.blake3Hex;
                TextView digest = FlxUiKit.label(ctx, p, r.protocol + "  BLAKE3:" + shortB3, 11, true);
                digest.setTypeface(Typeface.MONOSPACE);
                col.addView(digest);
                row.addView(col);
                histCard.addView(row);
            }
        }
        root.addView(histCard);
        return root;
    }
}
