// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Color;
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
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.qr.FlxQrEncoder;

/**
 * Tab 2 (`分享链接`) builder split out from `FlxPairSheets` to keep every file `<= 400` lines:
 * - Compact 2-line Target LAN bar (`目标局域网` + `100.64.1.0/24` + dropdown).
 * - White QR card (`FlxQrEncoder`).
 * - `配对链接` 1st + `配对短码` 2nd with embedded copy icon on far right + `?` tip.
 * - Collapsible `高级：自定义中继` (collapsed right `>` -> expanded down `v`).
 * - Sticky footer `重新生成` + `复制链接`.
 */
final class FlxPairShareView {
    private FlxPairShareView() { }

    static void buildShareBody(
        Activity act, FlxPalette p, FlxStrings s,
        PairingCodec.PairingSession[] sessionRef,
        boolean[] showRelay, String[] customRelay,
        LinearLayout body, LinearLayout footer,
        MeshLocalServer localServer, MeshTabView.Callbacks cb,
        Dialog[] dlg, Runnable rebuild
    ) {
        PairingCodec.PairingSession sess = sessionRef[0];
        boolean zh = s.isZh();

        LinearLayout lanBar = new LinearLayout(act);
        lanBar.setOrientation(LinearLayout.HORIZONTAL);
        lanBar.setGravity(Gravity.CENTER_VERTICAL);
        lanBar.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 9));
        lanBar.setPadding(FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 8));
        LinearLayout.LayoutParams lLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lLp.bottomMargin = FlxUiKit.dp(act, 10);
        lanBar.setLayoutParams(lLp);

        LinearLayout lanLeft = new LinearLayout(act);
        lanLeft.setOrientation(LinearLayout.VERTICAL);
        lanLeft.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        lanLeft.addView(FlxUiKit.label(act, p, zh ? "\u76EE\u6807\u5C40\u57DF\u7F51" : "Target LAN", 12, true));
        TextView cidr = FlxUiKit.muted(act, p, "100.64.1.0/24", 11);
        cidr.setTypeface(Typeface.MONOSPACE);
        lanLeft.addView(cidr);
        lanBar.addView(lanLeft);

        String[] lanKeys = {"default"}, lanLbls = {s.t("mesh.default_lan")};
        lanBar.addView(FlxDropdownPopup.caretButton(act, p, s.t("mesh.default_lan"), 12, true,
            anchor -> FlxDropdownPopup.show(anchor, p, lanKeys, lanLbls, "default", true, k -> { })));
        body.addView(lanBar);

        int qrPx = FlxUiKit.dp(act, 144);
        FrameLayout qrCard = new FrameLayout(act);
        qrCard.setBackground(FlxUiKit.roundedRect(act, Color.WHITE, p.borderHairline, 12));
        int qPad = FlxUiKit.dp(act, 8);
        qrCard.setPadding(qPad, qPad, qPad, qPad);
        LinearLayout.LayoutParams qLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        qLp.gravity = Gravity.CENTER_HORIZONTAL;
        qLp.bottomMargin = FlxUiKit.dp(act, 10);
        qrCard.setLayoutParams(qLp);
        ImageView qrIv = new ImageView(act);
        qrIv.setLayoutParams(new FrameLayout.LayoutParams(qrPx, qrPx));
        try { qrIv.setImageBitmap(FlxQrEncoder.renderBitmap(sess.uri, qrPx * 2, 0xFF111111, Color.WHITE)); } catch (Throwable ignored) { }
        qrCard.addView(qrIv);
        body.addView(qrCard);

        // 1st: 配对链接
        body.addView(embeddedCopyField(act, p, dlg[0],
            zh ? "\u914D\u5BF9\u94FE\u63A5" : "Pair Link",
            zh ? "\u53D1\u9001\u7ED9\u53E6\u4E00\u53F0\u8BBE\u5907\u7C98\u8D34\u5373\u53EF\u52A0\u5165\u5F53\u524D\u5C40\u57DF\u7F51" : "Paste this link on another device to join this LAN",
            sess.uri, false,
            v -> FlxPairSheets.copyAndToast(dlg[0], act, sess.uri, zh ? "\u5DF2\u590D\u5236\u914D\u5BF9\u94FE\u63A5" : "Pair link copied")));

        // 2nd: 配对短码
        String shortCode = FlxPairSheets.formatPairDisplayCode(sess);
        body.addView(embeddedCopyField(act, p, dlg[0],
            zh ? "\u914D\u5BF9\u77ED\u7801" : "Pair Short Code",
            zh ? "\u4E0D\u4FBF\u626B\u7801\u65F6\u53EF\u624B\u52A8\u8F93\u5165\u8BE5\u914D\u5BF9\u77ED\u7801" : "Type this short code manually when QR scanning is unavailable",
            shortCode, true,
            v -> FlxPairSheets.copyAndToast(dlg[0], act, shortCode, zh ? "\u5DF2\u590D\u5236\u914D\u5BF9\u77ED\u7801" : "Pair short code copied")));

        // Collapsible Advanced: Custom Relay
        LinearLayout relayToggle = new LinearLayout(act);
        relayToggle.setOrientation(LinearLayout.HORIZONTAL);
        relayToggle.setGravity(Gravity.CENTER_VERTICAL);
        relayToggle.setPadding(0, FlxUiKit.dp(act, 4), 0, FlxUiKit.dp(act, 4));
        relayToggle.setOnClickListener(v -> { showRelay[0] = !showRelay[0]; rebuild.run(); });
        ImageView rc = new ImageView(act);
        rc.setImageDrawable(FlxIcons.create(
            showRelay[0] ? FlxIcons.Kind.CHEVRON_DOWN : FlxIcons.Kind.CHEVRON_RIGHT,
            p.textSecondary, FlxUiKit.dp(act, 14)));
        LinearLayout.LayoutParams rcLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 14));
        rcLp.setMarginEnd(FlxUiKit.dp(act, 4));
        rc.setLayoutParams(rcLp);
        relayToggle.addView(rc);
        relayToggle.addView(FlxUiKit.muted(act, p, zh ? "\u9AD8\u7EA7\uFF1A\u81EA\u5B9A\u4E49\u4E2D\u7EE7" : "Advanced: Custom Relay", 12));
        body.addView(relayToggle);

        if (showRelay[0]) {
            TextView rHint = FlxUiKit.muted(act, p,
                zh ? "\u9ED8\u8BA4\u542F\u7528\u96F6 VPS \u81EA\u52A8\u4E2D\u7EE7\uFF0C\u65E5\u5E38\u4F7F\u7528\u65E0\u9700\u586B\u5199\u3002"
                   : "Zero-VPS automatic relay is enabled by default; leave blank for daily use.", 11);
            rHint.setPadding(0, FlxUiKit.dp(act, 2), 0, FlxUiKit.dp(act, 4));
            body.addView(rHint);
            EditText relayEt = FlxUiKit.inputField(act, p, "relay.flx.example:443", customRelay[0]);
            relayEt.setTypeface(Typeface.MONOSPACE);
            body.addView(relayEt);
        }

        View regenBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.REFRESH,
            zh ? "\u91CD\u65B0\u751F\u6210" : "Regenerate", false, v -> {
                if (cb != null) cb.onGenerateLocalPair();
                PairingCodec.PairingSession fresh = (localServer != null && localServer.getActiveSession() != null)
                    ? localServer.getActiveSession()
                    : PairingCodec.createLocalSession(PairingCodec.detectLocalIpv4(), 18443, 600);
                sessionRef[0] = fresh;
                FlxToast.show(dlg[0], act, zh ? "\u5DF2\u91CD\u65B0\u751F\u6210\u914D\u5BF9\u94FE\u63A5" : "Pair link regenerated");
                rebuild.run();
            });
        LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        b1.setMarginEnd(FlxUiKit.dp(act, 8));
        regenBtn.setLayoutParams(b1);
        footer.addView(regenBtn);

        View copyBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.COPY,
            zh ? "\u590D\u5236\u94FE\u63A5" : "Copy Link", true, v ->
                FlxPairSheets.copyAndToast(dlg[0], act, sess.uri, zh ? "\u5DF2\u590D\u5236\u914D\u5BF9\u94FE\u63A5" : "Pair link copied"));
        copyBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        footer.addView(copyBtn);
    }

    private static View embeddedCopyField(
        Activity act, FlxPalette p, Dialog dlg, String label, String helpTip,
        String value, boolean boldCode, View.OnClickListener onCopy
    ) {
        LinearLayout wrap = new LinearLayout(act);
        wrap.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams wLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        wLp.bottomMargin = FlxUiKit.dp(act, 9);
        wrap.setLayoutParams(wLp);

        LinearLayout hdr = new LinearLayout(act);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams hLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        hLp.bottomMargin = FlxUiKit.dp(act, 4);
        hdr.setLayoutParams(hLp);
        hdr.addView(FlxUiKit.label(act, p, label, 12, true));

        ImageView helpIc = new ImageView(act);
        helpIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.HELP, p.textMuted, FlxUiKit.dp(act, 13)));
        LinearLayout.LayoutParams hiLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 18), FlxUiKit.dp(act, 18));
        hiLp.setMarginStart(FlxUiKit.dp(act, 4));
        helpIc.setLayoutParams(hiLp);
        helpIc.setPadding(FlxUiKit.dp(act, 2), FlxUiKit.dp(act, 2), FlxUiKit.dp(act, 2), FlxUiKit.dp(act, 2));
        helpIc.setOnClickListener(v -> FlxToast.show(dlg, act, helpTip));
        hdr.addView(helpIc);
        wrap.addView(hdr);

        LinearLayout box = new LinearLayout(act);
        box.setOrientation(LinearLayout.HORIZONTAL);
        box.setGravity(Gravity.CENTER_VERTICAL);
        box.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 8));
        box.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6));
        box.setOnClickListener(onCopy);

        TextView tv = new TextView(act);
        tv.setText(value);
        tv.setTextColor(p.textPrimary);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, boldCode ? 13.5f : 11.5f);
        tv.setTypeface(Typeface.MONOSPACE, boldCode ? Typeface.BOLD : Typeface.NORMAL);
        tv.setSingleLine(true);
        tv.setEllipsize(TextUtils.TruncateAt.END);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        box.addView(tv);

        ImageView cpIc = new ImageView(act);
        cpIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.COPY, p.textSecondary, FlxUiKit.dp(act, 15)));
        cpIc.setBackground(FlxUiKit.pressableRect(act, Color.TRANSPARENT, 0, 6, !p.isLightSurface, false));
        cpIc.setPadding(FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6));
        cpIc.setOnClickListener(onCopy);
        box.addView(cpIc);
        wrap.addView(box);
        return wrap;
    }
}
