// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Typeface;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;

/**
 * Proxy Add Subscription/Node, Add Rule, and Built-in Rule Database bottom sheets
 * split out of `FlxSheets` to keep every file strictly under 400 lines.
 */
final class FlxProxySheets {
    private FlxProxySheets() { }

    static Dialog showAddNodeSheet(Activity act, FlxPalette p, FlxStrings s, NodesTabView.Callbacks cb) {
        final Dialog[] dlg = new Dialog[1];
        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);

        EditText input = FlxUiKit.inputField(act, p, s.t("nodes.input_hint"), "");
        input.setSingleLine(false);
        input.setMinHeight(FlxUiKit.dp(act, 108));
        input.setGravity(Gravity.TOP | Gravity.START);
        LinearLayout.LayoutParams inLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        inLp.bottomMargin = FlxUiKit.dp(act, 6);
        input.setLayoutParams(inLp);
        body.addView(input);

        TextView detectTv = new TextView(act);
        detectTv.setTextColor(p.statusSuccess);
        detectTv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        detectTv.setVisibility(View.GONE);
        LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        dLp.bottomMargin = FlxUiKit.dp(act, 8);
        detectTv.setLayoutParams(dLp);
        body.addView(detectTv);

        LinearLayout actRow = new LinearLayout(act);
        actRow.setOrientation(LinearLayout.HORIZONTAL);
        View pasteBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.CLIPBOARD, s.t("common.paste"), false, v -> {
            String clip = FlxPairSheets.readClipboard(act);
            if (!clip.isEmpty()) { input.setText(clip); input.setSelection(clip.length()); }
        });
        LinearLayout.LayoutParams p1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        p1.setMarginEnd(FlxUiKit.dp(act, 8));
        pasteBtn.setLayoutParams(p1);
        actRow.addView(pasteBtn);

        View imgBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.IMAGE, s.t("common.image"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
            cb.onPickQrImage();
        });
        LinearLayout.LayoutParams p2 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        p2.setMarginEnd(FlxUiKit.dp(act, 8));
        imgBtn.setLayoutParams(p2);
        actRow.addView(imgBtn);

        View scanBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.SCAN, s.t("common.scan"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
            cb.onScanQr();
        });
        scanBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        actRow.addView(scanBtn);
        body.addView(actRow);

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        TextView cancel = FlxUiKit.secondaryButton(act, p, s.t("common.cancel"), v -> { if (dlg[0] != null) dlg[0].dismiss(); });
        LinearLayout.LayoutParams f1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        f1.setMarginEnd(FlxUiKit.dp(act, 8));
        cancel.setLayoutParams(f1);
        footer.addView(cancel);

        TextView addBtn = FlxUiKit.primaryButton(act, p, s.t("common.add"), v -> {
            String raw = input.getText().toString().trim();
            if (!raw.isEmpty()) { cb.onImportInput(raw); if (dlg[0] != null) dlg[0].dismiss(); }
        });
        addBtn.setAlpha(0.45f);
        addBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.3f));
        footer.addView(addBtn);

        input.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence cs, int a, int b, int c) { }
            @Override public void onTextChanged(CharSequence cs, int a, int b, int c) { }
            @Override public void afterTextChanged(Editable e) {
                String txt = e == null ? "" : e.toString().trim();
                addBtn.setAlpha(txt.isEmpty() ? 0.45f : 1f);
                String det = detectAddKind(s, txt);
                detectTv.setText(det);
                detectTv.setVisibility(det.isEmpty() ? View.GONE : View.VISIBLE);
            }
        });
        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("nodes.title"), null, body, footer, false);
        return dlg[0];
    }

    private static String detectAddKind(FlxStrings s, String raw) {
        if (raw.isEmpty()) return "";
        if (raw.startsWith("http://") || raw.startsWith("https://")) {
            return s.isZh() ? "\u5DF2\u8BC6\u522B\u4E3A\u8BA2\u9605\u94FE\u63A5" : "Detected subscription URL";
        }
        if (raw.contains("://")) {
            return s.isZh() ? "\u5DF2\u8BC6\u522B\u4E3A\u8282\u70B9\u94FE\u63A5" : "Detected node link";
        }
        return s.isZh() ? "\u5DF2\u8BC6\u522B\u4E3A\u914D\u7F6E\u5185\u5BB9" : "Detected config payload";
    }

    static Dialog showAddRuleSheet(
        Activity act, FlxPalette p, FlxStrings s, String prefillDomain, ProxyRulesView.Callbacks cb
    ) {
        final Dialog[] dlg = new Dialog[1];
        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);
        final String[] out = {"proxy"};

        EditText valIn = FlxUiKit.inputField(act, p, s.t("rules.addr_hint"), prefillDomain == null ? "" : prefillDomain);
        LinearLayout.LayoutParams vLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        vLp.bottomMargin = FlxUiKit.dp(act, 10);
        valIn.setLayoutParams(vLp);
        body.addView(valIn);

        body.addView(FlxUiKit.segmentedControl(
            act, p, new String[]{"proxy", "direct", "reject"},
            new String[]{s.t("rules.out_proxy"), s.t("rules.out_direct"), s.t("rules.out_reject")}, "proxy",
            m -> out[0] = m
        ), new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        TextView cancel = FlxUiKit.secondaryButton(act, p, s.t("common.cancel"), v -> { if (dlg[0] != null) dlg[0].dismiss(); });
        LinearLayout.LayoutParams f1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        f1.setMarginEnd(FlxUiKit.dp(act, 8));
        cancel.setLayoutParams(f1);
        footer.addView(cancel);

        TextView save = FlxUiKit.primaryButton(act, p, s.t("common.save"), v -> {
            String raw = valIn.getText().toString().trim();
            if (!raw.isEmpty()) {
                cb.onAddRule(raw.contains("/") ? "ip_cidr" : "domain_suffix", raw, out[0]);
                if (dlg[0] != null) dlg[0].dismiss();
            }
        });
        save.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.3f));
        footer.addView(save);
        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("rules.add_rule"), null, body, footer, false);
        return dlg[0];
    }

    static Dialog showRuleDbSheet(Activity act, FlxPalette p, FlxStrings s, V1RuntimeState v1) {
        final Dialog[] dlg = new Dialog[1];
        boolean zh = s.isZh();
        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);

        LinearLayout card = FlxUiKit.mobCard(act, p);
        LinearLayout r1 = new LinearLayout(act);
        r1.setOrientation(LinearLayout.HORIZONTAL);
        r1.setGravity(Gravity.CENTER_VERTICAL);
        r1.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
        LinearLayout c1 = new LinearLayout(act);
        c1.setOrientation(LinearLayout.VERTICAL);
        c1.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        c1.addView(FlxUiKit.heading(act, p, (zh ? "\u5F53\u524D\u7248\u672C " : "Version ") + "v2026.12.24", 13));
        c1.addView(FlxUiKit.muted(act, p, zh ? "\u8986\u76D6\u56FD\u5185\u76F4\u8FDE\u3001\u6D77\u5916\u5E38\u7528\u3001\u5E7F\u544A\u62E6\u622A" : "CN direct, overseas, ad-block rules", 11));
        r1.addView(c1);
        r1.addView(FlxNavHeader.chipBtn(act, p, zh ? "\u7ACB\u5373\u66F4\u65B0" : "Update", v ->
            Toast.makeText(act, s.t("rules.updated_toast"), Toast.LENGTH_SHORT).show()));
        card.addView(r1);
        card.addView(FlxUiKit.hairline(act, p, 0));

        LinearLayout r2 = new LinearLayout(act);
        r2.setOrientation(LinearLayout.VERTICAL);
        r2.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
        r2.addView(FlxUiKit.label(act, p, zh ? "\u89C4\u5219\u5E93\u5730\u5740\uFF08\u652F\u6301\u81EA\u5B9A\u4E49\u6216\u955C\u50CF\u6E90\uFF09" : "Rule DB Source URL", 12, false));
        EditText urlIn = FlxUiKit.inputField(act, p, "https://rules.flx.dev/geosite-geoip.dat", v1.geoSourceUrl);
        urlIn.setTypeface(Typeface.MONOSPACE);
        urlIn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        LinearLayout.LayoutParams uLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        uLp.topMargin = FlxUiKit.dp(act, 6);
        urlIn.setLayoutParams(uLp);
        r2.addView(urlIn);
        card.addView(r2);
        body.addView(card);

        TextView done = FlxUiKit.primaryButton(act, p, s.t("common.done"), v -> {
            String u = urlIn.getText().toString().trim();
            if (!u.isEmpty()) v1.geoSourceUrl = u;
            if (dlg[0] != null) dlg[0].dismiss();
        });
        dlg[0] = FlxUiBars.showBottomSheet(act, p,
            zh ? "\u5206\u6D41\u89C4\u5219\u5E93\u7BA1\u7406" : "Rule Database", null, body, done, false);
        return dlg[0];
    }
}
