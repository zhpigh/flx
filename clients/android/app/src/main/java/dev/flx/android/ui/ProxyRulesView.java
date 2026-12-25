// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.vpn.FlxRoutingEngine;
import dev.flx.android.vpn.FlxRoutingEngine.RouteDecision;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * 1:1 `flx-design.html` Mobile Proxy -> Rules sub-tab (`L7645-L7760, L16471-L16516`):
 * - Unified filter bar with real anchored PopupWindow dropdowns for Rule Group & Action Filter.
 * - Toggleable inline 规则命中测试栏 (`输入域名或 IP 测试命中规则...` + `测试` button + green `命中` badge).
 * - Expandable rule rows with wrapping multi-line `FlxFlowLayout` of mono tag chips (NEVER 1 truncated line).
 * - Rule `⋯` 4-item menu (`编辑 / 上移 / 下移 / 删除`), pill tap -> Edit Rule, pinned `兜底规则` with `PIN` icon.
 * - Built-in GeoSite/GeoIP footer row (`管理` -> full Rule DB modal, `检查更新` -> updates version to `(最新)`).
 */
public final class ProxyRulesView {
    public interface Callbacks {
        void onProbeDomainChanged(String query);
        void onProbeBarSubmit(String target);
        void onSelectRuleGroup(String groupId);
        void onOpenRuleGroupSheet();
        void onActionFilterChanged(String actionFilter);
        void onToggleRuleExpand(String ruleId);
        void onOpenAddRuleSheet();
        void onOpenAddRuleWithDomain(String domain);
        void onOpenEditRuleSheet(UserRule rule);
        void onOpenRuleMenu(View anchor, UserRule rule, int index, int total);
        void onOpenFallbackMenu();
        void onOpenRuleDbSheet();
        void onCheckRuleDbUpdate();
        void onAddRule(String matchType, String value, String outbound);
        void onUpdateRule(String id, String matchType, String value, String outbound);
        void onMoveRule(String id, int delta);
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
        V1RuntimeState v1State,
        String searchQuery,
        String actionFilter,
        boolean probeBarOpen,
        String probeTarget,
        Set<String> expandedRules,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);
        boolean zh = s.isZh();

        FlxNode active = store.getSelectedNode();
        String activeExit = active != null ? active.name : "proxy";
        rulesStore.syncToRouter(router, activeExit);

        String curAction = (actionFilter == null || actionFilter.isEmpty()) ? "all" : actionFilter;
        String curGroup = store.getRuleGroupId();
        String groupLbl = resolveRuleGroupDisplay(s, curGroup);
        List<String> rgKeys = new ArrayList<>(), rgLabels = new ArrayList<>();
        rgKeys.add("default"); rgLabels.add(s.t("rules.group_default"));
        rgKeys.add("work_dev"); rgLabels.add(zh ? "\u529E\u516C\u5F00\u53D1" : "Work & Dev");
        if (v1State != null) for (String cg : v1State.customRuleGroups) { rgKeys.add(cg); rgLabels.add(cg); }
        String[] gKeyArr = rgKeys.toArray(new String[0]);
        String[] gLblArr = rgLabels.toArray(new String[0]);
        String[] actKeys = {"all", "proxy", "direct", "reject"};
        String[] actLbls = {s.t("rules.filter_all"), s.t("rules.out_proxy"), s.t("rules.out_direct"), s.t("rules.out_reject")};

        root.addView(FlxUiKit.unifiedFilterBar(
            ctx, p,
            groupLbl, anchor -> FlxDropdownPopup.show(anchor, p, gKeyArr, gLblArr, curGroup, false,
                cb::onSelectRuleGroup, zh ? "+ \u65B0\u5EFA\u89C4\u5219\u7EC4" : "+ New Rule Group", cb::onOpenRuleGroupSheet),
            s.t("rules.search_hint"), searchQuery, cb::onProbeDomainChanged,
            actionDisplay(s, curAction), anchor -> FlxDropdownPopup.show(anchor, p, actKeys, actLbls, curAction, true, cb::onActionFilterChanged)
        ));

