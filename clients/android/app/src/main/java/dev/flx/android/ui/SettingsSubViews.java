// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Typeface;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.HorizontalScrollView;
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

/**
 * Drilled-in Settings subpages (`logs`, `advanced`) + delegation to `SettingsAboutView` (`about`).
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
        V1RuntimeState st,
        FlxV1Panels.V1Callbacks v1Cb,
        SettingsTabView.Callbacks cb
    ) {
        if ("logs".equals(subId)) return buildLogs(act, p, s, rulesStore, logFilter, logSearch, cb);
        if ("advanced".equals(subId)) return buildAdvanced(act, p, s, store, v1Cb, cb);
        return SettingsAboutView.build(act, p, s, cb);
    }

    private static View buildLogs(
        Context ctx, FlxPalette p, FlxStrings s, FlxRulesAuditStore rulesStore,
        String activeFilter, String searchQuery, SettingsTabView.Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        TextView sub = FlxUiKit.muted(ctx, p, s.t("set.logs_sub"), 12);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        sub.setLayoutParams(sLp);
        root.addView(sub);

        String cur = (activeFilter == null || activeFilter.isEmpty()) ? "all" : activeFilter;
        String[][] pills = {
            {"all", s.t("set.logs_f_all")},
            {"ai", s.t("set.logs_f_ai")},
            {"me", s.t("set.logs_f_me")},
            {"high", s.t("set.logs_f_high")},
            {"fail", s.t("set.logs_f_fail")}
        };
        HorizontalScrollView hsv = new HorizontalScrollView(ctx);
        hsv.setHorizontalScrollBarEnabled(false);
        LinearLayout pillRow = new LinearLayout(ctx);
        pillRow.setOrientation(LinearLayout.HORIZONTAL);
        for (int i = 0; i < pills.length; i++) {
            final String fk = pills[i][0];
            boolean sel = fk.equals(cur);
            TextView pill = new TextView(ctx);
            pill.setText(pills[i][1]);
            pill.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            pill.setTextColor(sel ? p.accentContrast : p.textSecondary);
            pill.setBackground(FlxUiKit.roundedRect(ctx, sel ? p.accent : p.bgCard, sel ? 0 : p.borderHairline, 8));
            pill.setPadding(FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 5), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 5));
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            if (i > 0) lp.setMarginStart(FlxUiKit.dp(ctx, 6));
            pill.setLayoutParams(lp);
            pill.setOnClickListener(v -> cb.onLogFilterChanged(fk));
            pillRow.addView(pill);
        }
        hsv.addView(pillRow);
        LinearLayout.LayoutParams hLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        hLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        hsv.setLayoutParams(hLp);
        root.addView(hsv);

        root.addView(FlxUiKit.unifiedFilterBar(
            ctx, p, null, null, s.t("set.logs_search"), searchQuery, cb::onLogSearchChanged, null, null
        ));

        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        List<AuditEntry> logs = rulesStore != null ? rulesStore.getLogs() : Collections.emptyList();
        String q = searchQuery == null ? "" : searchQuery.trim().toLowerCase(Locale.US);
        int shown = 0;
        for (AuditEntry e : logs) {
            if (!"all".equals(cur) && !cur.equals(e.actor)) continue;
            String title = humanizeLogTitle(s, e);
            String source = humanizeLogSource(s, e);
            if (!q.isEmpty() && !title.toLowerCase(Locale.US).contains(q) && !source.toLowerCase(Locale.US).contains(q)) {
                continue;
            }
            if (shown > 0) card.addView(FlxUiKit.hairline(ctx, p, 0));
            card.addView(logEntryRow(ctx, p, e.actor, title, e.time + " \u00B7 " + source));
            shown++;
        }
        if (shown == 0) {
            LinearLayout empty = new LinearLayout(ctx);
            empty.setGravity(Gravity.CENTER);
            empty.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 20), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 20));
            empty.addView(FlxUiKit.muted(ctx, p, s.t("set.logs_empty"), 12));
            card.addView(empty);
        }
        root.addView(card);
        return root;
    }

    private static View logEntryRow(Context ctx, FlxPalette p, String actor, String title, String meta) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 13), FlxUiKit.dp(ctx, 11));

        FlxIcons.Kind ic = "ai".equals(actor) ? FlxIcons.Kind.AI_SPARK
            : ("fail".equals(actor) || "high".equals(actor) ? FlxIcons.Kind.WARN : FlxIcons.Kind.USER);
        int icCol = "fail".equals(actor) ? p.statusAmber : p.textSecondary;
        ImageView iv = new ImageView(ctx);
        iv.setImageDrawable(FlxIcons.create(ic, icCol, FlxUiKit.dp(ctx, 16)));
        LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 16));
        ilp.setMarginEnd(FlxUiKit.dp(ctx, 10));
        iv.setLayoutParams(ilp);
        row.addView(iv);

        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.heading(ctx, p, title, 13));
        TextView m = FlxUiKit.muted(ctx, p, meta, 11);
        m.setTypeface(Typeface.MONOSPACE);
        col.addView(m);
        row.addView(col);
        return row;
    }

    private static String humanizeLogTitle(FlxStrings s, AuditEntry e) {
        boolean zh = s.getLang().startsWith("zh");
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
        boolean zh = s.getLang().startsWith("zh");
        if ("ai".equals(e.actor)) return "AI";
        if ("system".equals(e.actor)) return zh ? "\u7CFB\u7EDF" : "System";
        return zh ? "\u672C\u673A\u64CD\u4F5C" : "Local action";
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
        rIn.setMinHeight(FlxUiKit.dp(ctx, 36));
        rIn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        LinearLayout.LayoutParams rInLp = new LinearLayout.LayoutParams(0, FlxUiKit.dp(ctx, 36), 1f);
        rInLp.setMarginEnd(FlxUiKit.dp(ctx, 8));
        rIn.setLayoutParams(rInLp);
        relayControls.addView(rIn);
        relayControls.addView(smallBtn(ctx, p, s.t("common.save"), v -> {
            store.setFallbackRelay(rIn.getText().toString().trim());
            Toast.makeText(ctx, s.t("common.save"), Toast.LENGTH_SHORT).show();
            cb.onStateChanged();
        }));
        relayRow.addView(relayControls);
        netCard.addView(relayRow);
        netCard.addView(FlxUiKit.hairline(ctx, p, 0));

        netCard.addView(SettingsDetailView.toggleRow(ctx, p, s.t("set.adv_lan_share"), null,
            store.isAllowLanShare(), v -> { store.setAllowLanShare(!store.isAllowLanShare()); cb.onStateChanged(); }));
        netCard.addView(FlxUiKit.hairline(ctx, p, 0));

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
        pIn.setMinHeight(FlxUiKit.dp(ctx, 32));
        pIn.setTypeface(Typeface.MONOSPACE);
        pIn.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 72), FlxUiKit.dp(ctx, 32)));
        ((LinearLayout.LayoutParams) pIn.getLayoutParams()).setMarginEnd(FlxUiKit.dp(ctx, 6));
        pIn.setOnFocusChangeListener((v, hasFocus) -> { if (!hasFocus) store.setMixedPort(pIn.getText().toString().trim()); });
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
