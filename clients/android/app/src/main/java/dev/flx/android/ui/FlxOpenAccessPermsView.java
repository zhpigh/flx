// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.Context;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.ui.FlxOpenAccessCatalog.CapGroup;
import dev.flx.android.ui.FlxOpenAccessCatalog.CapItem;
import dev.flx.android.ui.FlxOpenAccessCatalog.OpenAccessState;
import dev.flx.android.ui.FlxOpenAccessCatalog.ResourcePerm;
import java.util.Locale;
import java.util.Set;

/**
 * Open Access `能力` (Capabilities) and `权限` (Permissions) tabs split out of
 * `FlxOpenAccessView` to keep every file strictly under 400 lines.
 */
final class FlxOpenAccessPermsView {
    private FlxOpenAccessPermsView() { }

    static View buildCapsTab(
        Activity act, FlxPalette p, FlxStrings s, OpenAccessState oa,
        Set<String> expandedCaps, FlxOpenAccessView.Callbacks cb
    ) {
        boolean zh = s.isZh();
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);

        String lv = oa.capLevelFilter == null ? "all" : oa.capLevelFilter;
        String nextLv = "all".equals(lv) ? "read" : ("read".equals(lv) ? "write" : ("write".equals(lv) ? "high" : "all"));
        String lvLabel = "read".equals(lv) ? (zh ? "\u8BFB" : "Read")
            : ("write".equals(lv) ? (zh ? "\u5199" : "Write")
            : ("high".equals(lv) ? (zh ? "\u5371" : "High") : (zh ? "\u5168\u90E8" : "All")));

        root.addView(FlxUiKit.unifiedFilterBar(
            act, p, lvLabel, v -> { oa.capLevelFilter = nextLv; cb.onStateChanged(); },
            zh ? "\u641C\u7D22\u80FD\u529B\u3001\u63A5\u53E3\u540D\u6216\u7528\u9014..." : "Search capabilities...",
            oa.capSearch, q -> { oa.capSearch = q; cb.onStateChanged(); }, null, null
        ));

        int total = 0, enabled = 0;
        for (CapGroup g : oa.groups) { total += g.items.size(); enabled += g.enabledCount(); }
        TextView sum = FlxUiKit.muted(act, p, zh
            ? ("\u5171 " + oa.groups.size() + " \u7EC4\u80FD\u529B \u00B7 \u5DF2\u5F00\u542F " + enabled + " / " + total + " \u9879")
            : (oa.groups.size() + " groups \u00B7 " + enabled + " / " + total + " enabled"), 11);
        sum.setPadding(FlxUiKit.dp(act, 2), 0, 0, FlxUiKit.dp(act, 6));
        root.addView(sum);

