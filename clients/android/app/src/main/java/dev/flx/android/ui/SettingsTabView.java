// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;

/**
 * Pixel-faithful `flx-design.html` Mobile Settings (`设置`) root grouped cards
 * + subpage dispatcher (`general | open_access | permissions | logs | advanced | about`).
 */
public final class SettingsTabView {
    public interface Callbacks {
        void onOpenSubPage(String subId);
        void onSelectLocale(String localeId);
        void onSelectTheme(String themeId);
        void onClearLogs();
    }

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        FlxRulesAuditStore rulesStore,
        String activeSub,
        V1RuntimeState v1State,
        FlxV1Panels.V1Callbacks v1Cb,
        Callbacks cb
    ) {
        if (activeSub != null && !activeSub.isEmpty()) {
            return SettingsDetailView.build(ctx, p, s, store, rulesStore, activeSub, v1State, v1Cb, cb);
        }

        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        String themeId = store.getThemeId();
        String locId = store.getLocaleId();
        String themeLbl = "light".equals(themeId) ? s.t("settings.theme_light")
            : ("dark".equals(themeId) ? s.t("settings.theme_dark") : s.t("settings.follow_system"));
        String langLbl = "system".equals(locId) ? s.t("settings.follow_system") : locId;
        String genSummary = ("system".equals(themeId) && "system".equals(locId))
            ? s.t("settings.follow_system")
            : (themeLbl + " \u00B7 " + langLbl);

        boolean mcpOn = v1State != null && v1State.openAccessHttpEnabled;
        int logCount = rulesStore != null ? rulesStore.getLogs().size() : 0;

        // Group 1: General, Open Access, Permissions
        LinearLayout g1 = FlxUiKit.mobCard(ctx, p);
        g1.addView(navRow(ctx, p, FlxIcons.Kind.SLIDERS, s.t("settings.general"), genSummary, false, v -> cb.onOpenSubPage("general")));
        g1.addView(FlxUiKit.hairline(ctx, p, 0));
        g1.addView(navRow(ctx, p, FlxIcons.Kind.TERMINAL, s.t("settings.open_access"),
            mcpOn ? ("HTTP :" + v1State.openAccessHttpPort) : s.t("common.disabled"), mcpOn, v -> cb.onOpenSubPage("open_access")));
        g1.addView(FlxUiKit.hairline(ctx, p, 0));
        g1.addView(navRow(ctx, p, FlxIcons.Kind.SHIELD, s.t("settings.permissions"),
            FlxV1Models.ANDROID_PERMISSIONS.size() + "/" + FlxV1Models.ANDROID_PERMISSIONS.size(), true, v -> cb.onOpenSubPage("permissions")));
        root.addView(g1);

        // Group 2: Audit Logs, Advanced, About
        LinearLayout g2 = FlxUiKit.mobCard(ctx, p);
        g2.addView(navRow(ctx, p, FlxIcons.Kind.LOG, s.t("settings.logs"), String.valueOf(logCount), false, v -> cb.onOpenSubPage("logs")));
        g2.addView(FlxUiKit.hairline(ctx, p, 0));
        g2.addView(navRow(ctx, p, FlxIcons.Kind.SETTINGS, s.t("settings.advanced"), "7890", false, v -> cb.onOpenSubPage("advanced")));
        g2.addView(FlxUiKit.hairline(ctx, p, 0));
        g2.addView(navRow(ctx, p, FlxIcons.Kind.INFO, s.t("settings.about"), "v1.0.1", false, v -> cb.onOpenSubPage("about")));
        root.addView(g2);

        return root;
    }

    private static View navRow(
        Context ctx,
        FlxPalette p,
        FlxIcons.Kind icon,
        String title,
        String summary,
        boolean accentBadge,
        View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(FlxUiKit.dp(ctx, 50));
        row.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 12));
        row.setOnClickListener(onClick);

        ImageView ic = new ImageView(ctx);
        ic.setImageDrawable(FlxIcons.create(icon, p.textSecondary, FlxUiKit.dp(ctx, 18)));
        LinearLayout.LayoutParams icLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 18), FlxUiKit.dp(ctx, 18));
        icLp.setMarginEnd(FlxUiKit.dp(ctx, 11));
        ic.setLayoutParams(icLp);
        row.addView(ic);

        TextView label = FlxUiKit.label(ctx, p, title, 14, false);
        label.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(label);

        if (accentBadge) {
            TextView badge = FlxUiKit.tagBadge(ctx, p, summary, true);
            LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            bLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
            badge.setLayoutParams(bLp);
            row.addView(badge);
        } else {
            TextView sum = FlxUiKit.muted(ctx, p, summary, 12);
            sum.setTypeface(Typeface.MONOSPACE);
            sum.setPadding(0, 0, FlxUiKit.dp(ctx, 6), 0);
            row.addView(sum);
        }

        ImageView chev = new ImageView(ctx);
        chev.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, FlxUiKit.dp(ctx, 14)));
        chev.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14)));
        row.addView(chev);
        return row;
    }

    public static String subPageTitle(FlxStrings s, String subId) {
        if ("general".equals(subId)) return s.t("settings.general");
        if ("open_access".equals(subId)) return s.t("settings.open_access");
        if ("permissions".equals(subId)) return s.t("settings.permissions");
        if ("logs".equals(subId)) return s.t("settings.logs");
        if ("advanced".equals(subId)) return s.t("settings.advanced");
        if ("about".equals(subId)) return s.t("settings.about");
        return s.t("settings.title");
    }
}
