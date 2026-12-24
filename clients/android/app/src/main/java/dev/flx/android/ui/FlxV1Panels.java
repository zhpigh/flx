// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxV1Models;
import dev.flx.android.model.FlxV1Models.HomeSummaryCell;
import dev.flx.android.model.FlxV1Models.PermissionItem;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.List;

/**
 * V1 pure-neutral Android panels:
 * - Uniform 3-line 2x2 (phone) or 4x1 (tablet) Home summary grid
 * - Zero-Tab Feedback modal view (no category tabs)
 * - Open Access HTTP-only + per-LAN whitelist (hides desktop stdio/CLI)
 * - SAF `.flxbackup` export/import + Rule DB / Remote Rule-Sets + Mesh Stealth/Exit/Subnet
 * - Android VpnService & Battery Optimization permissions panel
 */
public final class FlxV1Panels {
    public interface V1Callbacks {
        void onExportBackupSaf();
        void onImportBackupSaf();
        void onResetPreferences();
        void onStateChanged();
    }

    public interface NavCallbacks {
        void onSelectTab(int tabIndex);
    }

    public static View buildTabletSidebar(Context ctx, FlxPalette p, FlxStrings s, int currentTab, NavCallbacks cb) {
        LinearLayout sb = new LinearLayout(ctx);
        sb.setOrientation(LinearLayout.VERTICAL);
        sb.setBackgroundColor(p.bgSidebar);
        sb.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12));
        sb.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 156), LinearLayout.LayoutParams.MATCH_PARENT));
        sb.addView(FlxUiKit.heading(ctx, p, "flx", 18));

        String[] primary = {s.t("tab.home"), s.t("tab.nodes"), s.t("tab.mesh")};
        for (int i = 0; i < 3; i++) {
            final int idx = i;
            sb.addView(sidebarButton(ctx, p, primary[i], currentTab == i, v -> cb.onSelectTab(idx)));
        }
        View spacer = new View(ctx);
        spacer.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        sb.addView(spacer);
        sb.addView(sidebarButton(ctx, p, "Feedback", currentTab == 3, v -> cb.onSelectTab(3)));
        sb.addView(sidebarButton(ctx, p, s.t("tab.settings"), currentTab == 4, v -> cb.onSelectTab(4)));
        return sb;
    }

    private static View sidebarButton(Context ctx, FlxPalette p, String label, boolean active, View.OnClickListener onClick) {
        TextView tv = FlxUiKit.label(ctx, p, label, 13, !active);
        tv.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8));
        tv.setMinHeight(FlxUiKit.dp(ctx, 36));
        tv.setGravity(Gravity.CENTER_VERTICAL);
        if (active) tv.setBackground(FlxUiKit.roundedRect(ctx, p.bgSidebarActive, 0, 7));
        tv.setOnClickListener(onClick);
        return tv;
    }

    public static View buildPhoneBottomNav(Context ctx, FlxPalette p, FlxStrings s, int currentTab, NavCallbacks cb) {
        LinearLayout nav = new LinearLayout(ctx);
        nav.setOrientation(LinearLayout.HORIZONTAL);
        nav.setBackgroundColor(p.bgSidebar);
        nav.setPadding(FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 10));

        FlxIcons.Kind[] icons = {FlxIcons.Kind.HOME, FlxIcons.Kind.NODES, FlxIcons.Kind.MESH, FlxIcons.Kind.FEEDBACK, FlxIcons.Kind.SETTINGS};
        String[] labels = {s.t("tab.home"), s.t("tab.nodes"), s.t("tab.mesh"), "Feedback", s.t("tab.settings")};

        for (int i = 0; i < 5; i++) {
            final int idx = i;
            int color = (currentTab == i) ? p.accent : p.textSecondary;
            LinearLayout item = new LinearLayout(ctx);
            item.setOrientation(LinearLayout.VERTICAL);
            item.setGravity(Gravity.CENTER);
            item.setMinimumHeight(FlxUiKit.dp(ctx, 48));
            item.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            item.setOnClickListener(v -> cb.onSelectTab(idx));

            android.widget.ImageView iv = new android.widget.ImageView(ctx);
            iv.setImageDrawable(FlxIcons.create(icons[i], color, FlxUiKit.dp(ctx, 20)));
            iv.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 20), FlxUiKit.dp(ctx, 20)));
            item.addView(iv);

            TextView tv = new TextView(ctx);
            tv.setText(labels[i]);
            tv.setTextColor(color);
            tv.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 10);
            item.addView(tv);
            nav.addView(item);
        }
        return nav;
    }

    public static LinearLayout buildUniformHomeGrid(
        Context ctx,
        FlxPalette p,
        List<HomeSummaryCell> cells,
        boolean isTablet
    ) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderHairline, 10));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.bottomMargin = FlxUiKit.dp(ctx, 14);
        box.setLayoutParams(lp);

        if (isTablet) {
            LinearLayout row = new LinearLayout(ctx);
            row.setOrientation(LinearLayout.HORIZONTAL);
            for (HomeSummaryCell cell : cells) {
                row.addView(buildSummaryCell(ctx, p, cell));
            }
            box.addView(row);
        } else {
            LinearLayout row1 = new LinearLayout(ctx);
            row1.setOrientation(LinearLayout.HORIZONTAL);
            row1.addView(buildSummaryCell(ctx, p, cells.get(0)));
            row1.addView(buildSummaryCell(ctx, p, cells.get(1)));
            box.addView(row1);

            View mid = new View(ctx);
            mid.setBackgroundColor(p.borderHairline);
            mid.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 1));
            box.addView(mid);

            LinearLayout row2 = new LinearLayout(ctx);
            row2.setOrientation(LinearLayout.HORIZONTAL);
            row2.addView(buildSummaryCell(ctx, p, cells.get(2)));
            row2.addView(buildSummaryCell(ctx, p, cells.get(3)));
            box.addView(row2);
        }
        return box;
    }

    private static View buildSummaryCell(Context ctx, FlxPalette p, HomeSummaryCell cell) {
        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));

        TextView l1 = FlxUiKit.label(ctx, p, cell.line1Label, 11, true);
        l1.setSingleLine(true);
        TextView l2 = FlxUiKit.heading(ctx, p, cell.line2Value, 14);
        l2.setSingleLine(true);
        TextView l3 = FlxUiKit.label(ctx, p, cell.line3Detail, 11, true);
        l3.setTypeface(Typeface.MONOSPACE);
        l3.setSingleLine(true);

        col.addView(l1);
        col.addView(l2);
        col.addView(l3);
        return col;
    }

    public static View buildZeroTabFeedbackView(
        Context ctx,
        FlxPalette p,
        V1RuntimeState st,
        V1Callbacks cb
    ) {
        LinearLayout card = FlxUiKit.card(ctx, p, 16);
        card.addView(FlxUiKit.heading(ctx, p, "Feedback", 18));
        card.addView(FlxUiKit.label(ctx, p, "Describe an issue or suggestion. Zero category tabs; diagnostics are redacted locally.", 12, true));

        EditText text = FlxUiKit.inputField(ctx, p, "Share details or suggestions...", st.feedbackText);
        text.setSingleLine(false);
        text.setMinLines(4);
        card.addView(text);

        EditText contact = FlxUiKit.inputField(ctx, p, "Contact (optional)", st.feedbackContact);
        card.addView(contact);

        TextView addShot = FlxUiKit.secondaryButton(ctx, p, "Add Screenshot (" + st.feedbackScreenshots.size() + "/4)", v -> {
            if (st.feedbackScreenshots.size() < 4) {
                st.feedbackScreenshots.add("shot-" + (st.feedbackScreenshots.size() + 1) + ".png");
                cb.onStateChanged();
            }
        });
        card.addView(addShot);

        TextView diagToggle = FlxUiKit.secondaryButton(
            ctx, p,
            "Diagnostics: " + (st.feedbackIncludeDiag ? "Included (Redacted)" : "Excluded"),
            v -> { st.feedbackIncludeDiag = !st.feedbackIncludeDiag; cb.onStateChanged(); }
        );
        card.addView(diagToggle);

        TextView sendBtn = FlxUiKit.primaryButton(ctx, p, "Send Feedback", v -> {
            st.feedbackText = text.getText().toString();
            st.feedbackContact = contact.getText().toString();
            cb.onStateChanged();
        });
        card.addView(sendBtn);

        card.addView(FlxUiKit.label(ctx, p, "GitHub: zhpigh/flx · Email: feedback@flx.dev · Telegram", 11, true));
        return card;
    }

    public static View buildV1SettingsExtras(
        Context ctx,
        FlxPalette p,
        V1RuntimeState st,
        V1Callbacks cb
    ) {
        LinearLayout wrap = new LinearLayout(ctx);
        wrap.setOrientation(LinearLayout.VERTICAL);

        // Open Access (HTTP-only + per-LAN circle whitelist; hides desktop stdio/CLI)
        LinearLayout oaCard = FlxUiKit.card(ctx, p, 16);
        oaCard.addView(FlxUiKit.heading(ctx, p, "Open Access (HTTP MCP Only)", 15));
        oaCard.addView(FlxUiKit.label(ctx, p, "Android sandbox hides CLI/stdio. Enable local HTTP MCP & per-LAN circle whitelist.", 12, true));
        oaCard.addView(FlxUiKit.secondaryButton(
            ctx, p,
            "HTTP MCP (:" + st.openAccessHttpPort + "): " + (st.openAccessHttpEnabled ? "Enabled" : "Disabled"),
            v -> { st.openAccessHttpEnabled = !st.openAccessHttpEnabled; cb.onStateChanged(); }
        ));
        wrap.addView(oaCard);

        // Mesh Self-Device Stealth Mode + Exit Node + Local Subnets
        LinearLayout meshCard = FlxUiKit.card(ctx, p, 16);
        meshCard.addView(FlxUiKit.heading(ctx, p, "Mesh Self-Device (Stealth / Exit / Subnets)", 15));
        meshCard.addView(FlxUiKit.secondaryButton(
            ctx, p,
            "Stealth Mode (shields_up): " + (st.shieldsUp ? "ON" : "OFF"),
            v -> { st.shieldsUp = !st.shieldsUp; cb.onStateChanged(); }
        ));
        meshCard.addView(FlxUiKit.secondaryButton(
            ctx, p,
            "Allow Exit Node: " + (st.allowExitNode ? "ON" : "OFF"),
            v -> { st.allowExitNode = !st.allowExitNode; cb.onStateChanged(); }
        ));
        meshCard.addView(FlxUiKit.secondaryButton(
            ctx, p,
            "Share Local Subnet (" + st.subnetRoutes + "): " + (st.subnetSharingEnabled ? "ON" : "OFF"),
            v -> { st.subnetSharingEnabled = !st.subnetSharingEnabled; cb.onStateChanged(); }
        ));
        wrap.addView(meshCard);

        // Subscription Fetch Options + Rule DB
        LinearLayout subCard = FlxUiKit.card(ctx, p, 16);
        subCard.addView(FlxUiKit.heading(ctx, p, "Rule DB & Subscription Fetch Options", 15));
        subCard.addView(FlxUiKit.label(ctx, p, "GeoSite/GeoIP: " + st.geoSourceUrl, 11, true));
        subCard.addView(FlxUiKit.label(ctx, p, "fetch_via=" + st.subFetchVia + " · user_agent=" + st.subUserAgent, 12, false));
        wrap.addView(subCard);

        // System Permissions (Android VpnService & Battery Optimization)
        LinearLayout permCard = FlxUiKit.card(ctx, p, 16);
        permCard.addView(FlxUiKit.heading(ctx, p, "System Permissions (Android)", 15));
        for (PermissionItem item : FlxV1Models.ANDROID_PERMISSIONS) {
            permCard.addView(FlxUiKit.label(ctx, p, item.title + " (" + item.technicalKey + ")", 13, false));
            permCard.addView(FlxUiKit.label(ctx, p, item.detail, 11, true));
        }
        wrap.addView(permCard);

        // Local Encrypted Backup (.flxbackup via Android SAF) & Reset Preferences
        LinearLayout bakCard = FlxUiKit.card(ctx, p, 16);
        bakCard.addView(FlxUiKit.heading(ctx, p, "Backup (.flxbackup) & Reset", 15));
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        TextView exp = FlxUiKit.primaryButton(ctx, p, "Export .flxbackup", v -> cb.onExportBackupSaf());
        exp.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        TextView imp = FlxUiKit.secondaryButton(ctx, p, "Import .flxbackup", v -> cb.onImportBackupSaf());
        imp.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(exp);
        row.addView(imp);
        bakCard.addView(row);
        bakCard.addView(FlxUiKit.secondaryButton(ctx, p, "Reset Preferences (config.reset)", v -> cb.onResetPreferences()));
        if (!st.lastBackupStatus.isEmpty()) {
            bakCard.addView(FlxUiKit.label(ctx, p, st.lastBackupStatus, 11, true));
        }
        wrap.addView(bakCard);

        return wrap;
    }
}
