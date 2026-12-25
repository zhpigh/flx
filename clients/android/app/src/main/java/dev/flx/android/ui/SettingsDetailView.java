// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.Manifest;
import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.net.VpnService;
import android.os.Build;
import android.os.PowerManager;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.content.res.ColorStateList;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.vpn.FlxVpnService;

/**
 * Drilled-in Settings subpages 1-3 (`general`, `open_access`, `permissions`)
 * matching `flx-design.html` 1:1 with zero raw English jargon.
 */
public final class SettingsDetailView {
    public static View build(
        Activity act,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        String subId,
        V1RuntimeState st,
        FlxV1Panels.V1Callbacks v1Cb,
        SettingsTabView.Callbacks cb
    ) {
        if ("general".equals(subId)) return buildGeneral(act, p, s, store, cb);
        if ("open_access".equals(subId)) return buildOpenAccess(act, p, s, st, v1Cb);
        return buildPermissions(act, p, s, cb);
    }

    private static View buildGeneral(Context ctx, FlxPalette p, FlxStrings s, FlxStateStore store, SettingsTabView.Callbacks cb) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        // Card 1: Appearance & Language
        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("settings.sec_appearance")));
        LinearLayout card1 = FlxUiKit.mobCard(ctx, p);

        LinearLayout appRow = new LinearLayout(ctx);
        appRow.setOrientation(LinearLayout.HORIZONTAL);
        appRow.setGravity(Gravity.CENTER_VERTICAL);
        appRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        TextView appLbl = FlxUiKit.label(ctx, p, s.t("settings.theme"), 14, false);
        appLbl.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        appRow.addView(appLbl);

        LinearLayout seg = FlxUiKit.segmentedControl(
            ctx, p,
            new String[]{"system", "light", "dark"},
            new String[]{s.t("settings.theme_system"), s.t("settings.theme_light"), s.t("settings.theme_dark")},
            store.getThemeId(),
            cb::onSelectTheme
        );
        seg.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 174), LinearLayout.LayoutParams.WRAP_CONTENT));
        appRow.addView(seg);
        card1.addView(appRow);

        card1.addView(FlxUiKit.hairline(ctx, p, 0));

        String loadingCode = FlxStringsExtra.getLoadingLanguageCode();
        LinearLayout langRow = new LinearLayout(ctx);
        langRow.setOrientation(LinearLayout.HORIZONTAL);
        langRow.setGravity(Gravity.CENTER_VERTICAL);
        langRow.setMinimumHeight(FlxUiKit.dp(ctx, 48));
        langRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        langRow.setOnClickListener(v -> cb.onOpenLanguageSheet());
        LinearLayout langCol = new LinearLayout(ctx);
        langCol.setOrientation(LinearLayout.VERTICAL);
        langCol.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        langCol.addView(FlxUiKit.label(ctx, p, s.t("settings.language"), 14, false));
        if (loadingCode != null) {
            LinearLayout loadSub = new LinearLayout(ctx);
            loadSub.setOrientation(LinearLayout.HORIZONTAL);
            loadSub.setGravity(Gravity.CENTER_VERTICAL);
            View sp = createMonochromeSpinner(ctx, p, 11);
            ((LinearLayout.LayoutParams) sp.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 5));
            loadSub.addView(sp);
            loadSub.addView(FlxUiKit.muted(ctx, p, String.format(s.t("settings.lang_loading_fmt"), FlxStrings.nativeName(loadingCode)), 11));
            langCol.addView(loadSub);
        }
        langRow.addView(langCol);
        String dispLang = loadingCode != null ? FlxStrings.nativeName(loadingCode) : s.localeDisplayName(store.getLocaleId());
        TextView langVal = FlxUiKit.muted(ctx, p, dispLang, 13);
        langVal.setPadding(0, 0, FlxUiKit.dp(ctx, 6), 0);
        langRow.addView(langVal);
        if (loadingCode != null) {
            langRow.addView(createMonochromeSpinner(ctx, p, 12));
        } else {
            ImageView chev = new ImageView(ctx);
            chev.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, FlxUiKit.dp(ctx, 14)));
            chev.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14)));
            langRow.addView(chev);
        }
        card1.addView(langRow);
        root.addView(card1);

        // Card 2: Startup & Updates
        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("settings.sec_startup")));
        LinearLayout card2 = FlxUiKit.mobCard(ctx, p);
        card2.addView(toggleRow(ctx, p, s.t("settings.autostart"), s.t("settings.autostart_sub"),
            store.isAutostartEnabled(), v -> { store.setAutostartEnabled(!store.isAutostartEnabled()); cb.onStateChanged(); }));
        card2.addView(FlxUiKit.hairline(ctx, p, 0));
        card2.addView(toggleRow(ctx, p, s.t("settings.autoupdate"), s.t("settings.autoupdate_sub"),
            store.isAutoUpdateEnabled(), v -> { store.setAutoUpdateEnabled(!store.isAutoUpdateEnabled()); cb.onStateChanged(); }));
        root.addView(card2);
        return root;
    }

    private static View buildOpenAccess(
        Context ctx, FlxPalette p, FlxStrings s, V1RuntimeState st, FlxV1Panels.V1Callbacks v1Cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        TextView sub = FlxUiKit.muted(ctx, p, s.t("set.oa_sub"), 12);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        sub.setLayoutParams(sLp);
        root.addView(sub);

        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("set.oa_sec")));
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        card.addView(toggleRow(ctx, p, s.t("set.oa_http"), s.t("set.oa_http_sub"),
            st.openAccessHttpEnabled, v -> { st.openAccessHttpEnabled = !st.openAccessHttpEnabled; v1Cb.onStateChanged(); }));
        card.addView(FlxUiKit.hairline(ctx, p, 0));

        // Timeout row
        LinearLayout tRow = new LinearLayout(ctx);
        tRow.setOrientation(LinearLayout.HORIZONTAL);
        tRow.setGravity(Gravity.CENTER_VERTICAL);
        tRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        TextView tLbl = FlxUiKit.label(ctx, p, s.t("set.oa_timeout"), 13, false);
        tLbl.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        tRow.addView(tLbl);
        EditText tIn = FlxUiKit.inputField(ctx, p, "30", String.valueOf(st.openAccessTimeoutSec));
        tIn.setInputType(InputType.TYPE_CLASS_NUMBER);
        tIn.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        tIn.setMinHeight(FlxUiKit.dp(ctx, 32));
        tIn.setTypeface(Typeface.MONOSPACE);
        tIn.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 68), FlxUiKit.dp(ctx, 32)));
        tIn.setOnFocusChangeListener((v, hasFocus) -> {
            if (!hasFocus) {
                try { st.openAccessTimeoutSec = Integer.parseInt(tIn.getText().toString().trim()); } catch (Exception ignored) { }
            }
        });
        tRow.addView(tIn);
        card.addView(tRow);
        card.addView(FlxUiKit.hairline(ctx, p, 0));

        // Listen address row
        String addr = "127.0.0.1:" + st.openAccessHttpPort;
        LinearLayout aRow = new LinearLayout(ctx);
        aRow.setOrientation(LinearLayout.HORIZONTAL);
        aRow.setGravity(Gravity.CENTER_VERTICAL);
        aRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        LinearLayout aLeft = new LinearLayout(ctx);
        aLeft.setOrientation(LinearLayout.VERTICAL);
        aLeft.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        aLeft.addView(FlxUiKit.label(ctx, p, s.t("set.oa_addr"), 13, false));
        TextView addrTv = FlxUiKit.muted(ctx, p, addr, 11);
        addrTv.setTypeface(Typeface.MONOSPACE);
        aLeft.addView(addrTv);
        aRow.addView(aLeft);

        TextView copyBtn = FlxUiKit.secondaryButton(ctx, p, s.t("common.copy"), v -> {
            ClipboardManager cm = (ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-mcp", "http://" + addr + "/mcp"));
            Toast.makeText(ctx, s.t("common.copied") + " " + addr, Toast.LENGTH_SHORT).show();
        });
        copyBtn.setMinHeight(FlxUiKit.dp(ctx, 30));
        copyBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        copyBtn.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 4));
        aRow.addView(copyBtn);
        card.addView(aRow);

        root.addView(card);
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

        LinearLayout card = FlxUiKit.mobCard(act, p);
        for (int i = 0; i < 5; i++) {
            final String permKey = keys[i];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            card.addView(permRow(act, p, s, icons[i], titles[i], descs[i], status[i], v -> cb.onOpenPermissionGrant(permKey)));
        }
        root.addView(card);
        return root;
    }

    private static View permRow(
        Context ctx, FlxPalette p, FlxStrings s, FlxIcons.Kind icon,
        String title, String desc, boolean granted, View.OnClickListener onGrant
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 12));

        FrameLayout tile = new FrameLayout(ctx);
        tile.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 32), FlxUiKit.dp(ctx, 32)));
        tile.setBackground(FlxUiKit.roundedRect(ctx, p.bgExpand, p.borderHairline, 8));
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(icon, p.textPrimary, FlxUiKit.dp(ctx, 16)));
        iv.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 16), Gravity.CENTER));
        tile.addView(iv);
        ((LinearLayout.LayoutParams) tile.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 11));
        row.addView(tile);

        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.heading(ctx, p, title, 13));
        TextView d = FlxUiKit.muted(ctx, p, desc, 11);
        LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        dLp.topMargin = FlxUiKit.dp(ctx, 2);
        d.setLayoutParams(dLp);
        col.addView(d);
        row.addView(col);

        if (granted) {
            LinearLayout okPill = new LinearLayout(ctx);
            okPill.setOrientation(LinearLayout.HORIZONTAL);
            okPill.setGravity(Gravity.CENTER);
            okPill.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderHairline, 7));
            okPill.setPadding(FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 5), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 5));
            View dot = FlxUiKit.statusDot(ctx, p.statusSuccess, 6);
            ((LinearLayout.LayoutParams) dot.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 5));
            okPill.addView(dot);
            TextView tv = new TextView(ctx);
            tv.setText(s.t("set.perm_granted"));
            tv.setTextColor(p.statusSuccess);
            tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
            okPill.addView(tv);
            ((LinearLayout.LayoutParams) col.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 8));
            row.addView(okPill);
        } else {
            TextView btn = FlxUiKit.primaryButton(ctx, p, s.t("set.perm_grant"), onGrant);
            btn.setMinHeight(FlxUiKit.dp(ctx, 28));
            btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
            btn.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 5), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 5));
            ((LinearLayout.LayoutParams) col.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 8));
            row.addView(btn);
        }
        return row;
    }

    public static boolean[] inspectPermissions(Context ctx) {
        boolean vpn = FlxVpnService.isTunnelActive();
        if (!vpn) {
            try { vpn = VpnService.prepare(ctx) == null; } catch (Throwable ignored) { }
        }
        boolean localNet = true;
        boolean bg = false;
        try {
            PowerManager pm = (PowerManager) ctx.getSystemService(Context.POWER_SERVICE);
            if (pm != null) bg = pm.isIgnoringBatteryOptimizations(ctx.getPackageName());
        } catch (Throwable ignored) { }
        boolean camera = false;
        try {
            camera = ctx.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED;
        } catch (Throwable ignored) { }
        boolean notify = true;
        if (Build.VERSION.SDK_INT >= 33) {
            try {
                notify = ctx.checkSelfPermission("android.permission.POST_NOTIFICATIONS") == PackageManager.PERMISSION_GRANTED;
            } catch (Throwable ignored) { }
        }
        return new boolean[]{vpn, localNet, bg, camera, notify};
    }

    public static int countGrantedPermissions(Context ctx) {
        boolean[] flags = inspectPermissions(ctx);
        int n = 0;
        for (boolean f : flags) if (f) n++;
        return n;
    }

    static View createMonochromeSpinner(Context ctx, FlxPalette p, int sizeDp) {
        ProgressBar pb = new ProgressBar(ctx, null, android.R.attr.progressBarStyleSmall);
        pb.setIndeterminate(true);
        pb.setIndeterminateTintList(ColorStateList.valueOf(p.textSecondary));
        int px = FlxUiKit.dp(ctx, sizeDp);
        pb.setLayoutParams(new LinearLayout.LayoutParams(px, px));
        return pb;
    }

    static View buildLanguageSheetBody(Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, SettingsTabView.Callbacks cb) {
        String loadingCode = FlxStringsExtra.getLoadingLanguageCode();
        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);
        if (loadingCode != null) {
            LinearLayout hdr = new LinearLayout(act);
            hdr.setOrientation(LinearLayout.HORIZONTAL);
            hdr.setGravity(Gravity.CENTER_VERTICAL | Gravity.END);
            hdr.setPadding(0, 0, 0, FlxUiKit.dp(act, 8));
            View sp = createMonochromeSpinner(act, p, 11);
            ((LinearLayout.LayoutParams) sp.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            hdr.addView(sp);
            hdr.addView(FlxUiKit.muted(act, p, s.t("settings.lang_loading"), 12));
            body.addView(hdr);
        }
        LinearLayout card = FlxUiKit.mobCard(act, p);
        String cur = FlxStrings.normalizePreferenceCode(store.getLocaleId());
        for (int i = 0; i < FlxStrings.LOCALE_OPTIONS.length; i++) {
            final String id = FlxStrings.LOCALE_OPTIONS[i][0];
            String lbl = "system".equals(id) ? s.t("settings.theme_system") : FlxStrings.LOCALE_OPTIONS[i][1];
            if (i > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            boolean isLoadingRow = id.equals(loadingCode);
            View row = FlxSheets.pickRow(act, p, lbl, null, !isLoadingRow && loadingCode == null && id.equals(cur), v -> cb.onSelectLocale(id));
            if (isLoadingRow && row instanceof LinearLayout) ((LinearLayout) row).addView(createMonochromeSpinner(act, p, 12));
            card.addView(row);
        }
        body.addView(card);
        return body;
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
