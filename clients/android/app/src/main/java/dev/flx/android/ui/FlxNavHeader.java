// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.graphics.Typeface;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Top mobile navigation bar + contextual sub-nav bars matching `flx-design.html` 1:1
 * across all 4 Mobile tabs (`Home | Proxy | Mesh | Settings`) and Settings subpages.
 */
public final class FlxNavHeader {
    private FlxNavHeader() { }

    public static View build(
        Activity act, FlxPalette p, FlxStrings s,
        int currentTab, String proxySubTab, String settingsSubPage,
        String openAccessTab, String logActorFilter, String logSearch,
        String meshOnlineBadge, boolean tabletSidebar, FlxSheets.HeaderActions ha
    ) {
        LinearLayout header = new LinearLayout(act);
        header.setOrientation(LinearLayout.VERTICAL);
        header.setBackgroundColor(p.barChrome());

        LinearLayout bar = new LinearLayout(act);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setMinimumHeight(FlxUiKit.dp(act, 48));
        bar.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 8));

        if (currentTab == 0) {
            if (!tabletSidebar) {
                ImageView logo = new ImageView(act);
                logo.setImageResource(p.isLightSurface
                    ? dev.flx.android.R.drawable.ic_flx_logo_light
                    : dev.flx.android.R.drawable.ic_flx_logo_dark);
                LinearLayout.LayoutParams lLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 24), FlxUiKit.dp(act, 24));
                lLp.setMarginEnd(FlxUiKit.dp(act, 7));
                logo.setLayoutParams(lLp);
                bar.addView(logo);
            }
            TextView brand = FlxUiKit.heading(act, p, tabletSidebar ? s.t("tab.home") : "flx", 18);
            brand.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(brand);
            View plus = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true, ha::onOpenHomePlusMenu);
            plus.setTag("flx_home_plus");
            bar.addView(plus);
        } else if (currentTab == 1) {
            TextView title = FlxUiKit.heading(act, p, s.t("tab.nodes"), 18);
            title.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(title);
            boolean isNodes = !"rules".equals(proxySubTab);
            View plus = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true,
                v -> { if (isNodes) ha.onAddNode(); else ha.onAddRule(); });
            ((LinearLayout.LayoutParams) plus.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            bar.addView(plus);
            if (isNodes) {
                bar.addView(FlxUiKit.groupedActionPill(act, p,
                    new FlxIcons.Kind[]{FlxIcons.Kind.SPEED, FlxIcons.Kind.REFRESH, FlxIcons.Kind.MORE},
                    new View.OnClickListener[]{v -> ha.onPingAll(), v -> ha.onRefreshAll(), ha::onProxyMore}));
            } else {
                bar.addView(FlxUiKit.groupedActionPill(act, p,
                    new FlxIcons.Kind[]{FlxIcons.Kind.PROBE, FlxIcons.Kind.MORE},
                    new View.OnClickListener[]{v -> ha.onToggleRuleProbe(), ha::onRulesGlobalMore}));
            }
        } else if (currentTab == 2) {
            TextView title = FlxUiKit.heading(act, p, s.t("tab.mesh"), 18);
            bar.addView(title);
            TextView badge = FlxUiKit.muted(act, p, "  " + meshOnlineBadge, 11);
            badge.setTypeface(Typeface.MONOSPACE);
            badge.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(badge);
            View scan = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.SCAN, false, v -> ha.onScan("pair"));
            ((LinearLayout.LayoutParams) scan.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            bar.addView(scan);
            bar.addView(FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.PLUS, true, v -> ha.onOpenPairSheet()));
        } else if (settingsSubPage != null && !settingsSubPage.isEmpty()) {
            if (!tabletSidebar) {
                LinearLayout back = new LinearLayout(act);
                back.setOrientation(LinearLayout.HORIZONTAL);
                back.setGravity(Gravity.CENTER_VERTICAL);
                back.setBackground(FlxUiKit.pressableRect(act, android.graphics.Color.TRANSPARENT, 0, 8, !p.isLightSurface, false));
                back.setPaddingRelative(FlxUiKit.dp(act, 2), FlxUiKit.dp(act, 4), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 4));
                back.setOnClickListener(v -> ha.onSettingsBack());
                ImageView bIc = new ImageView(act);
                bIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.BACK, p.textPrimary, FlxUiKit.dp(act, 16)));
                bIc.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 16)));
                back.addView(bIc);
                back.addView(FlxUiKit.label(act, p, s.t("common.back"), 14, false));
                bar.addView(back);
            }

            TextView subTitle = FlxUiKit.heading(act, p, SettingsTabView.subPageTitle(s, settingsSubPage), tabletSidebar ? 18 : 16);
            subTitle.setGravity(tabletSidebar ? Gravity.START : Gravity.CENTER);
            subTitle.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            bar.addView(subTitle);

            if ("permissions".equals(settingsSubPage)) {
                bar.addView(chipBtn(act, p, s.t("set.perm_refresh"), v -> ha.onRefreshPermissions()));
            } else if ("open_access".equals(settingsSubPage)) {
                bar.addView(chipBtn(act, p, s.t("set.oa_logs_btn"), v -> ha.onOpenAiLogs()));
            } else if ("logs".equals(settingsSubPage)) {
                TextView exp = chipBtn(act, p, s.t("set.logs_export"), v -> ha.onExportLogs());
                LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                eLp.setMarginEnd(FlxUiKit.dp(act, 6));
                exp.setLayoutParams(eLp);
                bar.addView(exp);
                bar.addView(FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.MORE, false, ha::onLogsMore));
            } else {
                View spacer = new View(act);
                spacer.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 48), 1));
                bar.addView(spacer);
            }
        } else {
            bar.addView(FlxUiKit.heading(act, p, s.t("settings.title"), 18));
        }
        header.addView(bar);

        if (currentTab == 1) {
            LinearLayout subNav = subNavWrap(act);
            subNav.addView(FlxUiKit.segmentedControl(
                act, p, new String[]{"nodes", "rules"},
                new String[]{s.t("proxy.sub_nodes"), s.t("proxy.sub_rules")},
                proxySubTab, ha::onSelectProxySub
            ), new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
            header.addView(subNav);
        } else if (currentTab == 4 && "open_access".equals(settingsSubPage)) {
            LinearLayout subNav = subNavWrap(act);
            String[] oaKeys = {"connect", "caps", "perms"};
            String[] oaLabels = {s.t("set.oa_tab_connect"), s.t("set.oa_tab_caps"), s.t("set.oa_tab_perms")};
            subNav.addView(FlxUiKit.segmentedControl(act, p, oaKeys, oaLabels, openAccessTab, ha::onSelectOpenAccessTab),
                new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
            header.addView(subNav);
        } else if (currentTab == 4 && "logs".equals(settingsSubPage)) {
            LinearLayout subNav = subNavWrap(act);
            String curLogF = (logActorFilter == null || logActorFilter.isEmpty()) ? "all" : logActorFilter;
            String[] logKeys = {"all", "me", "ai", "error"};
            String[] logLbls = {s.t("set.logs_f_all"), s.t("set.logs_f_me"), s.t("set.logs_f_ai"), s.t("set.logs_f_err")};
            View fb = FlxUiKit.unifiedFilterBar(
                act, p, logActorLabel(s, curLogF),
                anchor -> FlxDropdownPopup.show(anchor, p, logKeys, logLbls, curLogF, false, ha::onLogFilterSelect),
                s.t("set.logs_search"), logSearch, ha::onLogSearchChanged, null, null
            );
            ((LinearLayout.LayoutParams) fb.getLayoutParams()).bottomMargin = 0;
            subNav.addView(fb);
            header.addView(subNav);
        }
        return header;
    }

    private static LinearLayout subNavWrap(Activity act) {
        LinearLayout subNav = new LinearLayout(act);
        subNav.setPadding(FlxUiKit.dp(act, 14), 0, FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 10));
        return subNav;
    }

    private static String logActorLabel(FlxStrings s, String actor) {
        if ("me".equals(actor)) return s.t("set.logs_f_me");
        if ("ai".equals(actor)) return s.t("set.logs_f_ai");
        if ("error".equals(actor)) return s.t("set.logs_f_err");
        return s.t("set.logs_f_all");
    }

    static TextView chipBtn(Activity act, FlxPalette p, String label, View.OnClickListener onClick) {
        TextView btn = FlxUiKit.secondaryButton(act, p, label, onClick);
        btn.setMinHeight(FlxUiKit.dp(act, 28));
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        btn.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4));
        return btn;
    }
}
