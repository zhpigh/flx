// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.Manifest;
import android.app.Activity;
import android.app.NotificationManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.net.VpnService;
import android.os.Build;
import android.os.PowerManager;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.ui.FlxOpenAccessCatalog.OpenAccessState;
import dev.flx.android.vpn.FlxVpnService;
import java.util.Set;

/**
 * Drilled-in Settings subpages (`general`, `open_access`, `permissions`)
 * matching confirmed `flx-design.html` Mobile layout 1:1:
 * - General: full-width stacked Appearance segmented control, 30-option dynamic Language with spinner,
 *   and Mobile-only `后台与连接` (`后台保活与随系统连接` + `切网无感自愈`) — ZERO desktop launch-at-login.
 * - Permissions: 5 real Android permissions with 2-line mobile card layout (NEVER narrow cramped strip).
 */
public final class SettingsDetailView {
    public static View build(
        Activity act,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        String subId,
        V1RuntimeState st,
        OpenAccessState oa,
        Set<String> expandedCaps,
        FlxOpenAccessView.Callbacks oaCb,
        SettingsTabView.Callbacks cb
    ) {
        if ("general".equals(subId)) return buildGeneral(act, p, s, store, cb);
        if ("open_access".equals(subId)) return FlxOpenAccessView.build(act, p, s, store, st, oa, expandedCaps, oaCb);
        return buildPermissions(act, p, s, cb);
    }

