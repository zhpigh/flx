// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.Context;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.ui.FlxOpenAccessCatalog.OpenAccessState;
import java.util.Set;

/**
 * Pixel-faithful `flx-design.html` Mobile Settings root grouped cards
 * + subpage dispatcher (`general | open_access | permissions | logs | advanced | about`).
 */
public final class SettingsTabView {
    public interface Callbacks {
        void onOpenSubPage(String subId);
        void onSelectLocale(String localeId);
        void onOpenLanguageSheet();
        void onOpenDnsSheet();
        void onSelectTheme(String themeId);
        void onOpenFeedback();
        void onLogFilterChanged(String filter);
        void onLogSearchChanged(String query);
        void onExportLogs();
        void onRefreshPermissions();
        void onOpenPermissionGrant(String permKey);
        void onStateChanged();
    }

    public static View build(
        Activity act,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        FlxRulesAuditStore rulesStore,
        String activeSub,
        String logFilter,
        String logSearch,
        Set<Integer> expandedLogs,
        Set<Integer> undoneLogs,
        V1RuntimeState v1State,
        OpenAccessState oaState,
        Set<String> expandedCaps,
        FlxOpenAccessView.Callbacks oaCb,
        FlxV1Panels.V1Callbacks v1Cb,
        Callbacks cb
    ) {
        if (activeSub != null && !activeSub.isEmpty()) {
            if ("general".equals(activeSub) || "open_access".equals(activeSub) || "permissions".equals(activeSub)) {
                return SettingsDetailView.build(act, p, s, store, activeSub, v1State, oaState, expandedCaps, oaCb, cb);
            }
            return SettingsSubViews.build(act, p, s, store, rulesStore, activeSub, logFilter, logSearch,
                expandedLogs, undoneLogs, v1State, v1Cb, cb);
        }

        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);

        String themeId = store.getThemeId();
        String locId = FlxStrings.normalizePreferenceCode(store.getLocaleId());
        boolean langLoading = FlxStringsExtra.isLoadingLanguagePack();
        String themeLbl = "light".equals(themeId) ? s.t("settings.theme_light")
            : ("dark".equals(themeId) ? s.t("settings.theme_dark") : s.t("settings.theme_system"));
        String langLbl = langLoading ? s.t("settings.lang_loading_short") : s.localeDisplayName(locId);
        String genSummary = langLoading ? langLbl
            : (("system".equals(themeId) && "system".equals(locId))
                ? s.t("settings.theme_system")
                : (themeLbl + " \u00B7 " + langLbl));

        boolean mcpOn = v1State != null && v1State.openAccessHttpEnabled;
        int permGranted = SettingsDetailView.countGrantedPermissions(act);
        int logCount = rulesStore != null ? rulesStore.getLogs().size() : 0;
        boolean zh = s.isZh();
        String permText = permGranted + "/5 " + s.t("set.perm_granted");
        String oaText = mcpOn ? (zh ? "HTTP \u5DF2\u5F00\u542F" : "HTTP On") : (zh ? "\u672A\u5F00\u542F" : "Off");
        String logsText = zh ? (logCount + " \u6761") : String.valueOf(logCount);
        String advText = (zh ? "\u7AEF\u53E3 " : "Port ") + store.getMixedPort();

        // Card 1: General, Open Access, Permissions
        LinearLayout g1 = FlxUiKit.mobCard(act, p);
        g1.addView(navRow(act, p, FlxIcons.Kind.SLIDERS, s.t("settings.general"), genSummary, false, langLoading, v -> cb.onOpenSubPage("general")));
        g1.addView(FlxUiKit.hairline(act, p, 0));
        g1.addView(navRow(act, p, FlxIcons.Kind.TERMINAL, s.t("settings.open_access"), oaText, false, false, v -> cb.onOpenSubPage("open_access")));
        g1.addView(FlxUiKit.hairline(act, p, 0));
        g1.addView(navRow(act, p, FlxIcons.Kind.SHIELD, s.t("settings.permissions"), permText, permGranted == 5, false, v -> cb.onOpenSubPage("permissions")));
        root.addView(g1);

        // Card 2: Activity Logs, Advanced, About
        LinearLayout g2 = FlxUiKit.mobCard(act, p);
        g2.addView(navRow(act, p, FlxIcons.Kind.LOG, s.t("settings.logs"), logsText, false, false, v -> cb.onOpenSubPage("logs")));
        g2.addView(FlxUiKit.hairline(act, p, 0));
        g2.addView(navRow(act, p, FlxIcons.Kind.CODE, s.t("settings.advanced"), advText, false, false, v -> cb.onOpenSubPage("advanced")));
        g2.addView(FlxUiKit.hairline(act, p, 0));
        g2.addView(navRow(act, p, FlxIcons.Kind.INFO, s.t("settings.about"), "v1.0.1", false, false, v -> cb.onOpenSubPage("about")));
        root.addView(g2);

        return root;
    }

    private static View navRow(
        Context ctx, FlxPalette p, FlxIcons.Kind icon, String title,
        String summary, boolean accentBadge, boolean showSpinner, View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(FlxUiKit.dp(ctx, 48));
        row.setBackground(FlxUiKit.pressableRect(ctx, p.bgCard, 0, 0, !p.isLightSurface, false));
        row.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        row.setOnClickListener(onClick);

        ImageView ic = new ImageView(ctx);
        ic.setImageDrawable(FlxIcons.create(icon, p.textSecondary, FlxUiKit.dp(ctx, 17)));
        LinearLayout.LayoutParams icLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 17), FlxUiKit.dp(ctx, 17));
        icLp.setMarginEnd(FlxUiKit.dp(ctx, 11));
        ic.setLayoutParams(icLp);
        row.addView(ic);

        TextView label = FlxUiKit.label(ctx, p, title, 14, false);
        label.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(label);

        if (showSpinner) {
            View sp = FlxUiBars.monochromeSpinner(ctx, p, 14);
            ((LinearLayout.LayoutParams) sp.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 5));
            row.addView(sp);
        }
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
