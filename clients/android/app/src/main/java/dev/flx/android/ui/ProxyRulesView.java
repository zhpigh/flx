// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.vpn.FlxRoutingEngine;
import dev.flx.android.vpn.FlxRoutingEngine.RouteDecision;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import java.util.List;
import java.util.Locale;

/**
 * Pixel-faithful `flx-design.html` Mobile Proxy -> Rules sub-tab:
 * - Unified search / live domain hit-test preview (`FlxRoutingEngine.evaluate`)
 * - Custom rules CRUD (add / toggle / delete)
 * - Default-only `内置规则库` card
 * - Pinned `兜底规则` (`FINAL`) card
 */
public final class ProxyRulesView {
    public interface Callbacks {
        void onProbeDomainChanged(String query);
        void onOpenAddRuleSheet();
        void onAddRule(String matchType, String value, String outbound);
        void onToggleRule(String ruleId);
        void onDeleteRule(String ruleId);
        void onToggleBuiltinCnDirect();
    }

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        FlxRulesAuditStore rulesStore,
        FlxRoutingEngine router,
        String probeQuery,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        FlxNode active = store.getSelectedNode();
        String activeExit = active != null ? active.name : "proxy";
        rulesStore.syncToRouter(router, activeExit);

        // Unified Search & Domain Hit-Test Bar
        LinearLayout bar = new LinearLayout(ctx);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderHairline, 10));
        bar.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 2));
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, FlxUiKit.dp(ctx, 38)
        );
        bLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        bar.setLayoutParams(bLp);

        ImageView searchIc = new ImageView(ctx);
        searchIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.SEARCH, p.textMuted, FlxUiKit.dp(ctx, 15)));
        LinearLayout.LayoutParams siLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15));
        siLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
        searchIc.setLayoutParams(siLp);
        bar.addView(searchIc);

        EditText qInput = new EditText(ctx);
        qInput.setHint(s.t("rules.search_hint"));
        qInput.setText(probeQuery == null ? "" : probeQuery);
        qInput.setTextColor(p.textPrimary);
        qInput.setHintTextColor(p.textMuted);
        qInput.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        qInput.setSingleLine(true);
        qInput.setBackground(null);
        qInput.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f));
        bar.addView(qInput);

        bar.addView(FlxUiKit.ghostAction(ctx, p, s.t("rules.hit_preview"), v ->
            cb.onProbeDomainChanged(qInput.getText().toString().trim())
        ));
        root.addView(bar);

        // Live Domain Hit-Test Preview Card (when user typed a target)
        String cleanProbe = probeQuery == null ? "" : probeQuery.trim();
        if (!cleanProbe.isEmpty() && cleanProbe.contains(".")) {
            RouteDecision dec = router.evaluate(cleanProbe, store.getRoutingMode(), activeExit);
            LinearLayout hitCard = FlxUiKit.mobCard(ctx, p);
            LinearLayout hitRow = new LinearLayout(ctx);
            hitRow.setOrientation(LinearLayout.HORIZONTAL);
            hitRow.setGravity(Gravity.CENTER_VERTICAL);
            hitRow.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));

            LinearLayout hm = new LinearLayout(ctx);
            hm.setOrientation(LinearLayout.VERTICAL);
            hm.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            TextView hostTv = FlxUiKit.heading(ctx, p, dec.canonicalTarget, 13);
            hostTv.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
            hm.addView(hostTv);
            hm.addView(FlxUiKit.muted(ctx, p, dec.matchedLayer + " \u00B7 " + dec.detail, 10));
            hitRow.addView(hm);

            boolean isDirect = FlxRoutingEngine.OUTBOUND_DIRECT.equals(dec.outbound);
            hitRow.addView(FlxUiKit.tagBadge(ctx, p, dec.outbound, !isDirect));
            hitCard.addView(hitRow);
            root.addView(hitCard);
        }

        // Custom Rules Card
        LinearLayout customHdr = HomeTabView.sectionHeader(ctx, p, s.t("rules.custom_title"));
        customHdr.addView(FlxUiKit.ghostAction(ctx, p, "+ " + s.t("rules.add_rule"), v -> cb.onOpenAddRuleSheet()));
        root.addView(customHdr);

        LinearLayout customCard = FlxUiKit.mobCard(ctx, p);
        List<UserRule> rules = rulesStore.getRules();
        String qLower = cleanProbe.toLowerCase(Locale.US);
        int shown = 0;
        for (UserRule r : rules) {
            if (!qLower.isEmpty() && !r.value.toLowerCase(Locale.US).contains(qLower)
                && !r.outbound.toLowerCase(Locale.US).contains(qLower)) {
                continue;
            }
            if (shown > 0) customCard.addView(FlxUiKit.hairline(ctx, p, 0));
            customCard.addView(buildRuleRow(ctx, p, s, r, cb));
            shown++;
        }
        if (shown == 0) {
            LinearLayout empty = new LinearLayout(ctx);
            empty.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 12));
            empty.addView(FlxUiKit.muted(ctx, p, s.t("rules.add_rule"), 12));
            customCard.addView(empty);
        }
        root.addView(customCard);

        // Default-Only Built-in Rule Library Card (`内置规则库`)
        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("rules.builtin_title")));
        LinearLayout builtinCard = FlxUiKit.mobCard(ctx, p);
        boolean cnOn = rulesStore.isBuiltinCnDirectEnabled();
        builtinCard.addView(buildBuiltinRow(ctx, p, s.t("rules.cn_title"), s.t("rules.cn_desc"), cnOn, v -> cb.onToggleBuiltinCnDirect()));
        builtinCard.addView(FlxUiKit.hairline(ctx, p, 0));
        builtinCard.addView(buildStaticRuleRow(ctx, p, s.t("rules.mesh_title"), s.t("rules.out_mesh"), true));
        builtinCard.addView(FlxUiKit.hairline(ctx, p, 0));
        builtinCard.addView(buildStaticRuleRow(ctx, p, s.t("rules.lockout_title"), s.t("rules.out_direct"), true));
        root.addView(builtinCard);

        // Pinned Fallback Rule Card (`兜底规则`)
        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("rules.final_title")));
        LinearLayout finalCard = FlxUiKit.mobCard(ctx, p);
        LinearLayout fRow = new LinearLayout(ctx);
        fRow.setOrientation(LinearLayout.HORIZONTAL);
        fRow.setGravity(Gravity.CENTER_VERTICAL);
        fRow.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 11));

        LinearLayout fm = new LinearLayout(ctx);
        fm.setOrientation(LinearLayout.VERTICAL);
        fm.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        fm.addView(FlxUiKit.heading(ctx, p, s.t("rules.final_title"), 13));
        String fallbackTarget = "global".equals(store.getRoutingMode())
            ? (s.t("home.mode_global") + " \u00B7 " + activeExit)
            : (s.t("home.mode_rule") + " \u00B7 " + activeExit);
        TextView ft = FlxUiKit.muted(ctx, p, fallbackTarget, 11);
        ft.setTypeface(Typeface.MONOSPACE);
        fm.addView(ft);
        fRow.addView(fm);
        fRow.addView(FlxUiKit.tagBadge(ctx, p, s.t("rules.final_badge"), true));
        finalCard.addView(fRow);
        root.addView(finalCard);

        return root;
    }

    private static View buildRuleRow(Context ctx, FlxPalette p, FlxStrings s, UserRule r, Callbacks cb) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));

        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.setAlpha(r.enabled ? 1f : 0.50f);

        TextView val = FlxUiKit.heading(ctx, p, r.value, 13);
        val.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        val.setSingleLine(true);
        val.setEllipsize(TextUtils.TruncateAt.END);
        col.addView(val);
        String matchLbl = "ip_cidr".equals(r.matchType) ? s.t("rules.match_cidr") : s.t("rules.match_domain");
        String outLbl = "direct".equals(r.outbound) ? s.t("rules.out_direct")
            : ("reject".equals(r.outbound) ? s.t("rules.out_reject") : s.t("rules.out_proxy"));
        col.addView(FlxUiKit.muted(ctx, p, matchLbl + " \u00B7 " + outLbl, 10));
        row.addView(col);

        TextView del = FlxUiKit.muted(ctx, p, s.t("common.delete"), 11);
        del.setPadding(FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 4));
        del.setOnClickListener(v -> cb.onDeleteRule(r.id));
        row.addView(del);

        row.addView(FlxUiKit.pillSwitch(ctx, p, r.enabled, true, 0, v -> cb.onToggleRule(r.id)));
        return row;
    }

    private static View buildBuiltinRow(
        Context ctx, FlxPalette p, String title, String desc, boolean on, View.OnClickListener onToggle
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.label(ctx, p, title, 13, false));
        TextView d = FlxUiKit.muted(ctx, p, desc, 10);
        d.setTypeface(Typeface.MONOSPACE);
        col.addView(d);
        row.addView(col);
        row.addView(FlxUiKit.pillSwitch(ctx, p, on, true, 0, onToggle));
        return row;
    }

    private static View buildStaticRuleRow(Context ctx, FlxPalette p, String title, String badge, boolean accent) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        TextView t = FlxUiKit.label(ctx, p, title, 12, false);
        t.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(t);
        row.addView(FlxUiKit.tagBadge(ctx, p, badge, accent));
        return row;
    }

    public static View buildAddRuleSheetContent(Context ctx, FlxPalette p, FlxStrings s, Callbacks cb, Runnable dismiss) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        final String[] state = {"domain_suffix", "proxy"};

        EditText valIn = FlxUiKit.inputField(ctx, p, "openai.com / 10.0.0.0/8", "");
        LinearLayout.LayoutParams vLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        vLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        valIn.setLayoutParams(vLp);
        box.addView(valIn);

        LinearLayout outRow = new LinearLayout(ctx);
        outRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams oLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        oLp.bottomMargin = FlxUiKit.dp(ctx, 12);
        outRow.setLayoutParams(oLp);
        outRow.addView(FlxUiKit.segmentedControl(
            ctx, p, new String[]{"proxy", "direct", "reject"},
            new String[]{s.t("rules.out_proxy"), s.t("rules.out_direct"), s.t("rules.out_reject")}, "proxy",
            m -> state[1] = m
        ), new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
        box.addView(outRow);

        box.addView(FlxUiKit.primaryButton(ctx, p, s.t("common.save"), v -> {
            String raw = valIn.getText().toString().trim();
            if (!raw.isEmpty()) {
                String type = raw.contains("/") ? "ip_cidr" : "domain_suffix";
                cb.onAddRule(type, raw, state[1]);
                dismiss.run();
            }
        }));
        return box;
    }
}
