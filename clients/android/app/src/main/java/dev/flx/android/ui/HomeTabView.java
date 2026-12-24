// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models;
import dev.flx.android.model.FlxWave3031Models.ActiveExitSummary;
import dev.flx.android.vpn.FlxVpnService;
import java.util.List;

/**
 * Home tab: top global VPN toggle with VpnService authorization guidance,
 * `Rule | Global` 2-state segmented capsule, and active exit status.
 */
public final class HomeTabView {
    public interface Callbacks {
        void onToggleVpn();
        void onSelectMode(String mode);
        void onPingActiveNode();
        void onOpenNodesTab();
    }

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        ActiveExitSummary activeExits,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        boolean connected = FlxVpnService.isTunnelActive();
        String mode = store.getRoutingMode();
        FlxNode active = store.getSelectedNode();

        // Hero Connection Card
        LinearLayout hero = FlxUiKit.card(ctx, p, 22);

        LinearLayout statusRow = new LinearLayout(ctx);
        statusRow.setOrientation(LinearLayout.HORIZONTAL);
        statusRow.setGravity(Gravity.CENTER_VERTICAL);

        View dot = new View(ctx);
        dot.setBackground(FlxUiKit.roundedRect(ctx, connected ? p.statusSuccess : p.textSecondary, 0, 6));
        LinearLayout.LayoutParams dotLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 10));
        dotLp.rightMargin = FlxUiKit.dp(ctx, 10);
        dot.setLayoutParams(dotLp);
        statusRow.addView(dot);

        TextView statusTitle = FlxUiKit.heading(ctx, p, connected ? s.t("home.connected") : s.t("home.disconnected"), 24);
        LinearLayout.LayoutParams stLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        statusTitle.setLayoutParams(stLp);
        statusRow.addView(statusTitle);

        TextView modePill = FlxUiKit.monoBadge(
            ctx, p,
            "global".equals(mode) ? s.t("home.mode_global") : s.t("home.mode_rule"),
            connected ? p.statusSuccessSoft : p.bgSubtle,
            connected ? p.statusSuccess : p.textSecondary
        );
        statusRow.addView(modePill);
        hero.addView(statusRow);

        TextView subtitle = FlxUiKit.label(
            ctx, p,
            connected
                ? ("198.18.0.1/15  MTU 1400  " + (active != null ? active.protocol.toUpperCase() : "TUN"))
                : s.t("home.vpn_hint"),
            13, true
        );
        LinearLayout.LayoutParams subLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        subLp.topMargin = FlxUiKit.dp(ctx, 8);
        subLp.bottomMargin = FlxUiKit.dp(ctx, 18);
        subtitle.setLayoutParams(subLp);
        hero.addView(subtitle);

        // Primary Strategy B Monochrome Toggle Button
        LinearLayout cta = new LinearLayout(ctx);
        cta.setOrientation(LinearLayout.HORIZONTAL);
        cta.setGravity(Gravity.CENTER);
        cta.setMinimumHeight(FlxUiKit.dp(ctx, 56));
        cta.setBackground(FlxUiKit.roundedRect(
            ctx,
            connected ? p.bgRaised : p.accent,
            connected ? p.borderHairline : 0,
            14
        ));
        cta.setPadding(FlxUiKit.dp(ctx, 18), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 18), FlxUiKit.dp(ctx, 14));
        cta.setOnClickListener(v -> cb.onToggleVpn());

        ImageView powerIcon = new ImageView(ctx);
        int iconTint = connected ? p.textPrimary : p.accentContrast;
        powerIcon.setImageDrawable(FlxIcons.create(FlxIcons.Kind.POWER, iconTint, FlxUiKit.dp(ctx, 20)));
        LinearLayout.LayoutParams iconLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 20), FlxUiKit.dp(ctx, 20));
        iconLp.rightMargin = FlxUiKit.dp(ctx, 10);
        powerIcon.setLayoutParams(iconLp);
        cta.addView(powerIcon);

        TextView ctaLabel = new TextView(ctx);
        ctaLabel.setText(connected ? s.t("home.disconnect") : s.t("home.connect"));
        ctaLabel.setTextColor(iconTint);
        ctaLabel.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        ctaLabel.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        cta.addView(ctaLabel);
        hero.addView(cta);

        // Two-State Mode Switch (Rule | Global)
        TextView modeHeading = FlxUiKit.label(ctx, p, s.t("home.mode_label"), 12, true);
        LinearLayout.LayoutParams mhLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        mhLp.topMargin = FlxUiKit.dp(ctx, 18);
        mhLp.bottomMargin = FlxUiKit.dp(ctx, 8);
        modeHeading.setLayoutParams(mhLp);
        hero.addView(modeHeading);

        hero.addView(FlxUiKit.twoStateModeSwitch(
            ctx, p, mode, s.t("home.mode_rule"), s.t("home.mode_global"), cb::onSelectMode
        ));

        root.addView(hero);

        boolean isTablet = ctx.getResources().getConfiguration().smallestScreenWidthDp >= 600;
        List<FlxV1Models.HomeSummaryCell> summaryCells = FlxV1Models.buildHomeSummaryCells(
            connected, mode, store.isAutoSelectExit(), active, store.getNodes().size()
        );
        root.addView(FlxV1Panels.buildUniformHomeGrid(ctx, p, summaryCells, isTablet));

        // Active Exit Card
        LinearLayout nodeCard = FlxUiKit.card(ctx, p, 18);
        TextView nodeHeader = FlxUiKit.label(ctx, p, s.t("home.active_node"), 12, true);
        nodeCard.addView(nodeHeader);

        LinearLayout nodeRow = new LinearLayout(ctx);
        nodeRow.setOrientation(LinearLayout.HORIZONTAL);
        nodeRow.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams nrLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        nrLp.topMargin = FlxUiKit.dp(ctx, 10);
        nodeRow.setLayoutParams(nrLp);

        if (active != null) {
            TextView isoBadge = FlxUiKit.monoBadge(ctx, p, active.iso, p.bgSubtle, p.textPrimary);
            LinearLayout.LayoutParams isoLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            isoLp.rightMargin = FlxUiKit.dp(ctx, 10);
            isoBadge.setLayoutParams(isoLp);
            nodeRow.addView(isoBadge);

            LinearLayout meta = new LinearLayout(ctx);
            meta.setOrientation(LinearLayout.VERTICAL);
            meta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            meta.addView(FlxUiKit.heading(ctx, p, active.name, 16));
            String rttText = active.rttMs > 0 ? (active.rttMs + " ms") : "-- ms";
            TextView protoLine = FlxUiKit.label(
                ctx, p, active.protocol.toUpperCase() + "  " + active.server + ":" + active.port + "  " + rttText, 12, true
            );
            protoLine.setTypeface(Typeface.MONOSPACE);
            meta.addView(protoLine);
            meta.setOnClickListener(v -> cb.onOpenNodesTab());
            nodeRow.addView(meta);

            TextView pingBtn = FlxUiKit.secondaryButton(ctx, p, s.t("home.ping"), v -> cb.onPingActiveNode());
            nodeRow.addView(pingBtn);
        } else {
            nodeRow.addView(FlxUiKit.label(ctx, p, s.t("nodes.empty"), 14, true));
        }
        nodeCard.addView(nodeRow);

        nodeCard.addView(FlxUiKit.hairline(ctx, p, 14));

        LinearLayout tunRow = new LinearLayout(ctx);
        tunRow.setOrientation(LinearLayout.HORIZONTAL);
        tunRow.setGravity(Gravity.CENTER_VERTICAL);
        TextView tunLabel = FlxUiKit.label(ctx, p, s.t("home.tunnel_detail"), 13, true);
        tunLabel.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        tunRow.addView(tunLabel);
        TextView tunVal = FlxUiKit.label(
            ctx, p,
            connected
                ? ("198.18.0.1/15 · " + FlxVpnService.getMeshVirtualIp() + "/10 · *.flx")
                : ("Standby · " + store.getMeshVirtualIp() + "/10"),
            12, false
        );
        tunVal.setTypeface(Typeface.MONOSPACE);
        tunRow.addView(tunVal);
        nodeCard.addView(tunRow);

        root.addView(nodeCard);
        if (activeExits != null && activeExits.capsuleVisible) {
            root.addView(FlxWave3031Views.buildActiveExitCapsule(ctx, p, s, activeExits));
        }
        return root;
    }
}