        // Toggleable inline Rule Hit Test bar (triggered by top-right PROBE button or ⋯ -> 测试命中)
        String matchedRuleId = null;
        boolean matchedFallback = false;
        String cleanProbe = (probeTarget == null ? "" : probeTarget.trim());
        if (probeBarOpen) {
            LinearLayout pCard = FlxUiKit.mobCard(ctx, p);
            LinearLayout pRow = new LinearLayout(ctx);
            pRow.setOrientation(LinearLayout.HORIZONTAL); pRow.setGravity(Gravity.CENTER_VERTICAL);
            pRow.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8));
            EditText pEt = FlxUiKit.inputField(ctx, p,
                zh ? "\u8F93\u5165\u57DF\u540D\u6216 IP \u6D4B\u8BD5\u547D\u4E2D\u89C4\u5219..." : "Enter domain or IP to test rule hit...", cleanProbe);
            pEt.setMinHeight(FlxUiKit.dp(ctx, 32)); pEt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12); pEt.setImeOptions(EditorInfo.IME_ACTION_DONE);
            LinearLayout.LayoutParams peLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            peLp.setMarginEnd(FlxUiKit.dp(ctx, 8)); pEt.setLayoutParams(peLp);
            pEt.setOnEditorActionListener((v, actId, ev) -> {
                if (actId == EditorInfo.IME_ACTION_DONE || (ev != null && ev.getKeyCode() == KeyEvent.KEYCODE_ENTER)) { cb.onProbeBarSubmit(pEt.getText().toString().trim()); return true; }
                return false;
            });
            pRow.addView(pEt);
            TextView testBtn = FlxUiKit.primaryButton(ctx, p, zh ? "\u6D4B\u8BD5" : "Test", v -> cb.onProbeBarSubmit(pEt.getText().toString().trim()));
            testBtn.setMinHeight(FlxUiKit.dp(ctx, 32)); testBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            testBtn.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 4));
            pRow.addView(testBtn); pCard.addView(pRow);
            if (!cleanProbe.isEmpty()) {
                for (UserRule r : rulesStore.getRules()) if (r.enabled && ruleMatchesTarget(r, cleanProbe)) { matchedRuleId = r.id; break; }
                if (matchedRuleId == null) matchedFallback = true;
                RouteDecision dec = router.evaluate(cleanProbe, store.getRoutingMode(), activeExit);
                String hitAct = FlxRoutingEngine.OUTBOUND_DIRECT.equals(dec.outbound) ? "direct" : ("reject".equalsIgnoreCase(dec.outbound) ? "reject" : "proxy");
                pCard.addView(FlxUiKit.hairline(ctx, p, 0));
                LinearLayout resRow = new LinearLayout(ctx);
                resRow.setOrientation(LinearLayout.HORIZONTAL); resRow.setGravity(Gravity.CENTER_VERTICAL);
                resRow.setPadding(FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 7), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 8));
                TextView resTv = FlxUiKit.muted(ctx, p, cleanProbe + " \u2192 ", 11); resTv.setTypeface(Typeface.MONOSPACE); resRow.addView(resTv);
                resRow.addView(FlxUiKit.ruleActionPill(ctx, p, hitAct, actionDisplay(s, hitAct), null));
                View sp = new View(ctx); sp.setLayoutParams(new LinearLayout.LayoutParams(0, 1, 1f)); resRow.addView(sp);
                resRow.addView(FlxUiKit.ghostAction(ctx, p, s.t("rules.create_rule_short"), v -> cb.onOpenAddRuleWithDomain(cleanProbe)));
                pCard.addView(resRow);
            }
            root.addView(pCard);
        }

        // Single Clean Rules Card
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        List<UserRule> rules = rulesStore.getRules();
        String qLower = searchQuery == null ? "" : searchQuery.trim().toLowerCase(Locale.US);
        int shown = 0;

        for (int i = 0; i < rules.size(); i++) {
            UserRule r = rules.get(i);
            String act = normalizeAction(r.outbound);
            if (!"all".equals(curAction) && !curAction.equals(act)) continue;
            String humanTitle = humanRuleTitle(s, r);
            if (!qLower.isEmpty() && !humanTitle.toLowerCase(Locale.US).contains(qLower)
                && !ruleEntriesJoined(r).toLowerCase(Locale.US).contains(qLower)) {
                continue;
            }
            if (shown > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
            boolean exp = expandedRules != null && expandedRules.contains(r.id);
            boolean hit = r.id.equals(matchedRuleId);
            card.addView(buildHumanRuleRow(ctx, p, s, r, i, rules.size(), humanTitle, act, exp, hit, cb));
            shown++;
        }

        if (shown > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
        card.addView(buildFallbackRow(ctx, p, s, rulesStore.getFallbackAction(), matchedFallback, cb));
        root.addView(card);

        // Built-in Rule Library Footer Row
        LinearLayout footer = new LinearLayout(ctx);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.CENTER_VERTICAL);
        footer.setPadding(FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 2), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 6));

        String geoVer = v1State != null ? v1State.geoVersion : "v2026.12.24";
        String geoText = (zh ? "\u5185\u7F6E\u89C4\u5219\u5E93\uFF08GeoSite / GeoIP\uFF09\u00B7 " : "GeoSite / GeoIP \u00B7 ") + geoVer;
        TextView geoTv = FlxUiKit.muted(ctx, p, geoText, 11);
        geoTv.setSingleLine(true);
        geoTv.setEllipsize(TextUtils.TruncateAt.END);
        geoTv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        footer.addView(geoTv);

        footer.addView(FlxUiKit.ghostAction(ctx, p, s.t("rules.manage"), v -> cb.onOpenRuleDbSheet()));
        footer.addView(FlxUiKit.ghostAction(ctx, p, s.t("rules.check_update"), v -> {
            cb.onCheckRuleDbUpdate();
            Toast.makeText(ctx, s.t("rules.updated_toast"), Toast.LENGTH_SHORT).show();
        }));
        root.addView(footer);
        return root;
    }

    private static View buildHumanRuleRow(
        Context ctx, FlxPalette p, FlxStrings s, UserRule r, int idx, int total,
        String humanTitle, String action, boolean expanded, boolean isHit, Callbacks cb
    ) {
        LinearLayout wrap = new LinearLayout(ctx);
        wrap.setOrientation(LinearLayout.VERTICAL);

        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        if (isHit) row.setBackgroundColor(p.statusSuccessSoft);
        row.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 10));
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

        LinearLayout titleLine = new LinearLayout(ctx);
        titleLine.setOrientation(LinearLayout.HORIZONTAL);
        titleLine.setGravity(Gravity.CENTER_VERTICAL);
        TextView title = FlxUiKit.label(ctx, p, humanTitle, 13, false);
        title.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        title.setSingleLine(true);
        title.setEllipsize(TextUtils.TruncateAt.END);
        titleLine.addView(title);
        if (isHit) {
            TextView hitBadge = FlxUiKit.tagBadge(ctx, p, s.isZh() ? "\u547D\u4E2D" : "Hit", true);
            LinearLayout.LayoutParams hbLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
            hbLp.setMarginStart(FlxUiKit.dp(ctx, 6));
            hitBadge.setLayoutParams(hbLp);
            titleLine.addView(hitBadge);
        }
        mid.addView(titleLine);

        String extra = "r-ai".equals(r.id) ? s.t("rules.auto_fast") : null;
        View pill = FlxUiKit.ruleActionPill(ctx, p, action, actionDisplay(s, action), extra);
        pill.setOnClickListener(v -> cb.onOpenEditRuleSheet(r));
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        pLp.topMargin = FlxUiKit.dp(ctx, 4);
        pill.setLayoutParams(pLp);
        mid.addView(pill);
        row.addView(mid);

        View sw = FlxUiKit.pillSwitch(ctx, p, r.enabled, true, 0, v -> cb.onToggleRule(r.id));
        ((LinearLayout.LayoutParams) sw.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 4));
        row.addView(sw);

        FrameLayout more = new FrameLayout(ctx);
        more.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 32), FlxUiKit.dp(ctx, 32)));
        ImageView mIc = new ImageView(ctx);
        mIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.MORE, p.textSecondary, FlxUiKit.dp(ctx, 15)));
        mIc.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15), Gravity.CENTER));
        more.addView(mIc);
        more.setOnClickListener(v -> cb.onOpenRuleMenu(v, r, idx, total));
        row.addView(more);
        wrap.addView(row);

        if (expanded) {
            LinearLayout expBox = new LinearLayout(ctx);
            expBox.setOrientation(LinearLayout.HORIZONTAL); expBox.setGravity(Gravity.TOP); expBox.setBackgroundColor(p.bgExpand);
            expBox.setPadding(FlxUiKit.dp(ctx, 30), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
            TextView tag = FlxUiKit.tagBadge(ctx, p, s.t("rules.addr_tag"), false);
            LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
            tLp.setMarginEnd(FlxUiKit.dp(ctx, 8)); tLp.topMargin = FlxUiKit.dp(ctx, 1); tag.setLayoutParams(tLp);
            expBox.addView(tag);
            FlxFlowLayout flow = new FlxFlowLayout(ctx, 6, 6);
            flow.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            for (String chipText : ruleEntriesList(r)) {
                TextView chip = FlxUiKit.monoBadge(ctx, p, chipText, p.bgCard, p.textPrimary);
                chip.setSingleLine(true); chip.setEllipsize(TextUtils.TruncateAt.END); flow.addView(chip);
            }
            expBox.addView(flow); wrap.addView(expBox);
        }
        return wrap;
    }

    private static View buildFallbackRow(Context ctx, FlxPalette p, FlxStrings s, String fallbackAct, boolean isHit, Callbacks cb) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL); row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor(isHit ? p.statusSuccessSoft : p.bgExpand);
        row.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 10));
        ImageView pin = new ImageView(ctx);
        pin.setImageDrawable(FlxIcons.create(FlxIcons.Kind.PIN, p.textMuted, FlxUiKit.dp(ctx, 15)));
        LinearLayout.LayoutParams pinLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15));
        pinLp.setMarginEnd(FlxUiKit.dp(ctx, 6)); pin.setLayoutParams(pinLp); row.addView(pin);
        LinearLayout mid = new LinearLayout(ctx); mid.setOrientation(LinearLayout.VERTICAL);
        mid.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        LinearLayout tLine = new LinearLayout(ctx); tLine.setOrientation(LinearLayout.HORIZONTAL); tLine.setGravity(Gravity.CENTER_VERTICAL);
        TextView title = FlxUiKit.label(ctx, p, s.t("rules.final_title"), 13, false);
        title.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL)); tLine.addView(title);
        if (isHit) {
            TextView hb = FlxUiKit.tagBadge(ctx, p, s.isZh() ? "\u547D\u4E2D" : "Hit", true);
            LinearLayout.LayoutParams hbLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
            hbLp.setMarginStart(FlxUiKit.dp(ctx, 6)); hb.setLayoutParams(hbLp); tLine.addView(hb);
        }
        mid.addView(tLine);
        String norm = normalizeAction(fallbackAct);
        View pill = FlxUiKit.ruleActionPill(ctx, p, norm, actionDisplay(s, norm), null);
        pill.setOnClickListener(v -> cb.onOpenFallbackMenu());
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        pLp.topMargin = FlxUiKit.dp(ctx, 4); pill.setLayoutParams(pLp); mid.addView(pill); row.addView(mid);
        View lockedSw = FlxUiKit.pillSwitch(ctx, p, true, true, 0, null);
        lockedSw.setAlpha(0.42f); ((LinearLayout.LayoutParams) lockedSw.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 4)); row.addView(lockedSw);
        FrameLayout more = new FrameLayout(ctx); more.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 32), FlxUiKit.dp(ctx, 32)));
        ImageView mIc = new ImageView(ctx); mIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.MORE, p.textSecondary, FlxUiKit.dp(ctx, 15)));
        mIc.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15), Gravity.CENTER));
        more.addView(mIc); more.setOnClickListener(v -> cb.onOpenFallbackMenu()); row.addView(more);
        return row;
    }

    public static String humanRuleTitle(FlxStrings s, UserRule r) {
        if ("r-cn".equals(r.id)) return s.t("rules.cn_title");
        if ("r-lan".equals(r.id)) return s.t("rules.sensitive_title");
        if ("r-ai".equals(r.id)) return s.t("rules.ai_title");
        if ("r-gh".equals(r.id)) return s.t("rules.github_title");
        return r.value;
    }

    static List<String> ruleEntriesList(UserRule r) {
        if ("r-cn".equals(r.id) && "baidu.com".equalsIgnoreCase(r.value)) {
            return Arrays.asList("GeoSite:CN", "GeoIP:CN", "*.baidu.com", "*.qq.com", "*.taobao.com", "*.alipay.com");
        }
        if ("r-lan".equals(r.id) && "192.168.0.0/16".equals(r.value)) {
            return Arrays.asList("192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12", "127.0.0.0/8", "*.local");
        }
        if ("r-ai".equals(r.id) && "openai.com".equalsIgnoreCase(r.value)) {
            return Arrays.asList("*.openai.com", "*.chatgpt.com", "*.anthropic.com", "*.claude.ai", "*.googleapis.com");
        }
        if ("r-gh".equals(r.id) && "github.com".equalsIgnoreCase(r.value)) {
            return Arrays.asList("*.github.com", "*.githubusercontent.com", "*.githubassets.com", "gist.github.com");
        }
        List<String> out = new ArrayList<>();
        for (String part : (r.value == null ? "" : r.value).split("[,\\n]+")) {
            String t = part.trim();
            if (!t.isEmpty()) out.add(t);
        }
        if (out.isEmpty()) out.add(r.value == null ? "" : r.value);
        return out;
    }

    static String ruleEntriesJoined(UserRule r) {
        return TextUtils.join(", ", ruleEntriesList(r));
    }

    private static boolean ruleMatchesTarget(UserRule r, String target) {
        String t = target.toLowerCase(Locale.US);
        for (String entry : ruleEntriesList(r)) {
            String e = entry.toLowerCase(Locale.US).replace("*.", "");
            if (e.isEmpty() || e.startsWith("geosite:") || e.startsWith("geoip:")) continue;
            if (t.equals(e) || t.endsWith("." + e) || t.startsWith(e.split("/")[0])) return true;
        }
        return false;
    }

    private static String resolveRuleGroupDisplay(FlxStrings s, String groupId) {
        if (groupId == null || groupId.isEmpty() || "default".equals(groupId)) return s.t("rules.group_default");
        if ("work_dev".equals(groupId)) return s.isZh() ? "\u529E\u516C\u5F00\u53D1" : "Work & Dev";
        if ("cn_lite".equals(groupId)) return s.isZh() ? "\u7CBE\u7B80\u5206\u6D41" : "Lite Split";
        return groupId;
    }

    static String normalizeAction(String out) {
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
}
