// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.os.Build;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.model.FlxStateStore;
import java.util.Locale;

/**
 * Pixel-faithful `flx-design.html` Mobile Mesh (`组网`, `L16518-L16680`):
 * - Unified search/filter bar (`全部设备 v | 搜索设备名称或 IP... | 全部 v`).
 * - Single clean device list card: header (`全部设备` + summary count), self row (`PDYM20 · 本机`,
 *   32dp tile, tap copies IP, NO switch on self), paired peer row if present, and compact
 *   empty-peer CTA inside the card (`配对新设备` [primary] + `输入配对码` [secondary]).
 * - Pairing UI lives cleanly in bottom sheets (ZERO inline 127.0.0.1:18443 forms / file-transfer clutter).
 */
public final class MeshTabView {
    public interface Callbacks {
        void onSearchChanged(String query);
        void onStatusFilterChanged(String filter);
        void onToggleCircleEnabled();
        void onTogglePeerConnected();
        void onOpenPairGenerateSheet();
        void onOpenPairInputSheet();
        void onProbeAndPair(String input, String pin);
        void onGenerateLocalPair();
        void onCopyLocalPair(String text);
    }

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        String searchQuery,
        String statusFilter,
        boolean circleEnabled,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        String curFilter = statusFilter == null ? "all" : statusFilter;
        String nextFilter = "all".equals(curFilter) ? "online" : ("online".equals(curFilter) ? "offline" : "all");
        String filterLbl = "online".equals(curFilter) ? s.t("mesh.filter_online")
            : ("offline".equals(curFilter) ? s.t("mesh.filter_offline") : s.t("mesh.filter_all"));

        root.addView(FlxUiKit.unifiedFilterBar(
            ctx, p,
            s.t("mesh.all_devices"), null,
            s.t("mesh.search_hint"), searchQuery, cb::onSearchChanged,
            filterLbl, v -> cb.onStatusFilterChanged(nextFilter)
        ));

        boolean hasPeer = !store.getPeerName().isEmpty();
        boolean peerOn = circleEnabled && "CONNECTED".equals(store.getPeerLifecycleState());
        int totalDevs = hasPeer ? 2 : 1;
        int onlineDevs = circleEnabled ? (hasPeer && peerOn ? 2 : 1) : 0;

        // Single clean Device List Card
        LinearLayout devCard = FlxUiKit.mobCard(ctx, p);

