// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Bitmap;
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
import android.widget.Toast;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.qr.FlxQrEncoder;

/**
 * 1:1 confirmed `flx-design.html` Mobile Mesh Pairing Sheet (`pairDevice`):
 * - Top 2-tab switch: `生成配对 | 输入配对`
 * - Show QR (`gen`): Vertical phone layout with centered crisp white QR card (`FlxQrEncoder` real bitmap),
 *   hint, full-width `短配对码` card + copy, full-width `配对链接` card + copy, collapsible custom relay,
 *   and sticky bottom `重新生成` + `复制链接` footer.
 * - Input Pair (`input`): Multiline monospace input + `[粘贴] [图片] [扫码]` (wired to `FlxQrScannerActivity`
 *   and gallery QR decode) + sticky bottom `取消` + `配对` footer.
 */
final class FlxPairSheets {
    private FlxPairSheets() { }

    static Dialog show(
        Activity act, FlxPalette p, FlxStrings s, MeshLocalServer localServer,
        String initialTab, String prefillInput, MeshTabView.Callbacks cb
    ) {
        final String[] tab = {"input".equals(initialTab) ? "input" : "gen"};
        final boolean[] showRelay = {false};
        final String[] customRelay = {""};
        final String[] inputDraft = {prefillInput == null ? "" : prefillInput};
        final PairingCodec.PairingSession[] sessionRef = {ensureActiveSession(localServer, cb)};
        final Dialog[] dlg = new Dialog[1];
        LinearLayout subHeadHost = new LinearLayout(act);
        subHeadHost.setOrientation(LinearLayout.VERTICAL);
        LinearLayout bodyHost = new LinearLayout(act);
        bodyHost.setOrientation(LinearLayout.VERTICAL);
        LinearLayout footerHost = new LinearLayout(act);
        footerHost.setOrientation(LinearLayout.HORIZONTAL);

        Runnable rebuild = new Runnable() {
            @Override
            public void run() {
                subHeadHost.removeAllViews();
                bodyHost.removeAllViews();
                footerHost.removeAllViews();

                // Pinned sticky top 2-tab segmented control (stays fixed above ScrollView!)
                LinearLayout tabBar = FlxUiKit.segmentedControl(
                    act, p,
                    new String[]{"gen", "input"},
                    s.isZh() ? new String[]{"\u751F\u6210\u914D\u5BF9", "\u8F93\u5165\u914D\u5BF9"}
                             : new String[]{"Generate", "Enter Code"},
                    tab[0],
                    k -> { tab[0] = k; run(); }
                );
                tabBar.setLayoutParams(new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                ));
                subHeadHost.addView(tabBar);

                if ("gen".equals(tab[0])) {
                    buildGenBody(act, p, s, sessionRef, showRelay, customRelay, bodyHost, footerHost, localServer, cb, dlg, this);
                } else {
                    buildInputBody(act, p, s, inputDraft, bodyHost, footerHost, cb, dlg);
                }
            }
        };
        rebuild.run();

        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("mesh.pair_sheet_gen"), null, subHeadHost, bodyHost, footerHost, false);
        return dlg[0];
    }

    private static PairingCodec.PairingSession ensureActiveSession(MeshLocalServer server, MeshTabView.Callbacks cb) {
        PairingCodec.PairingSession active = server != null ? server.getActiveSession() : null;
        if (active != null) return active;
        if (cb != null) cb.onGenerateLocalPair();
        return PairingCodec.createLocalSession(PairingCodec.detectLocalIpv4(), 18443, 600);
    }

    private static void buildGenBody(
        Activity act, FlxPalette p, FlxStrings s,
        PairingCodec.PairingSession[] sessionRef,
        boolean[] showRelay, String[] customRelay,
        LinearLayout body, LinearLayout footer,
        MeshLocalServer localServer, MeshTabView.Callbacks cb,
        Dialog[] dlg, Runnable rebuild
    ) {
        PairingCodec.PairingSession sess = sessionRef[0];
        boolean zh = s.isZh();

        // Target LAN bar: 2-line stacked left ("目标局域网" + "100.64.1.0/24") + right anchored dropdown
        LinearLayout lanBar = new LinearLayout(act);
        lanBar.setOrientation(LinearLayout.HORIZONTAL);
        lanBar.setGravity(Gravity.CENTER_VERTICAL);
        lanBar.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 9));
        lanBar.setPadding(FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 8));
        LinearLayout.LayoutParams lLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        lLp.bottomMargin = FlxUiKit.dp(act, 12); lanBar.setLayoutParams(lLp);

        LinearLayout lanLeft = new LinearLayout(act);
        lanLeft.setOrientation(LinearLayout.VERTICAL);
        lanLeft.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        TextView lanTitle = FlxUiKit.label(act, p, zh ? "\u76EE\u6807\u5C40\u57DF\u7F51" : "Target LAN", 12, true);
        lanTitle.setSingleLine(true); lanLeft.addView(lanTitle);
        TextView cidr = FlxUiKit.muted(act, p, "100.64.1.0/24", 11);
        cidr.setTypeface(Typeface.MONOSPACE); cidr.setSingleLine(true); lanLeft.addView(cidr);
        lanBar.addView(lanLeft);

        String[] lanKeys = {"default"}, lanLbls = {s.t("mesh.default_lan")};
        lanBar.addView(FlxDropdownPopup.caretButton(act, p, s.t("mesh.default_lan"), 12, true,
            anchor -> FlxDropdownPopup.show(anchor, p, lanKeys, lanLbls, "default", true, k -> { })));
        body.addView(lanBar);

        // Centered crisp white QR Card (scannable in BOTH Dark & Light themes)
        int qrPx = FlxUiKit.dp(act, 164);
        FrameLayout qrCard = new FrameLayout(act);
        qrCard.setBackground(FlxUiKit.roundedRect(act, Color.WHITE, p.borderHairline, 12));
        int qPad = FlxUiKit.dp(act, 10);
        qrCard.setPadding(qPad, qPad, qPad, qPad);
        LinearLayout.LayoutParams qLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        qLp.gravity = Gravity.CENTER_HORIZONTAL;
        qLp.bottomMargin = FlxUiKit.dp(act, 8);
        qrCard.setLayoutParams(qLp);

        ImageView qrIv = new ImageView(act);
        qrIv.setLayoutParams(new FrameLayout.LayoutParams(qrPx, qrPx));
        qrIv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        try {
            Bitmap bmp = FlxQrEncoder.renderBitmap(sess.uri, qrPx * 2, 0xFF111111, Color.WHITE);
            qrIv.setImageBitmap(bmp);
        } catch (Throwable ignored) { }
        qrCard.addView(qrIv);
        body.addView(qrCard);

        // Scan hint centered below QR
        TextView hint = FlxUiKit.muted(act, p,
            zh ? "\u5728\u53E6\u4E00\u53F0\u88C5\u6709 flx \u7684\u8BBE\u5907\u4E0A\u626B\u7801\u914D\u5BF9"
               : "Scan this QR code on another device running flx", 12);
        hint.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams hLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        hLp.bottomMargin = FlxUiKit.dp(act, 12);
        hint.setLayoutParams(hLp);
        body.addView(hint);

        // Pairing Link Card FIRST (matching primary bottom CTA "复制链接")
        body.addView(copyableFieldCard(act, p,
            zh ? "\u914D\u5BF9\u94FE\u63A5" : "Pairing Link",
            zh ? "\u590D\u5236\u94FE\u63A5" : "Copy Link",
            sess.uri, false,
            v -> copyAndToast(act, s, sess.uri)));

        // Short Pairing Code Card SECOND
        String shortCode = formatPairDisplayCode(sess);
        body.addView(copyableFieldCard(act, p,
            zh ? "\u77ED\u914D\u5BF9\u7801" : "Short Code",
            zh ? "\u590D\u5236\u77ED\u7801" : "Copy Code",
            shortCode, true,
            v -> copyAndToast(act, s, shortCode)));

        // Subtle security note
        TextView secNote = FlxUiKit.muted(act, p,
            zh ? "\u4EC5\u7528\u4E8E\u52A0\u5165\u5F53\u524D\u6240\u9009\u5C40\u57DF\u7F51 \u00B7 \u9996\u6B21\u8FDE\u63A5\u9700\u4F60\u624B\u52A8\u540C\u610F"
               : "Scoped to selected LAN only \u00B7 First connection requires manual approval", 11);
        LinearLayout.LayoutParams snLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        snLp.bottomMargin = FlxUiKit.dp(act, 8);
        secNote.setLayoutParams(snLp);
        body.addView(secNote);

        // Collapsible Custom Relay
        LinearLayout relayToggle = new LinearLayout(act);
        relayToggle.setOrientation(LinearLayout.HORIZONTAL);
        relayToggle.setGravity(Gravity.CENTER_VERTICAL);
        relayToggle.setPadding(0, FlxUiKit.dp(act, 4), 0, FlxUiKit.dp(act, 4));
        relayToggle.setOnClickListener(v -> { showRelay[0] = !showRelay[0]; rebuild.run(); });
        ImageView rc = new ImageView(act);
        rc.setImageDrawable(FlxIcons.create(
            showRelay[0] ? FlxIcons.Kind.CHEVRON_DOWN : FlxIcons.Kind.CHEVRON_RIGHT,
            p.textSecondary, FlxUiKit.dp(act, 14)
        ));
        LinearLayout.LayoutParams rcLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 14));
        rcLp.setMarginEnd(FlxUiKit.dp(act, 4));
        rc.setLayoutParams(rcLp);
        relayToggle.addView(rc);
        relayToggle.addView(FlxUiKit.muted(act, p, zh ? "\u9AD8\u7EA7\uFF1A\u81EA\u5B9A\u4E49\u4E2D\u7EE7" : "Advanced: Custom Relay", 12));
        body.addView(relayToggle);

        if (showRelay[0]) {
            EditText relayEt = FlxUiKit.inputField(act, p,
                zh ? "\u4F8B\u5982\uFF1Arelay.example.com:443" : "e.g. relay.example.com:443", customRelay[0]);
            relayEt.setTypeface(Typeface.MONOSPACE);
            LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            rLp.topMargin = FlxUiKit.dp(act, 4);
            relayEt.setLayoutParams(rLp);
            body.addView(relayEt);
        }

        // Sticky Footer: Regenerate + Copy Link
        View regenBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.REFRESH,
            zh ? "\u91CD\u65B0\u751F\u6210" : "Regenerate", false, v -> {
                if (cb != null) cb.onGenerateLocalPair();
                PairingCodec.PairingSession fresh = (localServer != null && localServer.getActiveSession() != null)
                    ? localServer.getActiveSession()
                    : PairingCodec.createLocalSession(PairingCodec.detectLocalIpv4(), 18443, 600);
                sessionRef[0] = fresh;
                rebuild.run();
            });
        LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        b1.setMarginEnd(FlxUiKit.dp(act, 8));
        regenBtn.setLayoutParams(b1);
        footer.addView(regenBtn);

        View copyBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.COPY,
            s.t("mesh.copy_pair"), true, v -> {
                copyAndToast(act, s, sess.uri);
                if (dlg[0] != null) dlg[0].dismiss();
            });
        copyBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        footer.addView(copyBtn);
    }

    private static void buildInputBody(
        Activity act, FlxPalette p, FlxStrings s,
        String[] inputDraft, LinearLayout body, LinearLayout footer,
        MeshTabView.Callbacks cb, Dialog[] dlg
    ) {
        EditText input = FlxUiKit.inputField(act, p, s.t("mesh.pair_hint"), inputDraft[0]);
        input.setSingleLine(false);
        input.setMinHeight(FlxUiKit.dp(act, 96));
        input.setGravity(Gravity.TOP | Gravity.START);
        input.setTypeface(Typeface.MONOSPACE);
        LinearLayout.LayoutParams inLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        inLp.bottomMargin = FlxUiKit.dp(act, 10);
        input.setLayoutParams(inLp);
        body.addView(input);

        // Action buttons: [Paste] [Image] [Scan]
        LinearLayout actRow = new LinearLayout(act);
        actRow.setOrientation(LinearLayout.HORIZONTAL);
        View pasteBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.CLIPBOARD, s.t("common.paste"), false, v -> {
            String clip = readClipboard(act);
            if (!clip.isEmpty()) {
                input.setText(clip);
                input.setSelection(clip.length());
            } else {
                Toast.makeText(act, s.isZh() ? "\u526A\u8D34\u677F\u4E3A\u7A7A" : "Clipboard is empty", Toast.LENGTH_SHORT).show();
            }
        });
        LinearLayout.LayoutParams p1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        p1.setMarginEnd(FlxUiKit.dp(act, 8));
        pasteBtn.setLayoutParams(p1);
        actRow.addView(pasteBtn);

        View imgBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.IMAGE, s.t("common.image"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
            if (cb != null) cb.onPickQrImage();
        });
        LinearLayout.LayoutParams p2 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        p2.setMarginEnd(FlxUiKit.dp(act, 8));
        imgBtn.setLayoutParams(p2);
        actRow.addView(imgBtn);

        View scanBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.SCAN, s.t("common.scan"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
            if (cb != null) cb.onScanQrPair();
        });
        scanBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        actRow.addView(scanBtn);
        body.addView(actRow);

        // Sticky footer: Cancel + Pair
        TextView cancel = FlxUiKit.secondaryButton(act, p, s.t("common.cancel"), v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        LinearLayout.LayoutParams c1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        c1.setMarginEnd(FlxUiKit.dp(act, 8));
        cancel.setLayoutParams(c1);
        footer.addView(cancel);

        TextView pair = FlxUiKit.primaryButton(act, p, s.t("mesh.probe_pair"), v -> {
            String raw = input.getText().toString().trim();
            if (!raw.isEmpty()) {
                if (cb != null) cb.onProbeAndPair(raw, "");
                if (dlg[0] != null) dlg[0].dismiss();
            }
        });
        pair.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.3f));
        footer.addView(pair);
    }

    private static View copyableFieldCard(
        Activity act, FlxPalette p, String label, String copyLabel,
        String value, boolean boldCode, View.OnClickListener onCopy
    ) {
        LinearLayout wrap = new LinearLayout(act);
        wrap.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams wLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        wLp.bottomMargin = FlxUiKit.dp(act, 10);
        wrap.setLayoutParams(wLp);

        LinearLayout hdr = new LinearLayout(act);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams hLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        hLp.bottomMargin = FlxUiKit.dp(act, 5);
        hdr.setLayoutParams(hLp);

        TextView lt = FlxUiKit.label(act, p, label, 12, true);
        lt.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(lt);

        LinearLayout copyChip = new LinearLayout(act);
        copyChip.setOrientation(LinearLayout.HORIZONTAL);
        copyChip.setGravity(Gravity.CENTER_VERTICAL);
        copyChip.setOnClickListener(onCopy);
        ImageView ci = new ImageView(act);
        ci.setImageDrawable(FlxIcons.create(FlxIcons.Kind.COPY, p.textSecondary, FlxUiKit.dp(act, 12)));
        LinearLayout.LayoutParams ciLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 12));
        ciLp.setMarginEnd(FlxUiKit.dp(act, 4));
        ci.setLayoutParams(ciLp);
        copyChip.addView(ci);
        copyChip.addView(FlxUiKit.label(act, p, copyLabel, 12, true));
        hdr.addView(copyChip);
        wrap.addView(hdr);

        TextView box = new TextView(act);
        box.setText(value);
        box.setTextColor(p.textPrimary);
        box.setTextSize(TypedValue.COMPLEX_UNIT_SP, boldCode ? 14 : 12);
        box.setTypeface(Typeface.MONOSPACE, boldCode ? Typeface.BOLD : Typeface.NORMAL);
        box.setSingleLine(true);
        box.setEllipsize(TextUtils.TruncateAt.END);
        box.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 8));
        box.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 8));
        box.setOnClickListener(onCopy);
        wrap.addView(box);
        return wrap;
    }

    private static String formatPairDisplayCode(PairingCodec.PairingSession sess) {
        String raw = sess.shortCode == null ? "" : sess.shortCode.replace("-", "");
        if (raw.length() >= 8) {
            return "FLX-" + raw.substring(0, 4) + "-" + raw.substring(4, 8);
        }
        return "FLX-" + sess.pin;
    }

    private static void copyAndToast(Activity act, FlxStrings s, String text) {
        ClipboardManager cm = (ClipboardManager) act.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-pair", text));
        Toast.makeText(act, s.t("common.copied"), Toast.LENGTH_SHORT).show();
    }

    static String readClipboard(Context ctx) {
        try {
            ClipboardManager cm = (ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null && cm.hasPrimaryClip() && cm.getPrimaryClip() != null && cm.getPrimaryClip().getItemCount() > 0) {
                CharSequence cs = cm.getPrimaryClip().getItemAt(0).coerceToText(ctx);
                return cs == null ? "" : cs.toString().trim();
            }
        } catch (Throwable ignored) { }
        return "";
    }
}
