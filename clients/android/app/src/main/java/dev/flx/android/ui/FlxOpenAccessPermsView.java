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
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);

        String lv = oa.capLevelFilter == null ? "all" : oa.capLevelFilter;
        String lvLabel = "read".equals(lv) ? s.t("oa.lv_read")
            : ("write".equals(lv) ? s.t("oa.lv_write")
            : ("high".equals(lv) ? s.t("oa.lv_high") : s.t("oa.lv_all")));
        String[] lvKeys = {"all", "read", "write", "high"};
        String[] lvLbls = {s.t("oa.lv_all"), s.t("oa.lv_read"), s.t("oa.lv_write"), s.t("oa.lv_high")};

        root.addView(FlxUiKit.unifiedFilterBar(
            act, p, lvLabel, anchor -> FlxDropdownPopup.show(anchor, p, lvKeys, lvLbls, lv, false, k -> { oa.capLevelFilter = k; cb.onStateChanged(); }),
            s.t("oa.cap_search"),
            oa.capSearch, q -> { oa.capSearch = q; cb.onStateChanged(); }, null, null
        ));

        int total = 0, enabled = 0;
        for (CapGroup g : oa.groups) { total += g.items.size(); enabled += g.enabledCount(); }
        TextView sum = FlxUiKit.muted(act, p,
            s.t("oa.cap_sum_a") + oa.groups.size() + s.t("oa.cap_sum_b") + enabled + " / " + total + s.t("oa.cap_sum_c"), 11);
        sum.setPaddingRelative(FlxUiKit.dp(act, 2), 0, 0, FlxUiKit.dp(act, 6));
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
            gRow.setPaddingRelative(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 11));
            gRow.setOnClickListener(v -> {
                if (!expandedCaps.remove(g.id)) expandedCaps.add(g.id);
                cb.onStateChanged();
            });

            LinearLayout col = new LinearLayout(act);
            col.setOrientation(LinearLayout.VERTICAL);
            col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            col.addView(FlxUiKit.heading(act, p, s.localized(g.nameZh, g.nameEn) + "  " + g.enabledCount() + "/" + g.items.size(), 13));
            col.addView(FlxUiKit.muted(act, p, s.localized(g.descZh, g.descEn), 11));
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
                    String title = s.localized(it.titleZh, it.titleEn);
                    String desc = s.localized(it.descZh, it.descEn);
                    if (!q.isEmpty() && !title.toLowerCase(Locale.US).contains(q)
                        && !it.id.toLowerCase(Locale.US).contains(q) && !desc.toLowerCase(Locale.US).contains(q)) continue;
                    card.addView(FlxUiKit.hairline(act, p, 0));
                    card.addView(capItemRow(act, p, s, it, cb));
                }
            }
        }
        root.addView(card);
        return root;
    }

    private static View capItemRow(Activity act, FlxPalette p, FlxStrings s, CapItem it, FlxOpenAccessView.Callbacks cb) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackgroundColor(p.bgExpand);
        row.setPaddingRelative(FlxUiKit.dp(act, 18), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 9));
        LinearLayout col = new LinearLayout(act);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setAlpha(it.enabled ? 1f : 0.55f);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.label(act, p, s.localized(it.titleZh, it.titleEn), 12, false));
        col.addView(FlxUiKit.muted(act, p, s.localized(it.descZh, it.descEn), 11));
        ((LinearLayout.LayoutParams) col.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 8));
        row.addView(col);

        row.addView(riskBadge(act, p, s, it.level));
        View sw = FlxUiKit.pillSwitch(act, p, it.enabled, true, 0, v -> { it.enabled = !it.enabled; cb.onStateChanged(); });
        ((LinearLayout.LayoutParams) sw.getLayoutParams()).setMarginStart(FlxUiKit.dp(act, 8));
        row.addView(sw);
        return row;
    }

    private static View riskBadge(Context ctx, FlxPalette p, FlxStrings s, String lv) {
        int bg = "high".equals(lv) ? p.statusDangerSoft : ("write".equals(lv) ? p.statusAmberSoft : p.bgSubtle);
        int fg = "high".equals(lv) ? p.statusDanger : ("write".equals(lv) ? p.statusAmber : p.textSecondary);
        String txt = "high".equals(lv) ? s.t("oa.lv_high") : ("write".equals(lv) ? s.t("oa.lv_write") : s.t("oa.lv_read"));
        return FlxUiKit.monoBadge(ctx, p, txt, bg, fg);
    }

    static View buildPermsTab(Activity act, FlxPalette p, FlxStrings s, OpenAccessState oa, FlxOpenAccessView.Callbacks cb) {
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);

        root.addView(HomeTabView.sectionHeader(act, p, s.t("oa.global_perm_sec")));
        LinearLayout gCard = FlxUiKit.card(act, p, 12);
        TextView hint = FlxUiKit.muted(act, p, s.t("oa.global_perm_hint"), 11);
        LinearLayout.LayoutParams hLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        hLp.bottomMargin = FlxUiKit.dp(act, 10);
        hint.setLayoutParams(hLp);
        gCard.addView(hint);

        String[][] lvs = {
            {"deny_all", s.t("oa.perm_deny")},
            {"read_only", s.t("oa.perm_read")},
            {"ask_approval", s.t("oa.perm_ask")},
            {"full_access", s.t("oa.perm_full")}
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
        gCard.addView(SettingsDetailView.toggleRow(act, p, s.t("oa.auto_rb_t"), s.t("oa.auto_rb_d"),
            oa.autoRollback, v -> { oa.autoRollback = !oa.autoRollback; cb.onStateChanged(); }));
        root.addView(gCard);

        root.addView(HomeTabView.sectionHeader(act, p, s.t("oa.res_sec")));
        LinearLayout resCard = FlxUiKit.mobCard(act, p);
        for (int i = 0; i < oa.resources.size(); i++) {
            if (i > 0) resCard.addView(FlxUiKit.hairline(act, p, 0));
            resCard.addView(resourceRow(act, p, s, oa.resources.get(i), oa.globalPerm, cb));
        }
        root.addView(resCard);
        return root;
    }

    private static View resourceRow(Activity act, FlxPalette p, FlxStrings s, ResourcePerm rp, String globalPerm, FlxOpenAccessView.Callbacks cb) {
        LinearLayout box = new LinearLayout(act);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));

        LinearLayout top = new LinearLayout(act);
        top.setOrientation(LinearLayout.HORIZONTAL);
        top.setGravity(Gravity.CENTER_VERTICAL);
        String name = s.localized(rp.nameZh, rp.nameEn);
        TextView nm = FlxUiKit.label(act, p, name, 13, false);
        nm.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        top.addView(nm);

        View histBtn = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.HISTORY, false, v -> cb.onJumpToAiLogs(name));
        ((LinearLayout.LayoutParams) histBtn.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
        top.addView(histBtn);

        String[] pKeys = {"inherit", "deny_all", "read_only", "ask_approval", "full_access"};
        String[] pLbls = new String[pKeys.length];
        for (int i = 0; i < pKeys.length; i++) pLbls[i] = permLabel(s, pKeys[i]);
        top.addView(FlxDropdownPopup.caretButton(act, p, permLabel(s, rp.perm), 12, true,
            anchor -> FlxDropdownPopup.show(anchor, p, pKeys, pLbls, rp.perm, true, k -> { rp.perm = k; cb.onStateChanged(); })));
        box.addView(top);

        LinearLayout bot = new LinearLayout(act);
        bot.setOrientation(LinearLayout.HORIZONTAL);
        bot.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        bLp.topMargin = FlxUiKit.dp(act, 5);
        bot.setLayoutParams(bLp);
        TextView kind = FlxUiKit.muted(act, p, s.localized(rp.kindZh, rp.kindEn), 11);
        kind.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        bot.addView(kind);
        String eff = "inherit".equals(rp.perm) ? globalPerm : rp.perm;
        bot.addView(FlxUiKit.muted(act, p, s.t("oa.effective") + permLabel(s, eff), 11));
        box.addView(bot);
        return box;
    }

    private static String permLabel(FlxStrings s, String k) {
        if ("deny_all".equals(k)) return s.t("oa.perm_deny");
        if ("read_only".equals(k)) return s.t("oa.perm_read");
        if ("ask_approval".equals(k)) return s.t("oa.perm_ask");
        if ("full_access".equals(k)) return s.t("oa.perm_full");
        return s.t("oa.perm_inherit");
    }
}
