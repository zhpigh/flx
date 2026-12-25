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

        boolean hasPeer = !store.getPeerName().isEmpty();
        boolean peerOn = circleEnabled && "CONNECTED".equals(store.getPeerLifecycleState());
        int totalDevs = hasPeer ? 2 : 1;
        int onlineDevs = circleEnabled ? (hasPeer && peerOn ? 2 : 1) : 0;

        String curFilter = statusFilter == null ? "all" : statusFilter;
        String filterLbl = "online".equals(curFilter) ? s.t("mesh.filter_online")
            : ("offline".equals(curFilter) ? s.t("mesh.filter_offline") : s.t("mesh.filter_all"));
        String[] stKeys = {"all", "online", "offline"};
        String[] stLabels = {s.t("mesh.filter_all"), s.t("mesh.filter_online"), s.t("mesh.filter_offline")};

        root.addView(FlxUiKit.unifiedFilterBar(
            ctx, p,
            s.t("mesh.all_devices"), anchor -> FlxSearchPopovers.showMeshCirclePopover(anchor, p, s, "all", totalDevs, k -> { }, cb::onOpenPairInputSheet),
            s.t("mesh.search_hint"), searchQuery, cb::onSearchChanged,
            filterLbl, anchor -> FlxDropdownPopup.show(anchor, p, stKeys, stLabels, curFilter, true, cb::onStatusFilterChanged)
        ));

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
            emptyBox.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));

            boolean zh = s.isZh();
            emptyBox.addView(FlxUiKit.heading(ctx, p, zh ? "\u8FDE\u63A5\u4F60\u7684\u6240\u6709\u8BBE\u5907" : "Connect all your devices", 14));
            TextView sub = FlxUiKit.muted(ctx, p,
                zh ? "\u5C06\u7535\u8111\u3001\u624B\u673A\u3001\u670D\u52A1\u5668\u4E0E\u5185\u7F51\u8BBE\u5907\u8FDE\u6210\u4E00\u5F20\u4E13\u5C5E\u79C1\u5BC6\u7F51\u7EDC\uFF0C\u968F\u65F6\u968F\u5730\u5B89\u5168\u76F4\u8FDE"
                   : "Unify your computers, phones, servers, and LAN devices into one private direct network", 12);
            LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            sLp.topMargin = FlxUiKit.dp(ctx, 5);
            sLp.bottomMargin = FlxUiKit.dp(ctx, 14);
            sub.setLayoutParams(sLp);
            emptyBox.addView(sub);

            emptyBox.addView(HomeEmptyViews.buildSymmetricPairButtons(
                ctx, p, s, cb::onOpenPairInputSheet, cb::onOpenPairGenerateSheet
            ));
            devCard.addView(emptyBox);
        }
        root.addView(devCard);
        return root;
    }
}