    private static View buildGeneral(Context ctx, FlxPalette p, FlxStrings s, FlxStateStore store, SettingsTabView.Callbacks cb) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        // Card 1: Appearance & Language
        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("settings.sec_appearance")));
        LinearLayout card1 = FlxUiKit.mobCard(ctx, p);

        // Appearance: title + subtitle stacked ABOVE full-width 3-segment control (System | Light | Dark)
        LinearLayout appCol = new LinearLayout(ctx);
        appCol.setOrientation(LinearLayout.VERTICAL);
        appCol.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 12));
        appCol.addView(FlxUiKit.label(ctx, p, s.t("settings.theme"), 14, false));
        TextView appSub = FlxUiKit.muted(ctx, p, s.t("settings.theme_sub"), 11);
        LinearLayout.LayoutParams asLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        asLp.topMargin = FlxUiKit.dp(ctx, 2);
        asLp.bottomMargin = FlxUiKit.dp(ctx, 9);
        appSub.setLayoutParams(asLp);
        appCol.addView(appSub);

        LinearLayout seg = FlxUiKit.segmentedControl(
            ctx, p,
            new String[]{"system", "light", "dark"},
            new String[]{s.t("settings.theme_system"), s.t("settings.theme_light"), s.t("settings.theme_dark")},
            store.getThemeId(),
            cb::onSelectTheme
        );
        seg.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        appCol.addView(seg);
        card1.addView(appCol);

        card1.addView(FlxUiKit.hairline(ctx, p, 0));

        // Language row with dynamic pack loading spinner
        String loadingCode = FlxStringsExtra.getLoadingLanguageCode();
        LinearLayout langRow = new LinearLayout(ctx);
        langRow.setOrientation(LinearLayout.HORIZONTAL);
        langRow.setGravity(Gravity.CENTER_VERTICAL);
        langRow.setMinimumHeight(FlxUiKit.dp(ctx, 52));
        langRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        langRow.setOnClickListener(v -> cb.onOpenLanguageSheet());

        LinearLayout langCol = new LinearLayout(ctx);
        langCol.setOrientation(LinearLayout.VERTICAL);
        langCol.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        langCol.addView(FlxUiKit.label(ctx, p, s.t("settings.language"), 14, false));
        langCol.addView(FlxUiKit.muted(ctx, p,
            loadingCode != null ? s.t("settings.lang_loading") : s.t("settings.language_sub"), 11));
        langRow.addView(langCol);

        if (loadingCode != null) {
            View spin = FlxUiBars.monochromeSpinner(ctx, p, 14);
            ((LinearLayout.LayoutParams) spin.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 6));
            langRow.addView(spin);
            TextView lv = FlxUiKit.muted(ctx, p, FlxStrings.nativeName(loadingCode), 13);
            lv.setPadding(0, 0, FlxUiKit.dp(ctx, 6), 0);
            langRow.addView(lv);
        } else {
            TextView lv = FlxUiKit.muted(ctx, p, s.localeDisplayName(store.getLocaleId()), 13);
            lv.setPadding(0, 0, FlxUiKit.dp(ctx, 6), 0);
            langRow.addView(lv);
        }
        ImageView chev = new ImageView(ctx);
        chev.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, FlxUiKit.dp(ctx, 14)));
        chev.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14)));
        langRow.addView(chev);
        card1.addView(langRow);
        root.addView(card1);

        // Card 2: Mobile-only Background & Connection (ZERO desktop launch-at-login)
        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("settings.sec_bg_conn")));
        LinearLayout card2 = FlxUiKit.mobCard(ctx, p);
        card2.addView(toggleRow(ctx, p, s.t("settings.bg_keepalive"), s.t("settings.bg_keepalive_sub"),
            store.isBgKeepAliveEnabled(), v -> { store.setBgKeepAliveEnabled(!store.isBgKeepAliveEnabled()); cb.onStateChanged(); }));
        card2.addView(FlxUiKit.hairline(ctx, p, 0));
        card2.addView(toggleRow(ctx, p, s.t("settings.seamless_roam"), s.t("settings.seamless_roam_sub"),
            store.isSeamlessRoamEnabled(), v -> { store.setSeamlessRoamEnabled(!store.isSeamlessRoamEnabled()); cb.onStateChanged(); }));
        root.addView(card2);
        return root;
    }

    private static View buildPermissions(Activity act, FlxPalette p, FlxStrings s, SettingsTabView.Callbacks cb) {
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);

        TextView sub = FlxUiKit.muted(act, p, s.t("set.perm_sub"), 12);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.bottomMargin = FlxUiKit.dp(act, 10);
        sub.setLayoutParams(sLp);
        root.addView(sub);

        boolean[] status = inspectPermissions(act);
        FlxIcons.Kind[] icons = {
            FlxIcons.Kind.SHIELD, FlxIcons.Kind.WIFI, FlxIcons.Kind.BATTERY_BG,
            FlxIcons.Kind.CAMERA, FlxIcons.Kind.BELL
        };
        String[] keys = {"vpn", "local_net", "bg", "camera", "notify"};
        String[] titles = {
            s.t("set.perm_vpn_t"), s.t("set.perm_lan_t"), s.t("set.perm_bg_t"),
            s.t("set.perm_cam_t"), s.t("set.perm_not_t")
        };
        String[] descs = {
            s.t("set.perm_vpn_d"), s.t("set.perm_lan_d"), s.t("set.perm_bg_d"),
            s.t("set.perm_cam_d"), s.t("set.perm_not_d")
        };
        boolean zh = s.isZh();
        String[] paths = {
            zh ? "Android \u8BBE\u7F6E \u2192 \u7F51\u7EDC\u4E0E\u4E92\u8054\u7F51 \u2192 VPN \u2192 flx" : "Settings \u2192 Network \u2192 VPN \u2192 flx",
            zh ? "Android \u8BBE\u7F6E \u2192 WLAN / \u5C40\u57DF\u7F51 \u2192 flx" : "Settings \u2192 Wi-Fi / LAN \u2192 flx",
            zh ? "Android \u8BBE\u7F6E \u2192 \u7535\u6C60 \u2192 \u5E94\u7528\u8017\u7535\u7BA1\u7406 \u2192 \u5141\u8BB8\u540E\u53F0\u8FD0\u884C" : "Settings \u2192 Battery \u2192 Unrestricted \u2192 flx",
            zh ? "Android \u8BBE\u7F6E \u2192 \u5E94\u7528\u6743\u9650 \u2192 \u76F8\u673A \u2192 flx" : "Settings \u2192 Permissions \u2192 Camera \u2192 flx",
            zh ? "Android \u8BBE\u7F6E \u2192 \u901A\u77E5 \u2192 flx" : "Settings \u2192 Notifications \u2192 flx"
        };

        LinearLayout card = FlxUiKit.mobCard(act, p);
        for (int i = 0; i < 5; i++) {
            final String permKey = keys[i];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(permRow2Line(act, p, s, icons[i], titles[i], descs[i], paths[i], status[i],
                v -> cb.onOpenPermissionGrant(permKey)));
        }
        root.addView(card);
        return root;
    }

    /** Confirmed 2-line mobile permission card: Row 1 = icon+title | status/button; Row 2 = full-width desc+path. */
    private static View permRow2Line(
        Context ctx, FlxPalette p, FlxStrings s, FlxIcons.Kind icon,
        String title, String desc, String sysPath, boolean granted, View.OnClickListener onGrant
    ) {
        LinearLayout wrap = new LinearLayout(ctx);
        wrap.setOrientation(LinearLayout.VERTICAL);
        wrap.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 12));

        LinearLayout row1 = new LinearLayout(ctx);
        row1.setOrientation(LinearLayout.HORIZONTAL);
        row1.setGravity(Gravity.CENTER_VERTICAL);

        FrameLayout tile = new FrameLayout(ctx);
        tile.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 30), FlxUiKit.dp(ctx, 30)));
        tile.setBackground(FlxUiKit.roundedRect(ctx, p.bgExpand, p.borderHairline, 8));
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(icon, p.textPrimary, FlxUiKit.dp(ctx, 15)));
        iv.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15), Gravity.CENTER));
        tile.addView(iv);
        ((LinearLayout.LayoutParams) tile.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 10));
        row1.addView(tile);

        TextView titleTv = FlxUiKit.heading(ctx, p, title, 14);
        titleTv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row1.addView(titleTv);

        if (granted) {
            LinearLayout okPill = new LinearLayout(ctx);
            okPill.setOrientation(LinearLayout.HORIZONTAL);
            okPill.setGravity(Gravity.CENTER);
            okPill.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderHairline, 8));
            okPill.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 5), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 5));
            View dot = FlxUiKit.statusDot(ctx, p.statusSuccess, 6);
            ((LinearLayout.LayoutParams) dot.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 5));
            okPill.addView(dot);
            TextView tv = new TextView(ctx);
            tv.setText(s.t("set.perm_granted"));
            tv.setTextColor(p.statusSuccess);
            tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            okPill.addView(tv);
            row1.addView(okPill);
        } else {
            TextView btn = FlxUiKit.primaryButton(ctx, p, s.t("set.perm_grant"), onGrant);
            btn.setMinHeight(FlxUiKit.dp(ctx, 28));
            btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            btn.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 5), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 5));
            row1.addView(btn);
        }
        wrap.addView(row1);

        // Row 2: full-width description + Android settings path indented 40dp cleanly underneath
        LinearLayout row2 = new LinearLayout(ctx);
        row2.setOrientation(LinearLayout.VERTICAL);
        row2.setPadding(FlxUiKit.dp(ctx, 40), FlxUiKit.dp(ctx, 6), 0, 0);
        row2.addView(FlxUiKit.label(ctx, p, desc, 12, true));
        TextView pathTv = FlxUiKit.muted(ctx, p, sysPath, 11);
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        pLp.topMargin = FlxUiKit.dp(ctx, 3);
        pathTv.setLayoutParams(pLp);
        row2.addView(pathTv);
        wrap.addView(row2);
        return wrap;
    }

    public static boolean[] inspectPermissions(Context ctx) {
        boolean vpn = FlxVpnService.isTunnelActive();
        if (!vpn) {
            try { vpn = VpnService.prepare(ctx) == null; } catch (Throwable ignored) { }
        }
        boolean localNet = !"127.0.0.1".equals(PairingCodec.detectLocalIpv4());
        boolean bg = false;
        try {
            PowerManager pm = (PowerManager) ctx.getSystemService(Context.POWER_SERVICE);
            if (pm != null) bg = pm.isIgnoringBatteryOptimizations(ctx.getPackageName());
        } catch (Throwable ignored) { }
        boolean camera = false;
        try {
            camera = ctx.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED;
        } catch (Throwable ignored) { }
        boolean notify = false;
        try {
            NotificationManager nm = (NotificationManager) ctx.getSystemService(Context.NOTIFICATION_SERVICE);
            notify = nm == null || nm.areNotificationsEnabled();
            if (Build.VERSION.SDK_INT >= 33) {
                notify = notify && (ctx.checkSelfPermission("android.permission.POST_NOTIFICATIONS") == PackageManager.PERMISSION_GRANTED);
            }
        } catch (Throwable ignored) { }
        return new boolean[]{vpn, localNet, bg, camera, notify};
    }

    public static int countGrantedPermissions(Context ctx) {
        boolean[] flags = inspectPermissions(ctx);
        int n = 0;
        for (boolean f : flags) if (f) n++;
        return n;
    }

    static View toggleRow(Context ctx, FlxPalette p, String title, String sub, boolean on, View.OnClickListener onToggle) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.label(ctx, p, title, 13, false));
        if (sub != null && !sub.isEmpty()) {
            TextView sTv = FlxUiKit.muted(ctx, p, sub, 11);
            LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            sLp.topMargin = FlxUiKit.dp(ctx, 2);
            sTv.setLayoutParams(sLp);
            col.addView(sTv);
        }
        ((LinearLayout.LayoutParams) col.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 10));
        row.addView(col);
        row.addView(FlxUiKit.pillSwitch(ctx, p, on, true, 0, onToggle));
        return row;
    }
}
