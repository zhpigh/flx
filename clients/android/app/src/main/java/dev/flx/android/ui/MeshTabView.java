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
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import java.util.List;
import java.util.Locale;

/**
 * Pixel-faithful `flx-design.html` Mobile Mesh (`组网`) with multi-LAN filter & Device Edit (`AND-04`, `AND-15`):
 */
public final class MeshTabView {
    public interface Callbacks {
        void onSearchChanged(String query);
        void onStatusFilterChanged(String filter);
        void onSelectCircleFilter(String circleId);
        void onOpenCircleSheet(CircleItem editing);
        void onEditDevice(boolean isSelf, boolean preEnableSubnet);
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
        V1RuntimeState v1State,
        List<CircleItem> circles,
        String activeCircleFilter,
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
        int circleCount = (circles == null || circles.isEmpty()) ? 1 : circles.size();

        String curCircle = (activeCircleFilter == null || activeCircleFilter.isEmpty()) ? "all" : activeCircleFilter;
        String circleLbl = s.t("mesh.all_devices");
        if (!"all".equals(curCircle) && circles != null) {
            for (CircleItem c : circles) {
                if (c.circleId.equals(curCircle)) { circleLbl = dev.flx.android.model.FlxWave3031Models.PERSONAL_CIRCLE_ID.equals(c.circleId) ? s.t("mesh.default_lan") : c.displayName; break; }
            }
        }

        String curFilter = statusFilter == null ? "all" : statusFilter;
        String filterLbl = "online".equals(curFilter) ? s.t("mesh.filter_online")
            : ("offline".equals(curFilter) ? s.t("mesh.filter_offline") : s.t("mesh.filter_all"));
        String[] stKeys = {"all", "online", "offline"};
        String[] stLabels = {s.t("mesh.filter_all"), s.t("mesh.filter_online"), s.t("mesh.filter_offline")};

        root.addView(FlxUiKit.unifiedFilterBar(
            ctx, p,
            circleLbl, anchor -> FlxSearchPopovers.showMeshCirclePopover(
                anchor, p, s, circles, curCircle, totalDevs, cb::onSelectCircleFilter, cb::onOpenCircleSheet
            ),
            s.t("mesh.search_hint"), searchQuery, cb::onSearchChanged,
            filterLbl, anchor -> FlxDropdownPopup.show(anchor, p, stKeys, stLabels, curFilter, true, cb::onStatusFilterChanged)
        ));

        LinearLayout devCard = FlxUiKit.mobCard(ctx, p);

        LinearLayout hdr = new LinearLayout(ctx);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPaddingRelative(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10));
        TextView hdrTitle = FlxUiKit.heading(ctx, p, circleLbl, 13);
        hdrTitle.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(hdrTitle);
        String summary = String.format(Locale.US, s.t("mesh.summary_fmt"), totalDevs, onlineDevs, circleCount);
        hdr.addView(FlxUiKit.muted(ctx, p, summary, 11));
        devCard.addView(hdr);

        String q = searchQuery == null ? "" : searchQuery.trim().toLowerCase(Locale.US);
        String selfModel = (v1State != null && v1State.selfDeviceName != null && !v1State.selfDeviceName.isEmpty())
            ? v1State.selfDeviceName
            : ((Build.MODEL != null && !Build.MODEL.isEmpty()) ? Build.MODEL : "Android");
        String selfOs = "Android " + Build.VERSION.RELEASE;
        boolean showSelf = ("all".equals(curFilter) || ("online".equals(curFilter) && circleEnabled)
            || ("offline".equals(curFilter) && !circleEnabled))
            && (q.isEmpty() || selfModel.toLowerCase(Locale.US).contains(q) || store.getMeshVirtualIp().contains(q));

        if (showSelf) {
            devCard.addView(FlxUiKit.hairline(ctx, p, 0));
            devCard.addView(HomeTabView.buildDeviceRow(
                ctx, p, s, FlxIcons.Kind.PHONE, selfModel, selfOs,
                store.getMeshVirtualIp(), s.t("mesh.default_lan"), true, circleEnabled, null,
                v -> cb.onEditDevice(true, false)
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
                    store.getPeerEndpoint(), s.t("mesh.default_lan"), false, peerOn, v -> cb.onTogglePeerConnected(),
                    v -> cb.onEditDevice(false, false)
                ));
            }
        } else {
            devCard.addView(FlxUiKit.hairline(ctx, p, 0));
            LinearLayout emptyBox = new LinearLayout(ctx);
            emptyBox.setOrientation(LinearLayout.VERTICAL);
            emptyBox.setPaddingRelative(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));

            emptyBox.addView(FlxUiKit.heading(ctx, p, s.t("mesh.only_self"), 14));
            TextView sub = FlxUiKit.muted(ctx, p, s.t("mesh.only_self_sub"), 12);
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
