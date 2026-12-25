// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.os.Build;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxStateStore;
import java.util.Locale;

/**
 * Pixel-faithful `flx-design.html` Mobile Mesh (`组网`):
 * - Unified search/filter bar (`全部设备 v | 搜索设备或 IP... | 全部 v`).
 * - Single clean device list card: header (`全部设备` + summary count), self row, paired peer row,
 *   and empty-peer CTA (`扫码配对` [primary -> `FlxQrScannerActivity`] + `输入配对码` [secondary -> `FlxPairSheets`]).
 */
public final class MeshTabView {
    public interface Callbacks {
        void onSearchChanged(String query);
        void onStatusFilterChanged(String filter);
        void onToggleCircleEnabled();
        void onTogglePeerConnected();
        void onOpenPairGenerateSheet();
        void onOpenPairInputSheet();
        void onScanQrPair();
        void onPickQrImage();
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
        String filterLbl = "online".equals(curFilter) ? s.t("mesh.filter_online")
            : ("offline".equals(curFilter) ? s.t("mesh.filter_offline") : s.t("mesh.filter_all"));
        String[] devKeys = {"all", "default"};
        String[] devLabels = {s.t("mesh.all_devices"), s.t("mesh.default_lan")};
        String[] stKeys = {"all", "online", "offline"};
        String[] stLabels = {s.t("mesh.filter_all"), s.t("mesh.filter_online"), s.t("mesh.filter_offline")};

        root.addView(FlxUiKit.unifiedFilterBar(
            ctx, p,
            s.t("mesh.all_devices"), anchor -> FlxDropdownPopup.show(anchor, p, devKeys, devLabels, "all", false, k -> { }),
            s.t("mesh.search_hint"), searchQuery, cb::onSearchChanged,
            filterLbl, anchor -> FlxDropdownPopup.show(anchor, p, stKeys, stLabels, curFilter, true, cb::onStatusFilterChanged)
        ));

        boolean hasPeer = !store.getPeerName().isEmpty();
        boolean peerOn = circleEnabled && "CONNECTED".equals(store.getPeerLifecycleState());
        int totalDevs = hasPeer ? 2 : 1;
        int onlineDevs = circleEnabled ? (hasPeer && peerOn ? 2 : 1) : 0;

        LinearLayout devCard = FlxUiKit.mobCard(ctx, p);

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

            TextView scanPairBtn = FlxUiKit.primaryButton(ctx, p, s.t("mesh.pair_new"), v -> cb.onScanQrPair());
            LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            b1.setMarginEnd(FlxUiKit.dp(ctx, 8));
            scanPairBtn.setLayoutParams(b1);
            btnRow.addView(scanPairBtn);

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
}
