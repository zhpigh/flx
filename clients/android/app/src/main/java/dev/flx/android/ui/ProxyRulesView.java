// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.vpn.FlxRoutingEngine;
import dev.flx.android.vpn.FlxRoutingEngine.RouteDecision;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Pixel-faithful `flx-design.html` Mobile Proxy -> Rules sub-tab (`L16471-L16516`):
 * - Unified search/filter bar (`默认规则 v | 搜索规则、地址、应用或节点... | 全部 v`).
 * - Live Domain Match Preview bar when typing a domain (e.g. `google.com`).
 * - Single clean card with human-readable expandable rule rows (`• 直连` / `• 代理` / `• 拦截`)
 *   + pinned bottom `兜底规则` row with locked ON switch.
 * - Clean GeoSite/GeoIP footer row below the card.
 */
public final class ProxyRulesView {
    public interface Callbacks {
        void onProbeDomainChanged(String query);
        void onActionFilterChanged(String actionFilter);
        void onToggleRuleExpand(String ruleId);
        void onOpenAddRuleSheet();
        void onOpenAddRuleWithDomain(String domain);
        void onOpenRuleMenu(UserRule rule);
        void onOpenFallbackMenu();
        void onOpenRuleDbSheet();
        void onAddRule(String matchType, String value, String outbound);
        void onToggleRule(String ruleId);
        void onDeleteRule(String ruleId);
    }

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        FlxRulesAuditStore rulesStore,
        FlxRoutingEngine router,
        String probeQuery,
        String actionFilter,
        Set<String> expandedRules,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        FlxNode active = store.getSelectedNode();
        String activeExit = active != null ? active.name : "proxy";
        rulesStore.syncToRouter(router, activeExit);

        String curAction = (actionFilter == null || actionFilter.isEmpty()) ? "all" : actionFilter;
        String nextAction = "all".equals(curAction) ? "proxy"
            : ("proxy".equals(curAction) ? "direct" : ("direct".equals(curAction) ? "reject" : "all"));
        String actionLabel = actionDisplay(s, curAction);

        root.addView(FlxUiKit.unifiedFilterBar(
            ctx, p,
            s.t("rules.group_default"), null,
            s.t("rules.search_hint"), probeQuery, cb::onProbeDomainChanged,
            actionLabel, v -> cb.onActionFilterChanged(nextAction)
        ));

