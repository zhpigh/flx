// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Typeface;
import android.os.Build;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import dev.flx.android.vpn.FlxVpnService;
import java.util.List;
import java.util.Locale;

/**
 * Pixel-faithful `flx-design.html` Mobile Home tab (`L16315-L16438`):
 * - Proxy card with mode-tinted master switch + uniform 3-line 2x2 grid (4x1 on tablet).
 * - Mesh card with `默认局域网`, 32dp corner-dot self row (NO toggle on self, tap copies IP),
 *   and compact empty-peer prompt opening Pair Bottom Sheet.
 */
public final class HomeTabView {
    public interface Callbacks {
        void onToggleVpn();
        void onOpenModePopover(View anchor);
        void onOpenScopePopover(View anchor);
        void onOpenStrategyPopover(View anchor);
        void onOpenExitPopover(View anchor);
        void onPingAll();
        void onOpenProxyTab();
        void onOpenMeshTab();
        void onToggleCircleEnabled();
        void onTogglePeerConnected();
        void onOpenPairSheet();
    }

    public static View build(
        Context ctx, FlxPalette p, FlxStrings s, FlxStateStore store, FlxRulesAuditStore rulesStore,
        List<CircleItem> circles, boolean circleEnabled, FlxTrafficMeter trafficMeter, Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        boolean connected = FlxVpnService.isTunnelActive();
        String mode = store.getRoutingMode();
        boolean autoSelect = store.isAutoSelectExit();
        FlxNode active = store.getSelectedNode();
        List<FlxNode> allNodes = store.getNodes();
        int ruleCount = rulesStore != null ? rulesStore.getRules().size() : 4;

        // Section 1 Header: Proxy + Test All + Nodes & Rules
        LinearLayout proxyHdr = sectionHeader(ctx, p, s.t("home.proxy_sec"));
        proxyHdr.addView(FlxUiKit.ghostAction(ctx, p, s.t("home.ping"), v -> cb.onPingAll()));
        proxyHdr.addView(chevronLink(ctx, p, s.t("home.nodes_rules"), v -> cb.onOpenProxyTab()));
        root.addView(proxyHdr);

        // Proxy Card
        LinearLayout proxyCard = FlxUiKit.mobCard(ctx, p);
        LinearLayout masterRow = new LinearLayout(ctx);
        masterRow.setOrientation(LinearLayout.HORIZONTAL);
        masterRow.setGravity(Gravity.CENTER_VERTICAL);
        masterRow.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 14));

        LinearLayout masterMeta = new LinearLayout(ctx);
        masterMeta.setOrientation(LinearLayout.VERTICAL);
        masterMeta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        TextView hdrTv = FlxUiKit.heading(ctx, p, connected ? s.t("home.proxy_on") : s.t("home.proxy_off"), 14);
        hdrTv.setSingleLine(true);
        hdrTv.setEllipsize(TextUtils.TruncateAt.END);
        masterMeta.addView(hdrTv);

        // Fixed 2nd line (0px height delta between ON & OFF): live speed when ON, direct-traffic copy when OFF
        TextView line2 = new TextView(ctx);
        line2.setTextColor(p.textMuted);
        line2.setSingleLine(true);
        line2.setEllipsize(TextUtils.TruncateAt.END);
        line2.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, FlxUiKit.dp(ctx, 18));
        dLp.topMargin = FlxUiKit.dp(ctx, 3);
        line2.setLayoutParams(dLp);
        if (connected) {
            line2.setText(trafficMeter != null ? trafficMeter.currentLabel() : FlxTrafficMeter.formatPair(0, 0));
            line2.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f);
            line2.setTypeface(Typeface.MONOSPACE);
            line2.setFontFeatureSettings("tnum");
            line2.setContentDescription("flx_home_live_speed");
            if (trafficMeter != null) trafficMeter.bindView(line2, true);
        } else {
            line2.setText(s.t("home.proxy_off_desc"));
            line2.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f);
            if (trafficMeter != null) trafficMeter.bindView(null, false);
        }
        masterMeta.addView(line2);
        masterRow.addView(masterMeta);

        View sw = FlxUiKit.pillSwitch(ctx, p, connected, false, p.statusSuccess, v -> cb.onToggleVpn());
        ((LinearLayout.LayoutParams) sw.getLayoutParams()).setMarginStart(FlxUiKit.dp(ctx, 10));
        masterRow.addView(sw);
        proxyCard.addView(masterRow);
        proxyCard.addView(FlxUiKit.hairline(ctx, p, 0));

        // 4-cell Uniform 3-Line Grid (3 modes: rule | global | direct; 4 strategies)
        String rgName = ProxyRulesView.resolveRuleGroupDisplay(s, store.getRuleGroupId());
        String modeVal = "global".equals(mode) ? s.t("home.mode_global")
            : ("direct".equals(mode) ? s.t("home.mode_direct") : (s.t("home.mode_rule") + " \u00B7 " + rgName));
        String modeSub = "global".equals(mode) ? s.t("home.mode_global_desc")
            : ("direct".equals(mode) ? s.t("home.mode_direct_desc") : (ruleCount + s.t("home.rules_suffix")));

        String scopeId = store.getExitScope();
        String scopeVal = s.t("home.all_nodes");
        if (scopeId.startsWith("sub:")) {
            String gn = scopeId.substring(4);
            scopeVal = "Default".equals(gn) ? s.t("nodes.default_sub") : gn;
        } else if (scopeId.startsWith("country:") || scopeId.startsWith("proto:")) {
            scopeVal = scopeId.substring(scopeId.indexOf(':') + 1);
        } else if (scopeId.startsWith("node:") && active != null) {
            scopeVal = active.name;
        }
        String scopeSub = s.t("home.nodes_prefix") + allNodes.size() + s.t("home.nodes_suffix");

        String strat = store.getExitStrategy();
        boolean isSingleNode = !autoSelect || "manual".equals(strat);
        String stratVal = isSingleNode ? s.t("home.strat_manual")
            : ("order".equals(strat) ? s.t("home.strat_order")
                : ("random".equals(strat) ? s.t("home.strat_random") : s.t("home.strat_fastest")));
        String stratSub = isSingleNode ? s.t("home.strat_manual_desc")
            : ("order".equals(strat) ? s.t("home.strat_order_desc")
                : ("random".equals(strat) ? s.t("home.strat_random_desc") : s.t("home.strat_fastest_desc")));

        String exitVal = (connected && active != null) ? (active.iso + " " + active.name) : s.t("home.off_short");
        String exitSub = (connected && active != null)
            ? (FlxFfiBridge.formatLatencyMs(active.rttMs) + " \u00B7 " + active.protocol.toUpperCase(Locale.US))
            : s.t("home.enable_to_route");

        boolean isTablet = ctx.getResources().getConfiguration().smallestScreenWidthDp >= 600;
        View c1 = buildGridCell(ctx, p, s.t("home.cell_mode"), modeVal, modeSub, true, connected ? 1f : 0.80f, "flx_home_mode", cb::onOpenModePopover);
        View c2 = buildGridCell(ctx, p, s.t("home.cell_scope"), scopeVal, scopeSub, true, connected ? 1f : 0.80f, "flx_home_scope", cb::onOpenScopePopover);
        View c3 = buildGridCell(ctx, p, s.t("home.cell_strategy"), stratVal, stratSub, true, connected ? 1f : 0.80f, "flx_home_strat", cb::onOpenStrategyPopover);
        View c4 = buildGridCell(ctx, p, s.t("home.cell_exit"), exitVal, exitSub, false, connected ? 1f : 0.54f, "flx_home_exit", cb::onOpenExitPopover);

        if (isTablet) {
            LinearLayout r = new LinearLayout(ctx);
            r.setOrientation(LinearLayout.HORIZONTAL);
            r.addView(c1); r.addView(FlxUiKit.vHairline(ctx, p));
            r.addView(c2); r.addView(FlxUiKit.vHairline(ctx, p));
            r.addView(c3); r.addView(FlxUiKit.vHairline(ctx, p));
            r.addView(c4);
            proxyCard.addView(r);
        } else {
            LinearLayout r1 = new LinearLayout(ctx);
            r1.setOrientation(LinearLayout.HORIZONTAL);
            r1.addView(c1); r1.addView(FlxUiKit.vHairline(ctx, p)); r1.addView(c2);
            proxyCard.addView(r1);
            proxyCard.addView(FlxUiKit.hairline(ctx, p, 0));
            LinearLayout r2 = new LinearLayout(ctx);
            r2.setOrientation(LinearLayout.HORIZONTAL);
            r2.addView(c3); r2.addView(FlxUiKit.vHairline(ctx, p)); r2.addView(c4);
            proxyCard.addView(r2);
        }
        root.addView(proxyCard);

        // Section 2 Header: Mesh + count + Manage Mesh >
        boolean hasPeer = !store.getPeerName().isEmpty();
        boolean peerOn = circleEnabled && "CONNECTED".equals(store.getPeerLifecycleState());
        int totalDevs = hasPeer ? 2 : 1;
        int onlineDevs = circleEnabled ? (peerOn && hasPeer ? 2 : 1) : 0;
        LinearLayout meshHdr = sectionHeader(ctx, p, s.t("home.mesh_sec"));
        TextView meshCnt = FlxUiKit.muted(ctx, p, onlineDevs + "/" + totalDevs + " " + s.t("common.online"), 11);
        meshCnt.setTypeface(Typeface.MONOSPACE);
        meshCnt.setPadding(0, 0, FlxUiKit.dp(ctx, 6), 0);
        meshHdr.addView(meshCnt);
        meshHdr.addView(chevronLink(ctx, p, s.t("home.manage_mesh"), v -> cb.onOpenMeshTab()));
        root.addView(meshHdr);

        // Mesh Card
        LinearLayout meshCard = FlxUiKit.mobCard(ctx, p);
        CircleItem primaryCircle = (circles != null && !circles.isEmpty()) ? circles.get(0) : CircleItem.createDefaultPersonal();

        LinearLayout lanHdr = new LinearLayout(ctx);
        lanHdr.setOrientation(LinearLayout.HORIZONTAL);
        lanHdr.setGravity(Gravity.CENTER_VERTICAL);
        lanHdr.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10));
        lanHdr.setOnClickListener(v -> cb.onOpenMeshTab());

        TextView lanTitle = FlxUiKit.heading(ctx, p, s.t("mesh.default_lan"), 13);
        lanTitle.setAlpha(circleEnabled ? 1f : 0.58f);
        lanHdr.addView(lanTitle);
        TextView cidrTv = FlxUiKit.muted(ctx, p, "  " + primaryCircle.subnetCidr, 11);
        cidrTv.setTypeface(Typeface.MONOSPACE);
        cidrTv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        lanHdr.addView(cidrTv);

        TextView lanStat = FlxUiKit.muted(ctx, p, circleEnabled ? (onlineDevs + "/" + totalDevs) : s.t("common.disabled"), 11);
        lanStat.setTypeface(Typeface.MONOSPACE);
        lanStat.setPadding(0, 0, FlxUiKit.dp(ctx, 8), 0);
        lanHdr.addView(lanStat);
        lanHdr.addView(FlxUiKit.pillSwitch(ctx, p, circleEnabled, true, 0, v -> cb.onToggleCircleEnabled()));
        meshCard.addView(lanHdr);

        // Self Device Row (NO toggle on self!)
        meshCard.addView(FlxUiKit.hairline(ctx, p, 0));
        String selfModel = (Build.MODEL != null && !Build.MODEL.isEmpty()) ? Build.MODEL : "Android";
        String selfOs = "Android " + Build.VERSION.RELEASE;
        meshCard.addView(buildDeviceRow(
            ctx, p, s, FlxIcons.Kind.PHONE, selfModel, selfOs,
            store.getMeshVirtualIp(), null, true, circleEnabled, null
        ));

        // Paired Peer Row (if any) or compact Pair CTA
        if (hasPeer) {
            meshCard.addView(FlxUiKit.hairline(ctx, p, 0));
            meshCard.addView(buildDeviceRow(
                ctx, p, s, FlxIcons.Kind.LAPTOP, store.getPeerName(), store.getPeerTag(),
                store.getPeerEndpoint(), null, false, peerOn, v -> cb.onTogglePeerConnected()
            ));
        } else {
            meshCard.addView(FlxUiKit.hairline(ctx, p, 0));
            LinearLayout pairRow = new LinearLayout(ctx);
            pairRow.setOrientation(LinearLayout.HORIZONTAL);
            pairRow.setGravity(Gravity.CENTER_VERTICAL);
            pairRow.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 10));
            pairRow.setOnClickListener(v -> cb.onOpenPairSheet());

            LinearLayout pt = new LinearLayout(ctx);
            pt.setOrientation(LinearLayout.VERTICAL);
            pt.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            pt.addView(FlxUiKit.label(ctx, p, s.t("mesh.only_self"), 13, false));
            pt.addView(FlxUiKit.muted(ctx, p, s.t("mesh.only_self_sub"), 11));
            pairRow.addView(pt);
            TextView pBtn = FlxUiKit.secondaryButton(ctx, p, s.t("mesh.pair"), v -> cb.onOpenPairSheet());
            pBtn.setMinHeight(FlxUiKit.dp(ctx, 28));
            pBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            pBtn.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 4));
            pairRow.addView(pBtn);
            meshCard.addView(pairRow);
        }
        root.addView(meshCard);
        return root;
    }

    public static LinearLayout sectionHeader(Context ctx, FlxPalette p, String title) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 6));
        TextView tv = FlxUiKit.label(ctx, p, title, 12, true);
        tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(tv);
        return row;
    }

    private static View chevronLink(Context ctx, FlxPalette p, String label, View.OnClickListener onClick) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 4));
        row.setBackground(FlxUiKit.pressableRect(ctx, android.graphics.Color.TRANSPARENT, 0, 6, !p.isLightSurface, false));
        row.setOnClickListener(onClick);
        row.addView(FlxUiKit.label(ctx, p, label, 12, true));
        ImageView ch = new ImageView(ctx);
        int sz = FlxUiKit.dp(ctx, 12);
        ch.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, sz));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(sz, sz);
        lp.setMarginStart(FlxUiKit.dp(ctx, 2));
        ch.setLayoutParams(lp);
        row.addView(ch);
        return row;
    }

    private static View buildGridCell(
        Context ctx, FlxPalette p, String l1, String l2, String l3,
        boolean showCaret, float alpha, String debugId, View.OnClickListener onClick
    ) {
        LinearLayout cell = new LinearLayout(ctx);
        cell.setOrientation(LinearLayout.VERTICAL);
        cell.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        cell.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        cell.setAlpha(alpha);
        cell.setContentDescription(debugId);
        cell.setBackground(FlxUiKit.pressableRect(ctx, android.graphics.Color.TRANSPARENT, 0, 0, !p.isLightSurface, false));
        cell.setOnClickListener(onClick);

        TextView t1 = FlxUiKit.muted(ctx, p, l1, 10);
        t1.setSingleLine(true);
        cell.addView(t1);

        LinearLayout vRow = new LinearLayout(ctx);
        vRow.setOrientation(LinearLayout.HORIZONTAL);
        vRow.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams vLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        vLp.topMargin = FlxUiKit.dp(ctx, 3); vLp.bottomMargin = FlxUiKit.dp(ctx, 3);
        vRow.setLayoutParams(vLp);

        TextView t2 = FlxUiKit.heading(ctx, p, l2, 13);
        t2.setSingleLine(true);
        t2.setEllipsize(TextUtils.TruncateAt.END);
        t2.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        vRow.addView(t2);
        if (showCaret) {
            ImageView caret = new ImageView(ctx);
            caret.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, FlxUiKit.dp(ctx, 11)));
            if (cell.getLayoutDirection() == View.LAYOUT_DIRECTION_RTL) caret.setRotation(180f);
            caret.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 11)));
            vRow.addView(caret);
            cell.setTag(caret);
        }
        cell.addView(vRow);

        TextView t3 = FlxUiKit.muted(ctx, p, l3, 10);
        t3.setTypeface(Typeface.MONOSPACE);
        t3.setSingleLine(true);
        t3.setEllipsize(TextUtils.TruncateAt.END);
        cell.addView(t3);
        return cell;
    }

    public static View buildDeviceRow(
        Context ctx, FlxPalette p, FlxStrings s, FlxIcons.Kind icon,
        String name, String metaTag, String ipAddr, String circlePrefix,
        boolean isSelf, boolean online, View.OnClickListener onTogglePeer
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 11));
        if (ipAddr != null && !ipAddr.isEmpty()) {
            row.setBackground(FlxUiKit.pressableRect(ctx, android.graphics.Color.TRANSPARENT, 0, 0, !p.isLightSurface, false));
            row.setOnClickListener(v -> {
                ClipboardManager cm = (ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
                if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-ip", ipAddr));
                Toast.makeText(ctx, s.t("mesh.copied_ip") + ipAddr, Toast.LENGTH_SHORT).show();
            });
        }

        int dotCol = online ? p.statusSuccess : p.textMuted;
        View tile = FlxUiKit.deviceIconTile(ctx, p, icon, online, dotCol);
        ((LinearLayout.LayoutParams) tile.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 10));
        row.addView(tile);

        LinearLayout info = new LinearLayout(ctx);
        info.setOrientation(LinearLayout.VERTICAL);
        info.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        info.setAlpha(online ? 1f : 0.55f);

        LinearLayout nameLine = new LinearLayout(ctx);
        nameLine.setOrientation(LinearLayout.HORIZONTAL);
        nameLine.setGravity(Gravity.CENTER_VERTICAL);
        TextView nm = FlxUiKit.heading(ctx, p, name, 13);
        nm.setSingleLine(true);
        nm.setEllipsize(TextUtils.TruncateAt.END);
        nameLine.addView(nm);

        if (metaTag != null && !metaTag.isEmpty()) {
            TextView os = FlxUiKit.muted(ctx, p, "  " + metaTag, 10);
            os.setTypeface(Typeface.MONOSPACE);
            nameLine.addView(os);
        }
        if (isSelf) {
            TextView selfBadge = FlxUiKit.tagBadge(ctx, p, s.t("common.self"), false);
            LinearLayout.LayoutParams sbLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
            sbLp.setMarginStart(FlxUiKit.dp(ctx, 6));
            selfBadge.setLayoutParams(sbLp);
            nameLine.addView(selfBadge);
        }
        info.addView(nameLine);

        String subLine = (circlePrefix != null && !circlePrefix.isEmpty())
            ? (circlePrefix + " \u00B7 " + ipAddr) : ipAddr;
        TextView ipTv = FlxUiKit.muted(ctx, p, subLine, 11);
        ipTv.setTypeface(Typeface.MONOSPACE);
        ipTv.setSingleLine(true);
        ipTv.setEllipsize(TextUtils.TruncateAt.END);
        info.addView(ipTv);
        row.addView(info);

        if (isSelf) {
            TextView st = new TextView(ctx);
            st.setText(online ? s.t("common.online") : s.t("common.disabled"));
            st.setTextColor(online ? p.statusSuccess : p.textMuted);
            st.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
            st.setTypeface(Typeface.MONOSPACE);
            row.addView(st);
        } else {
            row.addView(FlxUiKit.pillSwitch(ctx, p, online, true, 0, onTogglePeer));
        }
        return row;
    }
}
