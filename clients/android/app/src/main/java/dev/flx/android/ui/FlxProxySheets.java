// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Proxy Add Subscription/Node bottom sheet matching `flx-design.html` 1:1
 * (smart multiline paste box, live format detect, `[粘贴] [图片] [扫码]`, and
 * crisp right-aligned equal-height `[ 取消 ]` + `[ 添加 ]` footer buttons).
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

        // Right-aligned equal-height (34dp) [ Cancel ] + [ Add ] buttons matching flx-design.html
        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);

        TextView cancel = footerActionBtn(act, p, s.t("common.cancel"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        LinearLayout.LayoutParams f1 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)
        );
        f1.setMarginEnd(FlxUiKit.dp(act, 8));
        cancel.setLayoutParams(f1);
        footer.addView(cancel);

        TextView addBtn = footerActionBtn(act, p, s.t("common.add"), true, v -> {
            String raw = input.getText().toString().trim();
            if (!raw.isEmpty()) { cb.onImportInput(raw); if (dlg[0] != null) dlg[0].dismiss(); }
        });
        addBtn.setAlpha(0.45f);
        addBtn.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)
        ));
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

    static TextView footerActionBtn(
        Activity act, FlxPalette p, String label, boolean primary, View.OnClickListener onClick
    ) {
        TextView btn = primary
            ? FlxUiKit.primaryButton(act, p, label, onClick)
            : FlxUiKit.secondaryButton(act, p, label, onClick);
        btn.setMinHeight(FlxUiKit.dp(act, 34));
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        btn.setPadding(FlxUiKit.dp(act, 16), 0, FlxUiKit.dp(act, 16), 0);
        return btn;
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
}