        // Live Domain Match Preview bar when query looks like a domain or IP
        String cleanProbe = probeQuery == null ? "" : probeQuery.trim();
        if (!cleanProbe.isEmpty() && cleanProbe.contains(".") && !cleanProbe.contains(" ")) {
            RouteDecision dec = router.evaluate(cleanProbe, store.getRoutingMode(), activeExit);
            String hitAction = FlxRoutingEngine.OUTBOUND_DIRECT.equals(dec.outbound) ? "direct"
                : ("reject".equalsIgnoreCase(dec.outbound) ? "reject" : "proxy");
            LinearLayout preview = FlxUiKit.mobCard(ctx, p);
            LinearLayout pr = new LinearLayout(ctx);
            pr.setOrientation(LinearLayout.HORIZONTAL);
            pr.setGravity(Gravity.CENTER_VERTICAL);
            pr.setPadding(FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 9), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 9));

            LinearLayout left = new LinearLayout(ctx);
            left.setOrientation(LinearLayout.VERTICAL);
            left.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            TextView l1 = FlxUiKit.muted(ctx, p, s.t("rules.hit_preview") + " \u00B7 " + cleanProbe, 11);
            l1.setTypeface(Typeface.MONOSPACE);
            l1.setSingleLine(true);
            l1.setEllipsize(TextUtils.TruncateAt.END);
            left.addView(l1);

            View pill = FlxUiKit.ruleActionPill(ctx, p, hitAction, s.t("rules.final_title") + " \u00B7 " + actionDisplay(s, hitAction), null);
            LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            pLp.topMargin = FlxUiKit.dp(ctx, 4);
            pill.setLayoutParams(pLp);
            left.addView(pill);
            pr.addView(left);

            TextView addBtn = FlxUiKit.secondaryButton(ctx, p, s.t("rules.create_rule_short"), v -> cb.onOpenAddRuleWithDomain(cleanProbe));
            addBtn.setMinHeight(FlxUiKit.dp(ctx, 28));
            addBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
            addBtn.setPadding(FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 4));
            pr.addView(addBtn);
            preview.addView(pr);
            root.addView(preview);
        }

        // Single Clean Rules Card (human-readable expandable rules + pinned bottom Fallback Rule)
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        List<UserRule> rules = rulesStore.getRules();
        String qLower = cleanProbe.toLowerCase(Locale.US);
        int shown = 0;

        for (UserRule r : rules) {
            String act = normalizeAction(r.outbound);
            if (!"all".equals(curAction) && !curAction.equals(act)) continue;
            String humanTitle = humanRuleTitle(s, r);
            if (!qLower.isEmpty() && !humanTitle.toLowerCase(Locale.US).contains(qLower)
                && !r.value.toLowerCase(Locale.US).contains(qLower)) {
                continue;
            }
            if (shown > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
            boolean exp = expandedRules != null && expandedRules.contains(r.id);
            card.addView(buildHumanRuleRow(ctx, p, s, r, humanTitle, act, exp, cb));
            shown++;
        }

        if (shown > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
        card.addView(buildFallbackRow(ctx, p, s, rulesStore.getFallbackAction(), cb));
        root.addView(card);

        // Built-in Rule Library Footer Row (ONLY when Default Rules selected)
        LinearLayout footer = new LinearLayout(ctx);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.CENTER_VERTICAL);
        footer.setPadding(FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 6));

        TextView geoTv = FlxUiKit.muted(ctx, p, s.t("rules.geo_footer"), 11);
        geoTv.setSingleLine(true);
        geoTv.setEllipsize(TextUtils.TruncateAt.END);
        geoTv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        footer.addView(geoTv);

        footer.addView(FlxUiKit.ghostAction(ctx, p, s.t("rules.manage"), v -> cb.onOpenRuleDbSheet()));
        footer.addView(FlxUiKit.ghostAction(ctx, p, s.t("rules.check_update"), v ->
            Toast.makeText(ctx, s.t("rules.updated_toast"), Toast.LENGTH_SHORT).show()
        ));
        root.addView(footer);
        return root;
    }

    private static View buildHumanRuleRow(
        Context ctx, FlxPalette p, FlxStrings s, UserRule r,
        String humanTitle, String action, boolean expanded, Callbacks cb
    ) {
        LinearLayout wrap = new LinearLayout(ctx);
        wrap.setOrientation(LinearLayout.VERTICAL);

        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10));
        row.setOnClickListener(v -> cb.onToggleRuleExpand(r.id));

        ImageView chev = new ImageView(ctx);
        chev.setImageDrawable(FlxIcons.create(
            expanded ? FlxIcons.Kind.CHEVRON_DOWN : FlxIcons.Kind.CHEVRON_RIGHT, p.textSecondary, FlxUiKit.dp(ctx, 14)
        ));
        LinearLayout.LayoutParams chLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));
        chLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
        chev.setLayoutParams(chLp);
        row.addView(chev);

        LinearLayout mid = new LinearLayout(ctx);
        mid.setOrientation(LinearLayout.VERTICAL);
        mid.setAlpha(r.enabled ? 1f : 0.45f);
        mid.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));

        TextView title = FlxUiKit.label(ctx, p, humanTitle, 13, false);
        title.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        title.setSingleLine(true);
        title.setEllipsize(TextUtils.TruncateAt.END);
        mid.addView(title);

        String extra = "r-ai".equals(r.id) ? s.t("rules.auto_fast") : null;
        View pill = FlxUiKit.ruleActionPill(ctx, p, action, actionDisplay(s, action), extra);
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        pLp.topMargin = FlxUiKit.dp(ctx, 4);
        pill.setLayoutParams(pLp);
        mid.addView(pill);
        row.addView(mid);

        View sw = FlxUiKit.pillSwitch(ctx, p, r.enabled, true, 0, v -> cb.onToggleRule(r.id));
        ((LinearLayout.LayoutParams) sw.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 6));
        row.addView(sw);

        FrameLayout more = new FrameLayout(ctx);
        more.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 36), FlxUiKit.dp(ctx, 36)));
        ImageView mIc = new ImageView(ctx);
        mIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.MORE, p.textSecondary, FlxUiKit.dp(ctx, 15)));
        mIc.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15), Gravity.CENTER));
        more.addView(mIc);
        more.setOnClickListener(v -> cb.onOpenRuleMenu(r));
        row.addView(more);
        wrap.addView(row);

        if (expanded) {
            LinearLayout expBox = new LinearLayout(ctx);
            expBox.setOrientation(LinearLayout.HORIZONTAL);
            expBox.setGravity(Gravity.CENTER_VERTICAL);
            expBox.setBackgroundColor(p.bgExpand);
            expBox.setPadding(FlxUiKit.dp(ctx, 30), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 9));
            TextView tag = FlxUiKit.tagBadge(ctx, p, s.t("rules.addr_tag"), false);
            LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            tLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
            tag.setLayoutParams(tLp);
            expBox.addView(tag);

            TextView val = FlxUiKit.monoBadge(ctx, p, ruleAddressSummary(r), p.bgCard, p.textPrimary);
            val.setSingleLine(true);
            val.setEllipsize(TextUtils.TruncateAt.END);
            expBox.addView(val);
            wrap.addView(expBox);
        }
        return wrap;
    }

    private static View buildFallbackRow(Context ctx, FlxPalette p, FlxStrings s, String fallbackAct, Callbacks cb) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor(p.bgExpand);
        row.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10));

        ImageView pin = new ImageView(ctx);
        pin.setImageDrawable(FlxIcons.create(FlxIcons.Kind.PIN, p.textMuted, FlxUiKit.dp(ctx, 15)));
        LinearLayout.LayoutParams pinLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15));
        pinLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
        pin.setLayoutParams(pinLp);
        row.addView(pin);

        LinearLayout mid = new LinearLayout(ctx);
        mid.setOrientation(LinearLayout.VERTICAL);
        mid.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));

        TextView title = FlxUiKit.label(ctx, p, s.t("rules.final_title"), 13, false);
        title.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        title.setSingleLine(true);
        title.setEllipsize(TextUtils.TruncateAt.END);
        mid.addView(title);

        String norm = normalizeAction(fallbackAct);
        View pill = FlxUiKit.ruleActionPill(ctx, p, norm, actionDisplay(s, norm), null);
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        pLp.topMargin = FlxUiKit.dp(ctx, 4);
        pill.setLayoutParams(pLp);
        mid.addView(pill);
        row.addView(mid);

        View lockedSw = FlxUiKit.pillSwitch(ctx, p, true, true, 0, null);
        lockedSw.setAlpha(0.42f);
        ((LinearLayout.LayoutParams) lockedSw.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 6));
        row.addView(lockedSw);

        FrameLayout more = new FrameLayout(ctx);
        more.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 36), FlxUiKit.dp(ctx, 36)));
        ImageView mIc = new ImageView(ctx);
        mIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.MORE, p.textSecondary, FlxUiKit.dp(ctx, 15)));
        mIc.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15), Gravity.CENTER));
        more.addView(mIc);
        more.setOnClickListener(v -> cb.onOpenFallbackMenu());
        row.addView(more);
        return row;
    }

    public static String humanRuleTitle(FlxStrings s, UserRule r) {
        if ("r-cn".equals(r.id) || "baidu.com".equalsIgnoreCase(r.value)) return s.t("rules.cn_title");
        if ("r-lan".equals(r.id) || "192.168.0.0/16".equals(r.value)) return s.t("rules.sensitive_title");
        if ("r-ai".equals(r.id) || "openai.com".equalsIgnoreCase(r.value)) return s.t("rules.ai_title");
        if ("r-gh".equals(r.id) || "github.com".equalsIgnoreCase(r.value)) return s.t("rules.github_title");
        return r.value;
    }

    private static String ruleAddressSummary(UserRule r) {
        if ("r-cn".equals(r.id) || "baidu.com".equalsIgnoreCase(r.value)) return "baidu.com, qq.com, taobao.com, GeoSite:CN";
        if ("r-lan".equals(r.id) || "192.168.0.0/16".equals(r.value)) return "192.168.0.0/16, 10.0.0.0/8, 127.0.0.0/8";
        if ("r-ai".equals(r.id) || "openai.com".equalsIgnoreCase(r.value)) return "openai.com, claude.ai, anthropic.com";
        if ("r-gh".equals(r.id) || "github.com".equalsIgnoreCase(r.value)) return "github.com, githubusercontent.com";
        return r.value;
    }

    private static String normalizeAction(String out) {
        if (out == null) return "proxy";
        if ("direct".equalsIgnoreCase(out) || FlxRoutingEngine.OUTBOUND_DIRECT.equalsIgnoreCase(out)) return "direct";
        if ("reject".equalsIgnoreCase(out) || "block".equalsIgnoreCase(out)) return "reject";
        return "proxy";
    }

    private static String actionDisplay(FlxStrings s, String action) {
        if ("direct".equals(action)) return s.t("rules.out_direct");
        if ("reject".equals(action)) return s.t("rules.out_reject");
        if ("proxy".equals(action)) return s.t("rules.out_proxy");
        return s.t("rules.filter_all");
    }

    public static View buildAddRuleSheetContent(
        Context ctx, FlxPalette p, FlxStrings s, String prefillDomain, Callbacks cb, Runnable dismiss
    ) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        final String[] out = {"proxy"};

        EditText valIn = FlxUiKit.inputField(ctx, p, s.t("rules.addr_hint"), prefillDomain == null ? "" : prefillDomain);
        LinearLayout.LayoutParams vLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        vLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        valIn.setLayoutParams(vLp);
        box.addView(valIn);

        LinearLayout outWrap = new LinearLayout(ctx);
        outWrap.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams oLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        oLp.bottomMargin = FlxUiKit.dp(ctx, 12);
        outWrap.setLayoutParams(oLp);
        outWrap.addView(FlxUiKit.segmentedControl(
            ctx, p, new String[]{"proxy", "direct", "reject"},
            new String[]{s.t("rules.out_proxy"), s.t("rules.out_direct"), s.t("rules.out_reject")}, "proxy",
            m -> out[0] = m
        ), new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
        box.addView(outWrap);

        box.addView(FlxUiKit.primaryButton(ctx, p, s.t("common.save"), v -> {
            String raw = valIn.getText().toString().trim();
            if (!raw.isEmpty()) {
                String type = raw.contains("/") ? "ip_cidr" : "domain_suffix";
                cb.onAddRule(type, raw, out[0]);
                dismiss.run();
            }
        }));
        return box;
    }
}
