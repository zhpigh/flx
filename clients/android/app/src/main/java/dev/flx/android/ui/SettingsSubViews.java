// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Typeface;
import android.text.InputType;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxRulesAuditStore.AuditEntry;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Drilled-in Settings subpages (`logs`, `advanced`, `about`) matching confirmed `flx-design.html`
 * Mobile single-row alignment (no stranded controls or off-screen clipping on 320-360dp).
 */
public final class SettingsSubViews {
    public static View build(
        Activity act,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        FlxRulesAuditStore rulesStore,
        String subId,
        String logFilter,
        String logSearch,
        Set<Integer> expandedLogs,
        Set<Integer> undoneLogs,
        V1RuntimeState st,
        FlxV1Panels.V1Callbacks v1Cb,
        SettingsTabView.Callbacks cb
    ) {
        if ("logs".equals(subId)) return buildLogs(act, p, s, rulesStore, logFilter, logSearch, expandedLogs, undoneLogs, cb);
        if ("advanced".equals(subId)) return buildAdvanced(act, p, s, store, v1Cb, cb);
        return SettingsAboutView.build(act, p, s, cb);
    }

    private static View buildLogs(
        Context ctx, FlxPalette p, FlxStrings s, FlxRulesAuditStore rulesStore,
        String activeFilter, String searchQuery, Set<Integer> expandedLogs, Set<Integer> undoneLogs,
        SettingsTabView.Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        String cur = (activeFilter == null || activeFilter.isEmpty()) ? "all" : activeFilter;
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        List<AuditEntry> logs = rulesStore != null ? rulesStore.getLogs() : Collections.emptyList();
        String q = searchQuery == null ? "" : searchQuery.trim().toLowerCase(Locale.US);
        int shown = 0;

        for (int i = 0; i < logs.size(); i++) {
            AuditEntry e = logs.get(i);
            if (!matchesActorFilter(cur, e.actor)) continue;
            String title = humanizeLogTitle(s, e);
            String source = humanizeLogSource(s, e);
            if (!q.isEmpty() && !title.toLowerCase(Locale.US).contains(q)
                && !source.toLowerCase(Locale.US).contains(q)
                && !e.detail.toLowerCase(Locale.US).contains(q)) continue;
            if (shown > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
            final int idx = i;
            boolean exp = expandedLogs != null && expandedLogs.contains(idx);
            boolean undone = undoneLogs != null && undoneLogs.contains(idx);
            card.addView(logEntryRow(ctx, p, s, e, title, source, exp, undone,
                v -> { if (expandedLogs != null && !expandedLogs.remove(idx)) expandedLogs.add(idx); cb.onStateChanged(); },
                v -> {
                    if (undoneLogs != null) undoneLogs.add(idx);
                    Toast.makeText(ctx, s.t("common.undone") + ": " + title, Toast.LENGTH_SHORT).show();
                    cb.onStateChanged();
                }));
            shown++;
        }
        if (shown == 0) {
            LinearLayout empty = new LinearLayout(ctx);
            empty.setGravity(Gravity.CENTER);
            empty.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 22), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 22));
            empty.addView(FlxUiKit.muted(ctx, p, s.t("set.logs_empty"), 12));
            card.addView(empty);
        }
        root.addView(card);
        return root;
    }

    public static boolean matchesActorFilter(String filter, String actor) {
        if ("all".equals(filter)) return true;
        if ("error".equals(filter)) return "error".equals(actor) || "fail".equals(actor) || "high".equals(actor);
        if ("me".equals(filter)) return "me".equals(actor) || "system".equals(actor);
        return filter.equals(actor);
    }

    private static View logEntryRow(
        Context ctx, FlxPalette p, FlxStrings s, AuditEntry e,
        String title, String source, boolean expanded, boolean undone,
        View.OnClickListener onToggleExpand, View.OnClickListener onUndo
    ) {
        LinearLayout wrap = new LinearLayout(ctx);
        wrap.setOrientation(LinearLayout.VERTICAL);

        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 11));
        row.setOnClickListener(onToggleExpand);

        FlxIcons.Kind ic = "ai".equals(e.actor) ? FlxIcons.Kind.AI_SPARK
            : (("fail".equals(e.actor) || "error".equals(e.actor) || "high".equals(e.actor))
                ? FlxIcons.Kind.WARN : FlxIcons.Kind.USER);
        int icCol = ("fail".equals(e.actor) || "error".equals(e.actor)) ? p.statusAmber : p.textSecondary;
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(ic, icCol, FlxUiKit.dp(ctx, 15)));
        LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 15), FlxUiKit.dp(ctx, 15));
        ilp.setMarginEnd(FlxUiKit.dp(ctx, 10));
        iv.setLayoutParams(ilp);
        row.addView(iv);

        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        TextView tTv = FlxUiKit.heading(ctx, p, title, 13);
        tTv.setSingleLine(true);
        tTv.setEllipsize(TextUtils.TruncateAt.END);
        col.addView(tTv);
        TextView m = FlxUiKit.muted(ctx, p, e.time + " \u00B7 " + source, 11);
        m.setTypeface(Typeface.MONOSPACE);
        col.addView(m);
        ((LinearLayout.LayoutParams) col.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 8));
        row.addView(col);

        // Right-aligned [Undo] > on the SAME row (never stranded on a separate line!)
        boolean undoable = !"ffi.probe".equals(e.action);
        if (undoable) {
            if (undone) {
                TextView tag = FlxUiKit.tagBadge(ctx, p, s.t("common.undone"), false);
                LinearLayout.LayoutParams uLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                uLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
                tag.setLayoutParams(uLp);
                row.addView(tag);
            } else {
                TextView uBtn = smallBtn(ctx, p, s.t("common.undo"), onUndo);
                uBtn.setMinHeight(FlxUiKit.dp(ctx, 24));
                uBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
                uBtn.setPadding(FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 3), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 3));
                ((LinearLayout.LayoutParams) uBtn.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 6));
                row.addView(uBtn);
            }
        }
        ImageView ch = new ImageView(ctx);
        ch.setImageDrawable(FlxIcons.create(
            expanded ? FlxIcons.Kind.CHEVRON_DOWN : FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, FlxUiKit.dp(ctx, 14)
        ));
        ch.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14)));
        row.addView(ch);
        wrap.addView(row);

        if (expanded) {
            LinearLayout expBox = new LinearLayout(ctx);
            expBox.setOrientation(LinearLayout.VERTICAL);
            expBox.setBackground(FlxUiKit.roundedRect(ctx, p.bgExpand, p.borderHairline, 8));
            expBox.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8));
            LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            eLp.setMargins(FlxUiKit.dp(ctx, 36), 0, FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
            expBox.setLayoutParams(eLp);
            boolean zh = s.isZh();
            expBox.addView(FlxUiKit.muted(ctx, p, (zh ? "\u53D8\u66F4\u8BE6\u60C5\uFF1A" : "Detail: ") + humanizeLogDetail(s, e), 11));
            wrap.addView(expBox);
        }
        return wrap;
    }

    private static String humanizeLogTitle(FlxStrings s, AuditEntry e) {
        boolean zh = s.isZh();
        if ("ffi.probe".equals(e.action)) return zh ? "\u6838\u5FC3\u5F15\u64CE\u5DF2\u5C31\u7EEA" : "Core engine ready";
        if ("theme.set".equals(e.action)) return zh ? "\u5207\u6362\u5916\u89C2\u4E3B\u9898" : "Changed appearance theme";
        if ("locale.set".equals(e.action)) return zh ? "\u5207\u6362\u754C\u9762\u8BED\u8A00" : "Changed display language";
        if ("mode.set".equals(e.action)) return zh ? "\u5207\u6362\u4EE3\u7406\u6A21\u5F0F" : "Changed proxy mode";
        if ("nodes.import".equals(e.action)) return zh ? "\u5BFC\u5165\u8BA2\u9605\u6216\u8282\u70B9" : "Imported subscription or nodes";
        if ("node.select".equals(e.action)) return zh ? "\u5207\u6362\u51FA\u53E3\u8282\u70B9" : "Switched exit node";
        if ("node.remove".equals(e.action)) return zh ? "\u79FB\u9664\u4EE3\u7406\u8282\u70B9" : "Removed proxy node";
        if ("rule.add".equals(e.action)) return zh ? "\u65B0\u589E\u5206\u6D41\u89C4\u5219" : "Added routing rule";
        if ("rule.toggle".equals(e.action)) return zh ? "\u8C03\u6574\u5206\u6D41\u89C4\u5219" : "Toggled routing rule";
        if ("rule.delete".equals(e.action)) return zh ? "\u5220\u9664\u5206\u6D41\u89C4\u5219" : "Deleted routing rule";
        return zh ? "\u66F4\u65B0\u672C\u5730\u914D\u7F6E" : "Updated local settings";
    }

    private static String humanizeLogSource(FlxStrings s, AuditEntry e) {
        boolean zh = s.isZh();
        if ("ai".equals(e.actor)) return "AI";
        if ("system".equals(e.actor)) return zh ? "\u7CFB\u7EDF" : "System";
        return zh ? "\u672C\u673A\u64CD\u4F5C" : "Local action";
    }

    private static String humanizeLogDetail(FlxStrings s, AuditEntry e) {
        if ("mode.set".equals(e.action)) {
            if ("global".equals(e.detail)) return s.t("home.mode_global");
            if ("direct".equals(e.detail)) return s.t("home.mode_direct");
            return s.t("home.mode_rule");
        }
        if ("ffi.probe".equals(e.action)) return s.isZh() ? "\u539F\u751F\u5185\u6838\u5DF2\u52A0\u8F7D" : "Native core ready";
        return (e.detail == null || e.detail.isEmpty()) ? s.t("common.default") : e.detail;
    }

    private static View buildAdvanced(
        Context ctx, FlxPalette p, FlxStrings s, FlxStateStore store,
        FlxV1Panels.V1Callbacks v1Cb, SettingsTabView.Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        TextView sub = FlxUiKit.muted(ctx, p, s.t("set.adv_sub"), 12);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        sub.setLayoutParams(sLp);
        root.addView(sub);

        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("set.adv_sec_net")));
        LinearLayout netCard = FlxUiKit.mobCard(ctx, p);

        // Shared Proxy Port row
        LinearLayout portRow = new LinearLayout(ctx);
        portRow.setOrientation(LinearLayout.HORIZONTAL);
        portRow.setGravity(Gravity.CENTER_VERTICAL);
        portRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        TextView pLbl = FlxUiKit.label(ctx, p, s.t("set.adv_port"), 13, false);
        pLbl.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        portRow.addView(pLbl);
        EditText pIn = FlxUiKit.inputField(ctx, p, "7890", store.getMixedPort());
        pIn.setInputType(InputType.TYPE_CLASS_NUMBER);
        pIn.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        pIn.setMinHeight(FlxUiKit.dp(ctx, 30));
        pIn.setTypeface(Typeface.MONOSPACE);
        pIn.setPadding(FlxUiKit.dp(ctx, 8), 0, FlxUiKit.dp(ctx, 8), 0);
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 68), FlxUiKit.dp(ctx, 30));
        pLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
        pIn.setLayoutParams(pLp);
        pIn.setOnFocusChangeListener((v, hf) -> { if (!hf) store.setMixedPort(pIn.getText().toString().trim()); });
        portRow.addView(pIn);
        portRow.addView(smallBtn(ctx, p, s.t("common.copy"), v -> {
            String pt = pIn.getText().toString().trim();
            if (!pt.isEmpty()) store.setMixedPort(pt);
            String val = "http://127.0.0.1:" + store.getMixedPort();
            ClipboardManager cm = (ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-port", val));
            Toast.makeText(ctx, s.t("common.copied") + " " + val, Toast.LENGTH_SHORT).show();
        }));
        netCard.addView(portRow);
        netCard.addView(FlxUiKit.hairline(ctx, p, 0));

        netCard.addView(SettingsDetailView.toggleRow(ctx, p, s.t("set.adv_lan_share"), null,
            store.isAllowLanShare(), v -> { store.setAllowLanShare(!store.isAllowLanShare()); cb.onStateChanged(); }));
        netCard.addView(FlxUiKit.hairline(ctx, p, 0));

        String dnsId = store.getDnsMode();
        String dnsLbl = "doh".equals(dnsId) ? s.t("set.adv_dns_doh")
            : ("system".equals(dnsId) ? s.t("set.adv_dns_sys") : s.t("set.adv_dns_auto"));
        LinearLayout dnsRow = new LinearLayout(ctx);
        dnsRow.setOrientation(LinearLayout.HORIZONTAL);
        dnsRow.setGravity(Gravity.CENTER_VERTICAL);
        dnsRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        dnsRow.setOnClickListener(v -> cb.onOpenDnsSheet());
        TextView dnsTitle = FlxUiKit.label(ctx, p, s.t("set.adv_dns"), 13, false);
        dnsTitle.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        dnsRow.addView(dnsTitle);
        TextView dnsVal = FlxUiKit.muted(ctx, p, dnsLbl, 12);
        dnsVal.setPadding(0, 0, FlxUiKit.dp(ctx, 6), 0);
        dnsRow.addView(dnsVal);
        ImageView dChev = new ImageView(ctx);
        dChev.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, FlxUiKit.dp(ctx, 14)));
        dChev.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14)));
        dnsRow.addView(dChev);
        netCard.addView(dnsRow);
        netCard.addView(FlxUiKit.hairline(ctx, p, 0));

        LinearLayout relayRow = new LinearLayout(ctx);
        relayRow.setOrientation(LinearLayout.VERTICAL);
        relayRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        relayRow.addView(FlxUiKit.label(ctx, p, s.t("set.adv_relay"), 13, false));
        LinearLayout relayControls = new LinearLayout(ctx);
        relayControls.setOrientation(LinearLayout.HORIZONTAL);
        relayControls.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams rcLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        rcLp.topMargin = FlxUiKit.dp(ctx, 8);
        relayControls.setLayoutParams(rcLp);
        EditText rIn = FlxUiKit.inputField(ctx, p, s.t("set.adv_relay_hint"), store.getFallbackRelay());
        rIn.setMinHeight(FlxUiKit.dp(ctx, 30));
        rIn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        rIn.setPadding(FlxUiKit.dp(ctx, 8), 0, FlxUiKit.dp(ctx, 8), 0);
        LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 104), FlxUiKit.dp(ctx, 30));
        rLp.setMarginEnd(FlxUiKit.dp(ctx, 6));
        rIn.setLayoutParams(rLp);
        relayRow.addView(rIn);
        relayRow.addView(smallBtn(ctx, p, s.t("common.save"), v -> {
            store.setFallbackRelay(rIn.getText().toString().trim());
            Toast.makeText(ctx, s.t("common.save"), Toast.LENGTH_SHORT).show();
            cb.onStateChanged();
        }));
        relayRow.addView(relayControls);
        netCard.addView(relayRow);
        root.addView(netCard);

        root.addView(HomeTabView.sectionHeader(ctx, p, s.t("set.adv_sec_bak")));
        LinearLayout bakCard = FlxUiKit.mobCard(ctx, p);
        LinearLayout bakRow = new LinearLayout(ctx);
        bakRow.setOrientation(LinearLayout.VERTICAL);
        bakRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        bakRow.addView(FlxUiKit.label(ctx, p, s.t("set.adv_bak_t"), 13, false));
        LinearLayout bakBtns = new LinearLayout(ctx);
        bakBtns.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams bbLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        bbLp.topMargin = FlxUiKit.dp(ctx, 8);
        bakBtns.setLayoutParams(bbLp);
        TextView exp = smallBtn(ctx, p, s.t("set.adv_export"), v -> v1Cb.onExportBackupSaf());
        LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        eLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
        exp.setLayoutParams(eLp);
        bakBtns.addView(exp);
        TextView imp = smallBtn(ctx, p, s.t("set.adv_import"), v -> v1Cb.onImportBackupSaf());
        imp.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        bakBtns.addView(imp);
        bakRow.addView(bakBtns);
        bakCard.addView(bakRow);
        bakCard.addView(FlxUiKit.hairline(ctx, p, 0));

        LinearLayout rstRow = new LinearLayout(ctx);
        rstRow.setOrientation(LinearLayout.HORIZONTAL);
        rstRow.setGravity(Gravity.CENTER_VERTICAL);
        rstRow.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 11));
        TextView rstLbl = FlxUiKit.label(ctx, p, s.t("set.adv_reset"), 13, false);
        rstLbl.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        rstRow.addView(rstLbl);
        TextView rstBtn = smallBtn(ctx, p, s.t("set.adv_reset_btn"), v -> v1Cb.onResetPreferences());
        rstBtn.setTextColor(p.statusDanger);
        rstRow.addView(rstBtn);
        bakCard.addView(rstRow);
        root.addView(bakCard);
        return root;
    }

    private static TextView smallBtn(Context ctx, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView b = FlxUiKit.secondaryButton(ctx, p, text, onClick);
        b.setMinHeight(FlxUiKit.dp(ctx, 28));
        b.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        b.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 4));
        b.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        return b;
    }
}