        String q = oa.capSearch == null ? "" : oa.capSearch.trim().toLowerCase(Locale.US);
        LinearLayout card = FlxUiKit.mobCard(act, p);
        int shownGroups = 0;
        for (CapGroup g : oa.groups) {
            if (shownGroups > 0) card.addView(FlxUiKit.hairline(act, p, 0));
            shownGroups++;
            boolean exp = expandedCaps.contains(g.id) || !q.isEmpty() || !"all".equals(lv);

            LinearLayout gRow = new LinearLayout(act);
            gRow.setOrientation(LinearLayout.HORIZONTAL);
            gRow.setGravity(Gravity.CENTER_VERTICAL);
            gRow.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 11));
            gRow.setOnClickListener(v -> {
                if (!expandedCaps.remove(g.id)) expandedCaps.add(g.id);
                cb.onStateChanged();
            });

            LinearLayout col = new LinearLayout(act);
            col.setOrientation(LinearLayout.VERTICAL);
            col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            col.addView(FlxUiKit.heading(act, p, (zh ? g.nameZh : g.nameEn) + "  " + g.enabledCount() + "/" + g.items.size(), 13));
            col.addView(FlxUiKit.muted(act, p, zh ? g.descZh : g.descEn, 11));
            ((LinearLayout.LayoutParams) col.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 8));
            gRow.addView(col);

            gRow.addView(FlxUiKit.pillSwitch(act, p, g.enabledCount() > 0, true, 0, v -> {
                boolean next = g.enabledCount() == 0;
                for (CapItem it : g.items) it.enabled = next;
                cb.onStateChanged();
            }));
            ImageView ch = new ImageView(act);
            ch.setImageDrawable(FlxIcons.create(exp ? FlxIcons.Kind.CHEVRON_DOWN : FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, FlxUiKit.dp(act, 14)));
            LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 14));
            cLp.setMarginStart(FlxUiKit.dp(act, 8));
            ch.setLayoutParams(cLp);
            gRow.addView(ch);
            card.addView(gRow);

            if (exp) {
                for (CapItem it : g.items) {
                    if (!"all".equals(lv) && !lv.equals(it.level)) continue;
                    String title = zh ? it.titleZh : it.titleEn;
                    String desc = zh ? it.descZh : it.descEn;
                    if (!q.isEmpty() && !title.toLowerCase(Locale.US).contains(q)
                        && !it.id.toLowerCase(Locale.US).contains(q) && !desc.toLowerCase(Locale.US).contains(q)) continue;
                    card.addView(FlxUiKit.hairline(act, p, 0));
                    card.addView(capItemRow(act, p, zh, it, cb));
                }
            }
        }
        root.addView(card);
        return root;
    }

    private static View capItemRow(Activity act, FlxPalette p, boolean zh, CapItem it, FlxOpenAccessView.Callbacks cb) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor(p.bgExpand);
        row.setPadding(FlxUiKit.dp(act, 18), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 9));
        LinearLayout col = new LinearLayout(act);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setAlpha(it.enabled ? 1f : 0.55f);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.label(act, p, zh ? it.titleZh : it.titleEn, 12, false));
        col.addView(FlxUiKit.muted(act, p, zh ? it.descZh : it.descEn, 11));
        ((LinearLayout.LayoutParams) col.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 8));
        row.addView(col);

        row.addView(riskBadge(act, p, zh, it.level));
        View sw = FlxUiKit.pillSwitch(act, p, it.enabled, true, 0, v -> { it.enabled = !it.enabled; cb.onStateChanged(); });
        ((LinearLayout.LayoutParams) sw.getLayoutParams()).setMarginStart(FlxUiKit.dp(act, 8));
        row.addView(sw);
        return row;
    }

    private static View riskBadge(Context ctx, FlxPalette p, boolean zh, String lv) {
        int bg = "high".equals(lv) ? p.statusDangerSoft : ("write".equals(lv) ? p.statusAmberSoft : p.bgSubtle);
        int fg = "high".equals(lv) ? p.statusDanger : ("write".equals(lv) ? p.statusAmber : p.textSecondary);
        String txt = "high".equals(lv) ? (zh ? "\u5371" : "H") : ("write".equals(lv) ? (zh ? "\u5199" : "W") : (zh ? "\u8BFB" : "R"));
        return FlxUiKit.monoBadge(ctx, p, txt, bg, fg);
    }

    static View buildPermsTab(Activity act, FlxPalette p, FlxStrings s, OpenAccessState oa, FlxOpenAccessView.Callbacks cb) {
        boolean zh = s.isZh();
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);

        root.addView(HomeTabView.sectionHeader(act, p, zh ? "\u5168\u5C40\u9ED8\u8BA4\u6743\u9650" : "Global Default Permission"));
        LinearLayout gCard = FlxUiKit.card(act, p, 12);
        TextView hint = FlxUiKit.muted(act, p, zh
            ? "\u8BBE\u4E3A\u300C\u8DDF\u968F\u5168\u5C40\u300D\u7684\u8D44\u6E90\u4F7F\u7528\u6B64\u9ED8\u8BA4\u503C\uFF1B\u53EF\u5728\u4E0B\u65B9\u8BBF\u95EE\u63A7\u5236\u4E2D\u5355\u72EC\u8986\u76D6\u3002"
            : "Resources set to Inherit use this default level.", 11);
        LinearLayout.LayoutParams hLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        hLp.bottomMargin = FlxUiKit.dp(act, 10);
        hint.setLayoutParams(hLp);
        gCard.addView(hint);

        String[][] lvs = {
            {"deny_all", zh ? "\u5B8C\u5168\u7981\u6B62" : "Deny All"},
            {"read_only", zh ? "\u53EA\u8BFB\u6743\u9650" : "Read Only"},
            {"ask_approval", zh ? "\u8BF7\u6C42\u6279\u51C6" : "Ask Approval"},
            {"full_access", zh ? "\u5B8C\u5168\u8BBF\u95EE" : "Full Access"}
        };
        for (int r = 0; r < 2; r++) {
            LinearLayout row = new LinearLayout(act);
            row.setOrientation(LinearLayout.HORIZONTAL);
            if (r == 0) {
                LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                rLp.bottomMargin = FlxUiKit.dp(act, 8);
                row.setLayoutParams(rLp);
            }
            for (int c = 0; c < 2; c++) {
                final String k = lvs[r * 2 + c][0];
                boolean sel = k.equals(oa.globalPerm);
                TextView btn = new TextView(act);
                btn.setText((sel ? "\u25CF " : "\u25CB ") + lvs[r * 2 + c][1]);
                btn.setGravity(Gravity.CENTER);
                btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
                btn.setTextColor(sel ? p.textPrimary : p.textSecondary);
                btn.setBackground(FlxUiKit.roundedRect(act, sel ? p.bgSidebarActive : p.bgCard, sel ? p.textPrimary : p.borderHairline, 8));
                btn.setMinHeight(FlxUiKit.dp(act, 36));
                LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
                if (c == 0) bLp.setMarginEnd(FlxUiKit.dp(act, 8));
                btn.setLayoutParams(bLp);
                btn.setOnClickListener(v -> { oa.globalPerm = k; cb.onStateChanged(); });
                row.addView(btn);
            }
            gCard.addView(row);
        }

        gCard.addView(FlxUiKit.hairline(act, p, 10));
        gCard.addView(SettingsDetailView.toggleRow(act, p,
            zh ? "\u9AD8\u5371\u7F51\u7EDC\u53D8\u66F4\u9632\u81EA\u9501\u56DE\u6EDA" : "10s Anti-Lockout Auto Rollback",
            zh ? "\u5916\u90E8 AI \u4FEE\u6539 VPN \u901A\u9053\u6216\u5206\u6D41\u89C4\u5219\u540E\uFF0C10 \u79D2\u5185\u672A\u786E\u8BA4\u81EA\u52A8\u6062\u590D\u539F\u72B6"
               : "Auto-revert unconfirmed AI VPN/route mutations after 10 seconds",
            oa.autoRollback, v -> { oa.autoRollback = !oa.autoRollback; cb.onStateChanged(); }));
        root.addView(gCard);

        root.addView(HomeTabView.sectionHeader(act, p, zh ? "\u8D44\u6E90\u8BBF\u95EE\u63A7\u5236" : "Resource Access Control"));
        LinearLayout resCard = FlxUiKit.mobCard(act, p);
        for (int i = 0; i < oa.resources.size(); i++) {
            if (i > 0) resCard.addView(FlxUiKit.hairline(act, p, 0));
            resCard.addView(resourceRow(act, p, zh, oa.resources.get(i), oa.globalPerm, cb));
        }
        root.addView(resCard);
        return root;
    }

    private static View resourceRow(Activity act, FlxPalette p, boolean zh, ResourcePerm rp, String globalPerm, FlxOpenAccessView.Callbacks cb) {
        LinearLayout box = new LinearLayout(act);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));

        LinearLayout top = new LinearLayout(act);
        top.setOrientation(LinearLayout.HORIZONTAL);
        top.setGravity(Gravity.CENTER_VERTICAL);
        String name = zh ? rp.nameZh : rp.nameEn;
        TextView nm = FlxUiKit.label(act, p, name, 13, false);
        nm.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        top.addView(nm);

        View histBtn = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.HISTORY, false, v -> cb.onJumpToAiLogs(name));
        ((LinearLayout.LayoutParams) histBtn.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
        top.addView(histBtn);

        top.addView(FlxNavHeader.chipBtn(act, p, permLabel(zh, rp.perm) + " \u25BE", v -> {
            String[] keys = {"inherit", "deny_all", "read_only", "ask_approval", "full_access"};
            String[] lbls = new String[keys.length];
            Runnable[] acts = new Runnable[keys.length];
            for (int i = 0; i < keys.length; i++) {
                final String k = keys[i];
                lbls[i] = permLabel(zh, k);
                acts[i] = () -> { rp.perm = k; cb.onStateChanged(); };
            }
            FlxSheets.showActionMenu(act, p, name, lbls, acts);
        }));
        box.addView(top);

        LinearLayout bot = new LinearLayout(act);
        bot.setOrientation(LinearLayout.HORIZONTAL);
        bot.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        bLp.topMargin = FlxUiKit.dp(act, 5);
        bot.setLayoutParams(bLp);
        TextView kind = FlxUiKit.muted(act, p, zh ? rp.kindZh : rp.kindEn, 11);
        kind.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        bot.addView(kind);
        String eff = "inherit".equals(rp.perm) ? globalPerm : rp.perm;
        bot.addView(FlxUiKit.muted(act, p, (zh ? "\u751F\u6548\uFF1A" : "Effective: ") + permLabel(zh, eff), 11));
        box.addView(bot);
        return box;
    }

    private static String permLabel(boolean zh, String k) {
        if ("deny_all".equals(k)) return zh ? "\u5B8C\u5168\u7981\u6B62" : "Deny All";
        if ("read_only".equals(k)) return zh ? "\u53EA\u8BFB\u6743\u9650" : "Read Only";
        if ("ask_approval".equals(k)) return zh ? "\u8BF7\u6C42\u6279\u51C6" : "Ask Approval";
        if ("full_access".equals(k)) return zh ? "\u5B8C\u5168\u8BBF\u95EE" : "Full Access";
        return zh ? "\u8DDF\u968F\u5168\u5C40" : "Inherit";
    }
}