        // Card header row
        LinearLayout hdr = new LinearLayout(ctx);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10));
        TextView hdrTitle = FlxUiKit.heading(ctx, p, s.t("mesh.all_devices"), 13);
        hdrTitle.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(hdrTitle);
        String summary = String.format(Locale.US, s.t("mesh.summary_fmt"), totalDevs, onlineDevs, 1);
        hdr.addView(FlxUiKit.muted(ctx, p, summary, 11));
        devCard.addView(hdr);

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
                store.getMeshVirtualIp(), s.t("mesh.default_lan"), true, circleEnabled, null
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
                    store.getPeerEndpoint(), s.t("mesh.default_lan"), false, peerOn, v -> cb.onTogglePeerConnected()
                ));
            }
        } else {
            devCard.addView(FlxUiKit.hairline(ctx, p, 0));
            LinearLayout emptyBox = new LinearLayout(ctx);
            emptyBox.setOrientation(LinearLayout.VERTICAL);
            emptyBox.setGravity(Gravity.CENTER_HORIZONTAL);
            emptyBox.setPadding(FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 18), FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 18));

            emptyBox.addView(FlxUiKit.heading(ctx, p, s.t("mesh.only_self"), 13));
            TextView sub = FlxUiKit.muted(ctx, p, s.t("mesh.only_self_sub"), 12);
            sub.setGravity(Gravity.CENTER);
            LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            sLp.topMargin = FlxUiKit.dp(ctx, 4);
            sLp.bottomMargin = FlxUiKit.dp(ctx, 14);
            sub.setLayoutParams(sLp);
            emptyBox.addView(sub);

            LinearLayout btnRow = new LinearLayout(ctx);
            btnRow.setOrientation(LinearLayout.HORIZONTAL);
            btnRow.setGravity(Gravity.CENTER);
            btnRow.setLayoutParams(new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ));

            TextView pairBtn = FlxUiKit.primaryButton(ctx, p, s.t("mesh.pair_new"), v -> cb.onOpenPairGenerateSheet());
            pairBtn.setSingleLine(true);
            pairBtn.setEllipsize(TextUtils.TruncateAt.END);
            LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            b1.setMarginEnd(FlxUiKit.dp(ctx, 8));
            pairBtn.setLayoutParams(b1);
            btnRow.addView(pairBtn);

            TextView codeBtn = FlxUiKit.secondaryButton(ctx, p, s.t("mesh.enter_code"), v -> cb.onOpenPairInputSheet());
            codeBtn.setSingleLine(true);
            codeBtn.setEllipsize(TextUtils.TruncateAt.END);
            codeBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            btnRow.addView(codeBtn);
            emptyBox.addView(btnRow);
            devCard.addView(emptyBox);
        }
        root.addView(devCard);
        return root;
    }

    public static View buildPairGenerateSheet(
        Context ctx, FlxPalette p, FlxStrings s, MeshLocalServer localServer, Callbacks cb, Runnable dismiss
    ) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        PairingCodec.PairingSession sess = localServer != null ? localServer.getActiveSession() : null;
        if (sess != null) {
            LinearLayout infoCard = FlxUiKit.card(ctx, p, 14);
            TextView code = FlxUiKit.heading(ctx, p, sess.shortCode, 20);
            code.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
            code.setGravity(Gravity.CENTER);
            infoCard.addView(code);
            TextView meta = FlxUiKit.muted(ctx, p, "PIN " + sess.pin + "  \u00B7  " + sess.host + ":" + sess.port, 11);
            meta.setTypeface(Typeface.MONOSPACE);
            meta.setGravity(Gravity.CENTER);
            infoCard.addView(meta);
            box.addView(infoCard);

            box.addView(FlxUiKit.primaryButton(ctx, p, s.t("mesh.copy_pair"), v -> {
                cb.onCopyLocalPair(sess.uri);
                dismiss.run();
            }));
        } else {
            box.addView(FlxUiKit.muted(ctx, p, s.t("mesh.only_self_sub"), 12));
            TextView gen = FlxUiKit.primaryButton(ctx, p, s.t("mesh.generate_pair"), v -> {
                cb.onGenerateLocalPair();
                dismiss.run();
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            lp.topMargin = FlxUiKit.dp(ctx, 12);
            gen.setLayoutParams(lp);
            box.addView(gen);
        }
        return box;
    }

    public static View buildPairInputSheet(
        Context ctx, FlxPalette p, FlxStrings s, Callbacks cb, Runnable dismiss
    ) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        EditText peerIn = FlxUiKit.inputField(ctx, p, s.t("mesh.pair_hint"), "");
        LinearLayout.LayoutParams p1 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        p1.bottomMargin = FlxUiKit.dp(ctx, 8);
        peerIn.setLayoutParams(p1);
        box.addView(peerIn);

        EditText pinIn = FlxUiKit.inputField(ctx, p, s.t("mesh.pin_hint"), "");
        LinearLayout.LayoutParams p2 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        p2.bottomMargin = FlxUiKit.dp(ctx, 12);
        pinIn.setLayoutParams(p2);
        box.addView(pinIn);

        box.addView(FlxUiKit.primaryButton(ctx, p, s.t("mesh.probe_pair"), v -> {
            String ep = peerIn.getText().toString().trim();
            if (!ep.isEmpty()) {
                cb.onProbeAndPair(ep, pinIn.getText().toString().trim());
                dismiss.run();
            }
        }));
        return box;
    }
}
