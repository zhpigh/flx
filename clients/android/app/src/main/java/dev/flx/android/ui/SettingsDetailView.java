// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxRulesAuditStore.AuditEntry;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.List;

/**
 * Drilled-in subpages for Mobile Settings (`general`, `open_access`, `permissions`, `logs`, `advanced`, `about`).
 */
public final class SettingsDetailView {
    private static final String[][] LOCALES = {
        {"system", "System"},
        {"zh-Hans", "\u7B80\u4F53\u4E2D\u6587"},
        {"en", "English"},
        {"ja", "\u65E5\u672C\u8A9E"},
        {"ko", "\uD55C\uAD6D\uC5B4"},
        {"de", "Deutsch"},
        {"es", "Espa\u00F1ol"}
    };

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        FlxRulesAuditStore rulesStore,
        String subId,
        V1RuntimeState st,
        FlxV1Panels.V1Callbacks v1Cb,
        SettingsTabView.Callbacks cb
    ) {
        if ("general".equals(subId)) return buildGeneral(ctx, p, s, store, cb);
        if ("open_access".equals(subId)) return buildOpenAccess(ctx, p, s, st, v1Cb);
        if ("permissions".equals(subId)) return buildPermissions(ctx, p, s);
        if ("logs".equals(subId)) return buildLogs(ctx, p, s, rulesStore, cb);
        if ("advanced".equals(subId)) return buildAdvanced(ctx, p, s, st, v1Cb);
        return buildAbout(ctx, p, s);
    }

    private static View buildGeneral(Context ctx, FlxPalette p, FlxStrings s, FlxStateStore store, SettingsTabView.Callbacks cb) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("settings.theme")));
        LinearLayout themeCard = FlxUiKit.card(ctx, p, 12);
        themeCard.addView(FlxUiKit.segmentedControl(
            ctx, p,
            new String[]{"system", "light", "dark"},
            new String[]{s.t("settings.follow_system"), s.t("settings.theme_light"), s.t("settings.theme_dark")},
            store.getThemeId(),
            cb::onSelectTheme
        ));
        root.addView(themeCard);

        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("settings.language")));
        LinearLayout langCard = FlxUiKit.mobCard(ctx, p);
        String curLoc = store.getLocaleId();
        for (int i = 0; i < LOCALES.length; i++) {
            final String id = LOCALES[i][0];
            String lbl = "system".equals(id) ? s.t("settings.follow_system") : LOCALES[i][1];
            if (i > 0) langCard.addView(FlxUiKit.hairline(ctx, p, 0));
            langCard.addView(checkRow(ctx, p, lbl, id, id.equals(curLoc), v -> cb.onSelectLocale(id)));
        }
        root.addView(langCard);
        return root;
    }

    private static View buildOpenAccess(Context ctx, FlxPalette p, FlxStrings s, V1RuntimeState st, FlxV1Panels.V1Callbacks v1Cb) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        card.addView(toggleRow(ctx, p, s.t("set.oa_title") + " (:" + st.openAccessHttpPort + ")",
            s.t("set.oa_desc"),
            st.openAccessHttpEnabled, v -> { st.openAccessHttpEnabled = !st.openAccessHttpEnabled; v1Cb.onStateChanged(); }));
        root.addView(card);
        return root;
    }

    private static View buildPermissions(Context ctx, FlxPalette p, FlxStrings s) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        String[][] locPerms = {
            {s.t("set.perm_vpn_t"), "android.net.VpnService", s.t("set.perm_vpn_d")},
            {s.t("set.perm_bat_t"), "Unrestricted Background", s.t("set.perm_bat_d")},
            {s.t("set.perm_not_t"), "POST_NOTIFICATIONS", s.t("set.perm_not_d")},
            {s.t("set.perm_lan_t"), "Private LAN Socket", s.t("set.perm_lan_d")}
        };
        for (int i = 0; i < locPerms.length; i++) {
            if (i > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
            LinearLayout row = new LinearLayout(ctx);
            row.setOrientation(LinearLayout.VERTICAL);
            row.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11));
            row.addView(FlxUiKit.heading(ctx, p, locPerms[i][0], 13));
            TextView tk = FlxUiKit.muted(ctx, p, locPerms[i][1], 10);
            tk.setTypeface(Typeface.MONOSPACE);
            row.addView(tk);
            row.addView(FlxUiKit.muted(ctx, p, locPerms[i][2], 11));
            card.addView(row);
        }
        root.addView(card);
        return root;
    }

    private static View buildLogs(
        Context ctx, FlxPalette p, FlxStrings s, FlxRulesAuditStore rulesStore, SettingsTabView.Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);
        LinearLayout hdr = HomeTabView.sectionHeader(ctx, p, s.t("settings.logs"));
        hdr.addView(FlxUiKit.ghostAction(ctx, p, s.t("set.logs_clear"), v -> cb.onClearLogs()));
        root.addView(hdr);

        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        List<AuditEntry> logs = rulesStore != null ? rulesStore.getLogs() : java.util.Collections.emptyList();
        if (logs.isEmpty()) {
            LinearLayout empty = new LinearLayout(ctx);
            empty.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 16));
            empty.addView(FlxUiKit.muted(ctx, p, s.t("set.logs_empty"), 12));
            card.addView(empty);
        } else {
            for (int i = 0; i < logs.size(); i++) {
                AuditEntry e = logs.get(i);
                if (i > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
                LinearLayout row = new LinearLayout(ctx);
                row.setOrientation(LinearLayout.VERTICAL);
                row.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 9));
                TextView head = FlxUiKit.heading(ctx, p, e.time + "  [" + e.actor + "]  " + e.action, 12);
                head.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
                row.addView(head);
                TextView det = FlxUiKit.muted(ctx, p, e.detail, 11);
                det.setTypeface(Typeface.MONOSPACE);
                row.addView(det);
                card.addView(row);
            }
        }
        root.addView(card);
        return root;
    }

    private static View buildAdvanced(Context ctx, FlxPalette p, FlxStrings s, V1RuntimeState st, FlxV1Panels.V1Callbacks v1Cb) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        LinearLayout meshCard = FlxUiKit.mobCard(ctx, p);
        meshCard.addView(toggleRow(ctx, p, s.t("set.adv_stealth_t"), s.t("set.adv_stealth_d"),
            st.shieldsUp, v -> { st.shieldsUp = !st.shieldsUp; v1Cb.onStateChanged(); }));
        meshCard.addView(FlxUiKit.hairline(ctx, p, 0));
        meshCard.addView(toggleRow(ctx, p, s.t("set.adv_exit_t"), s.t("set.adv_exit_d"),
            st.allowExitNode, v -> { st.allowExitNode = !st.allowExitNode; v1Cb.onStateChanged(); }));
        meshCard.addView(FlxUiKit.hairline(ctx, p, 0));
        meshCard.addView(toggleRow(ctx, p, s.t("set.adv_sub_t"), st.subnetRoutes,
            st.subnetSharingEnabled, v -> { st.subnetSharingEnabled = !st.subnetSharingEnabled; v1Cb.onStateChanged(); }));
        root.addView(meshCard);

        LinearLayout bakCard = FlxUiKit.card(ctx, p, 14);
        bakCard.addView(FlxUiKit.heading(ctx, p, s.t("set.adv_bak_t"), 14));
        TextView geo = FlxUiKit.muted(ctx, p, st.geoSourceUrl, 10);
        geo.setTypeface(Typeface.MONOSPACE);
        bakCard.addView(geo);

        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        rLp.topMargin = FlxUiKit.dp(ctx, 10);
        rLp.bottomMargin = FlxUiKit.dp(ctx, 8);
        row.setLayoutParams(rLp);

        TextView exp = FlxUiKit.primaryButton(ctx, p, s.t("set.adv_export"), v -> v1Cb.onExportBackupSaf());
        LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        b1.setMarginEnd(FlxUiKit.dp(ctx, 8));
        exp.setLayoutParams(b1);
        row.addView(exp);

        TextView imp = FlxUiKit.secondaryButton(ctx, p, s.t("set.adv_import"), v -> v1Cb.onImportBackupSaf());
        imp.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(imp);
        bakCard.addView(row);

        bakCard.addView(FlxUiKit.secondaryButton(ctx, p, s.t("set.adv_reset"), v -> v1Cb.onResetPreferences()));
        if (!st.lastBackupStatus.isEmpty()) {
            bakCard.addView(FlxUiKit.muted(ctx, p, st.lastBackupStatus, 10));
        }
        root.addView(bakCard);
        return root;
    }

    private static View buildAbout(Context ctx, FlxPalette p, FlxStrings s) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);
        FlxFfiBridge.ProbeResult pr = FlxFfiBridge.probe();

        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        card.addView(kvRow(ctx, p, "flx", "v1.0.1 (dev.flx.android)", false));
        card.addView(FlxUiKit.hairline(ctx, p, 0));
        int maj = (pr.abiVersion >>> 16) & 0xFFFF;
        int min = (pr.abiVersion >>> 8) & 0xFF;
        int pat = pr.abiVersion & 0xFF;
        String coreStr = pr.nativeLoaded
            ? (pr.backend + " (ABI " + maj + "." + min + "." + pat + ")")
            : (pr.backend + " (fallback)");
        card.addView(kvRow(ctx, p, s.t("set.about_core"), coreStr, pr.nativeLoaded));
        card.addView(FlxUiKit.hairline(ctx, p, 0));
        card.addView(kvRow(ctx, p, s.t("set.about_lib"), pr.nativeLoaded ? pr.loadedLibrary : pr.fallbackReason, false));
        card.addView(FlxUiKit.hairline(ctx, p, 0));
        card.addView(kvRow(ctx, p, s.t("set.about_lic"), "Apache-2.0 \u00B7 zhpigh/flx", false));
        root.addView(card);

        LinearLayout note = FlxUiKit.card(ctx, p, 14);
        note.addView(FlxUiKit.muted(ctx, p, s.t("settings.sovereignty"), 12));
        root.addView(note);
        return root;
    }

    private static View checkRow(Context ctx, FlxPalette p, String label, String code, boolean sel, View.OnClickListener onClick) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(FlxUiKit.dp(ctx, 48));
        row.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 10));
        row.setOnClickListener(onClick);
        TextView tv = FlxUiKit.label(ctx, p, label, 14, false);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(tv);
        if (sel) {
            ImageView chk = new ImageView(ctx);
            chk.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.textPrimary, FlxUiKit.dp(ctx, 16)));
            chk.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 16)));
            row.addView(chk);
        } else {
            TextView c = FlxUiKit.muted(ctx, p, code, 11);
            c.setTypeface(Typeface.MONOSPACE);
            row.addView(c);
        }
        return row;
    }

    private static View toggleRow(Context ctx, FlxPalette p, String title, String sub, boolean on, View.OnClickListener onToggle) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11));
        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.label(ctx, p, title, 13, false));
        col.addView(FlxUiKit.muted(ctx, p, sub, 11));
        row.addView(col);
        row.addView(FlxUiKit.pillSwitch(ctx, p, on, true, 0, onToggle));
        return row;
    }

    private static View kvRow(Context ctx, FlxPalette p, String k, String v, boolean accent) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11));
        TextView kt = FlxUiKit.label(ctx, p, k, 13, true);
        kt.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(kt);
        if (accent) {
            row.addView(FlxUiKit.tagBadge(ctx, p, v, true));
        } else {
            TextView vt = FlxUiKit.label(ctx, p, v, 12, false);
            vt.setTypeface(Typeface.MONOSPACE);
            row.addView(vt);
        }
        return row;
    }
}
