// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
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
import dev.flx.android.model.FlxV1Models.RemoteRuleSet;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;

/**
 * Exact 1:1 `flx-design.html:9356-9425` 「分流规则库管理」 modal:
 * - Built-in GeoSite/GeoIP card (version + 立即更新, auto-update 每天/每周/手动, editable URL + 恢复默认)
 * - Remote Rule Sets section (count + `+ 新增规则集` collapsible inline form + refresh/delete list)
 * - Right-aligned 34dp `[ 完成 ]` primary button.
 */
final class FlxRuleDbSheet {
    private static final String DEFAULT_GEO_URL = "https://rules.flx.dev/geosite-geoip.dat";

    private FlxRuleDbSheet() { }

    static Dialog show(Activity act, FlxPalette p, FlxStrings s, V1RuntimeState v1, Runnable onChanged) {
        final Dialog[] dlg = new Dialog[1];
        final boolean[] addOpen = {false};
        final String[] draftName = {""};
        final String[] draftUrl = {""};
        LinearLayout bodyHost = new LinearLayout(act);
        bodyHost.setOrientation(LinearLayout.VERTICAL);

        Runnable rebuild = new Runnable() {
            @Override public void run() {
                bodyHost.removeAllViews();
                boolean zh = s.isZh();
                bodyHost.addView(HomeTabView.sectionHeader(act, p,
                    zh ? "\u5185\u7F6E\u5F00\u6E90\u89C4\u5219\u5E93\uFF08GeoSite / GeoIP\uFF09" : "Built-in GeoSite / GeoIP"));

                LinearLayout card = FlxUiKit.mobCard(act, p);
                // Row 1: Current Version + Update Now
                LinearLayout r1 = new LinearLayout(act);
                r1.setOrientation(LinearLayout.HORIZONTAL);
                r1.setGravity(Gravity.CENTER_VERTICAL);
                r1.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
                LinearLayout c1 = new LinearLayout(act);
                c1.setOrientation(LinearLayout.VERTICAL);
                c1.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                c1.addView(FlxUiKit.heading(act, p, (zh ? "\u5F53\u524D\u7248\u672C " : "Version ") + v1.geoVersion, 13));
                c1.addView(FlxUiKit.muted(act, p, zh ? "\u8986\u76D6\u56FD\u5185\u76F4\u8FDE\u3001\u6D77\u5916\u5E38\u7528\u3001\u5E7F\u544A\u62E6\u622A\u7B49\u57FA\u7840\u89C4\u5219" : "CN direct, overseas, ad-block rules", 11));
                r1.addView(c1);
                r1.addView(FlxNavHeader.chipBtn(act, p, zh ? "\u7ACB\u5373\u66F4\u65B0" : "Update", v -> {
                    v1.geoVersion = zh ? "v2026.12.24 (\u6700\u65B0)" : "v2026.12.24 (Latest)";
                    Toast.makeText(act, s.t("rules.updated_toast"), Toast.LENGTH_SHORT).show();
                    run();
                    if (onChanged != null) onChanged.run();
                }));
                card.addView(r1);
                card.addView(FlxUiKit.hairline(act, p, 0));

                // Row 2: Auto-update (Daily | Weekly | Manual)
                LinearLayout r2 = new LinearLayout(act);
                r2.setOrientation(LinearLayout.VERTICAL);
                r2.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
                r2.addView(FlxUiKit.label(act, p, zh ? "\u81EA\u52A8\u66F4\u65B0" : "Auto-update", 12, false));
                LinearLayout auSeg = FlxUiKit.segmentedControl(act, p,
                    new String[]{"daily", "weekly", "manual"},
                    zh ? new String[]{"\u6BCF\u5929", "\u6BCF\u5468", "\u624B\u52A8"} : new String[]{"Daily", "Weekly", "Manual"},
                    v1.geoAutoUpdate, k -> { v1.geoAutoUpdate = k; run(); });
                LinearLayout.LayoutParams auLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
                auLp.topMargin = FlxUiKit.dp(act, 6);
                auSeg.setLayoutParams(auLp);
                r2.addView(auSeg);
                card.addView(r2);
                card.addView(FlxUiKit.hairline(act, p, 0));

                // Row 3: Editable Source URL + Reset Default
                LinearLayout r3 = new LinearLayout(act);
                r3.setOrientation(LinearLayout.VERTICAL);
                r3.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
                LinearLayout uHdr = new LinearLayout(act);
                uHdr.setOrientation(LinearLayout.HORIZONTAL);
                uHdr.setGravity(Gravity.CENTER_VERTICAL);
                TextView uLbl = FlxUiKit.label(act, p, zh ? "\u89C4\u5219\u5E93\u5730\u5740\uFF08\u652F\u6301\u81EA\u5B9A\u4E49\u6216\u955C\u50CF\u6E90\uFF09" : "Rule DB Source URL", 12, false);
                uLbl.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                uHdr.addView(uLbl);
                if (!DEFAULT_GEO_URL.equals(v1.geoSourceUrl)) {
                    uHdr.addView(FlxUiKit.ghostAction(act, p, zh ? "\u6062\u590D\u9ED8\u8BA4" : "Reset", v -> {
                        v1.geoSourceUrl = DEFAULT_GEO_URL;
                        Toast.makeText(act, zh ? "\u5DF2\u6062\u590D\u9ED8\u8BA4\u89C4\u5219\u5E93\u6E90" : "Restored default URL", Toast.LENGTH_SHORT).show();
                        run();
                    }));
                }
                r3.addView(uHdr);
                EditText urlIn = FlxUiKit.inputField(act, p, DEFAULT_GEO_URL, v1.geoSourceUrl);
                urlIn.setTypeface(Typeface.MONOSPACE);
                urlIn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
                urlIn.setMinHeight(FlxUiKit.dp(act, 34));
                urlIn.setOnFocusChangeListener((v, hf) -> {
                    if (!hf) { String u = urlIn.getText().toString().trim(); if (!u.isEmpty()) v1.geoSourceUrl = u; }
                });
                LinearLayout.LayoutParams uLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
                uLp.topMargin = FlxUiKit.dp(act, 6);
                urlIn.setLayoutParams(uLp);
                r3.addView(urlIn);
                card.addView(r3);
                bodyHost.addView(card);

                // Section 2: Remote Rule Sets
                LinearLayout rsHdr = HomeTabView.sectionHeader(act, p,
                    (zh ? "\u8FDC\u7A0B\u89C4\u5219\u96C6\uFF08" : "Remote Rule Sets (") + v1.remoteRuleSets.size() + (zh ? "\uFF09" : ")"));
                rsHdr.addView(FlxNavHeader.chipBtn(act, p,
                    addOpen[0] ? (zh ? "\u6536\u8D77" : "Close") : (zh ? "+ \u65B0\u589E\u89C4\u5219\u96C6" : "+ Add Set"),
                    v -> { addOpen[0] = !addOpen[0]; run(); }));
                bodyHost.addView(rsHdr);

                if (addOpen[0]) {
                    LinearLayout addBox = FlxUiKit.card(act, p, 10);
                    addBox.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 9));
                    EditText nmIn = FlxUiKit.inputField(act, p, zh ? "\u89C4\u5219\u96C6\u540D\u79F0\uFF0C\u5982\uFF1A\u6E38\u620F\u52A0\u901F / \u516C\u53F8\u5185\u7F51" : "Rule set name", draftName[0]);
                    nmIn.setMinHeight(FlxUiKit.dp(act, 34));
                    LinearLayout.LayoutParams nLp = new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
                    nLp.bottomMargin = FlxUiKit.dp(act, 7);
                    nmIn.setLayoutParams(nLp);
                    addBox.addView(nmIn);

                    LinearLayout uRow = new LinearLayout(act);
                    uRow.setOrientation(LinearLayout.HORIZONTAL);
                    uRow.setGravity(Gravity.CENTER_VERTICAL);
                    EditText ruIn = FlxUiKit.inputField(act, p, "https://example.com/rules.mrs", draftUrl[0]);
                    ruIn.setTypeface(Typeface.MONOSPACE);
                    ruIn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
                    ruIn.setMinHeight(FlxUiKit.dp(act, 34));
                    LinearLayout.LayoutParams ruLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
                    ruLp.setMarginEnd(FlxUiKit.dp(act, 6));
                    ruIn.setLayoutParams(ruLp);
                    uRow.addView(ruIn);
                    TextView addRsBtn = FlxProxySheets.footerActionBtn(act, p, s.t("common.add"), true, v -> {
                        String u = ruIn.getText().toString().trim();
                        if (u.isEmpty()) { Toast.makeText(act, zh ? "\u8BF7\u586B\u5199\u89C4\u5219\u96C6\u94FE\u63A5" : "Enter rule set URL", Toast.LENGTH_SHORT).show(); return; }
                        String nm = nmIn.getText().toString().trim();
                        if (nm.isEmpty()) nm = zh ? "\u81EA\u5B9A\u4E49\u89C4\u5219\u96C6" : "Custom Set";
                        v1.remoteRuleSets.add(new RemoteRuleSet("rs" + System.currentTimeMillis(), nm, u,
                            zh ? "380 \u6761" : "380", zh ? "\u521A\u521A" : "Just now"));
                        draftName[0] = ""; draftUrl[0] = ""; addOpen[0] = false;
                        run();
                    });
                    addRsBtn.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
                    uRow.addView(addRsBtn);
                    addBox.addView(uRow);
                    bodyHost.addView(addBox);
                }

                LinearLayout rsCard = FlxUiKit.mobCard(act, p);
                if (v1.remoteRuleSets.isEmpty()) {
                    TextView emp = FlxUiKit.muted(act, p, zh ? "\u6682\u65E0\u8FDC\u7A0B\u89C4\u5219\u96C6\uFF0C\u70B9\u53F3\u4E0A\u89D2\u53EF\u8BA2\u9605\u5916\u90E8\u89C4\u5219" : "No remote rule sets yet", 12);
                    emp.setGravity(Gravity.CENTER);
                    emp.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 16));
                    rsCard.addView(emp);
                } else {
                    for (int i = 0; i < v1.remoteRuleSets.size(); i++) {
                        final int idx = i;
                        RemoteRuleSet rs = v1.remoteRuleSets.get(i);
                        if (i > 0) rsCard.addView(FlxUiKit.hairline(act, p, 0));
                        LinearLayout row = new LinearLayout(act);
                        row.setOrientation(LinearLayout.HORIZONTAL);
                        row.setGravity(Gravity.CENTER_VERTICAL);
                        row.setPadding(FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 9));
                        LinearLayout col = new LinearLayout(act);
                        col.setOrientation(LinearLayout.VERTICAL);
                        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                        col.addView(FlxUiKit.heading(act, p, rs.name + "  " + rs.count, 12));
                        TextView sub = FlxUiKit.muted(act, p, rs.url + " \u00B7 " + rs.updated, 10);
                        sub.setTypeface(Typeface.MONOSPACE);
                        sub.setSingleLine(true);
                        sub.setEllipsize(TextUtils.TruncateAt.END);
                        col.addView(sub);
                        row.addView(col);
                        row.addView(iconCell(act, p, FlxIcons.Kind.REFRESH, v -> {
                            rs.updated = zh ? "\u521A\u521A" : "Just now";
                            Toast.makeText(act, (zh ? "\u5DF2\u5237\u65B0\u89C4\u5219\u96C6\uFF1A" : "Refreshed ") + rs.name, Toast.LENGTH_SHORT).show();
                            run();
                        }));
                        row.addView(iconCell(act, p, FlxIcons.Kind.CLOSE, v -> { v1.remoteRuleSets.remove(idx); run(); }));
                        rsCard.addView(row);
                    }
                }
                bodyHost.addView(rsCard);
            }
        };
        rebuild.run();

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        TextView done = FlxProxySheets.footerActionBtn(act, p, s.t("common.done"), true, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        done.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
        footer.addView(done);
        dlg[0] = FlxUiBars.showBottomSheet(act, p,
            s.isZh() ? "\u5206\u6D41\u89C4\u5219\u5E93\u7BA1\u7406" : "Rule Database", null, bodyHost, footer, false);
        return dlg[0];
    }

    private static View iconCell(Activity act, FlxPalette p, FlxIcons.Kind kind, View.OnClickListener onClick) {
        FrameLayout f = new FrameLayout(act);
        f.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 28), FlxUiKit.dp(act, 28)));
        ImageView iv = new ImageView(act);
        iv.setImageDrawable(FlxIcons.create(kind, p.textSecondary, FlxUiKit.dp(act, 14)));
        iv.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 14), Gravity.CENTER));
        f.addView(iv);
        f.setOnClickListener(onClick);
        return f;
    }
}
