// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Build;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.model.FlxFeedbackSanitizer;
import dev.flx.android.model.FlxFeedbackSanitizer.FeedbackPreview;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.vpn.FlxVpnService;
import java.util.Collections;

/**
 * Desktop-consistent Feedback Modal (`flx-design.html` `modal.type === 'feedback'` L9151-L9234),
 * floating cleanly over the current Mobile screen with full `navigationBars() | ime()` safe-area
 * padding, `minHeight >= 156dp` textarea, screenshot chips, optional contact, collapsible
 * sanitized diagnostics preview, community links, and sticky `取消` + `发送` footer.
 */
final class FlxFeedbackModal {
    private FlxFeedbackModal() { }

    static Dialog show(
        Activity act,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        V1RuntimeState st,
        FlxV1Panels.V1Callbacks v1Cb
    ) {
        final Dialog[] dlg = new Dialog[1];
        final boolean[] previewDiag = {false};
        final String[] submittedId = {""};

        LinearLayout bodyHost = new LinearLayout(act);
        bodyHost.setOrientation(LinearLayout.VERTICAL);
        LinearLayout footerHost = new LinearLayout(act);
        footerHost.setOrientation(LinearLayout.HORIZONTAL);

        Runnable rebuild = new Runnable() {
            @Override
            public void run() {
                bodyHost.removeAllViews();
                footerHost.removeAllViews();
                boolean zh = s.isZh();

                if (!submittedId[0].isEmpty()) {
                    buildSubmittedState(act, p, s, zh, submittedId[0], bodyHost, footerHost, dlg);
                    return;
                }

                // 1. Tall multiline EditText (minHeight = 156dp matching flx-design.html)
                EditText text = FlxUiKit.inputField(act, p, s.t("fb.hint"), st.feedbackText);
                text.setSingleLine(false);
                text.setMinHeight(FlxUiKit.dp(act, 156));
                text.setGravity(Gravity.TOP | Gravity.START);
                text.setBackground(FlxUiKit.roundedRect(act, p.bgCard, p.borderHairline, 11));
                text.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 11));
                text.setOnTouchListener((v, ev) -> {
                    if (v.hasFocus()) {
                        v.getParent().requestDisallowInterceptTouchEvent(true);
                        if ((ev.getAction() & MotionEvent.ACTION_MASK) == MotionEvent.ACTION_UP) {
                            v.getParent().requestDisallowInterceptTouchEvent(false);
                        }
                    }
                    return false;
                });
                LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                tLp.bottomMargin = FlxUiKit.dp(act, 10);
                text.setLayoutParams(tLp);
                bodyHost.addView(text);

                // 2. Add Screenshot button + removable chips
                LinearLayout imgRow = new LinearLayout(act);
                imgRow.setOrientation(LinearLayout.HORIZONTAL);
                imgRow.setGravity(Gravity.CENTER_VERTICAL);
                LinearLayout.LayoutParams irLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                irLp.bottomMargin = FlxUiKit.dp(act, 8);
                imgRow.setLayoutParams(irLp);

                String imgLbl = st.feedbackScreenshots.isEmpty()
                    ? s.t("fb.add_img")
                    : (s.t("fb.add_img") + " (" + st.feedbackScreenshots.size() + "/4)");
                View addImgBtn = FlxUiBars.iconTextButton(act, p, FlxIcons.Kind.IMAGE, imgLbl, false, v -> {
                    if (st.feedbackScreenshots.size() < 4) {
                        st.feedbackText = text.getText().toString();
                        if (dlg[0] != null) dlg[0].dismiss();
                        v1Cb.onPickFeedbackImage();
                    }
                });
                imgRow.addView(addImgBtn);
                bodyHost.addView(imgRow);

                if (!st.feedbackScreenshots.isEmpty()) {
                    LinearLayout chips = new LinearLayout(act);
                    chips.setOrientation(LinearLayout.HORIZONTAL);
                    LinearLayout.LayoutParams chLp = new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                    );
                    chLp.bottomMargin = FlxUiKit.dp(act, 8);
                    chips.setLayoutParams(chLp);
                    for (int i = 0; i < st.feedbackScreenshots.size(); i++) {
                        final int idx = i;
                        TextView chip = FlxUiKit.tagBadge(act, p, st.feedbackScreenshots.get(i) + " \u00D7", false);
                        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
                            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
                        );
                        cLp.setMarginEnd(FlxUiKit.dp(act, 6));
                        chip.setLayoutParams(cLp);
                        chip.setOnClickListener(v -> {
                            st.feedbackScreenshots.remove(idx);
                            run();
                        });
                        chips.addView(chip);
                    }
                    bodyHost.addView(chips);
                }

                // 3. Optional Contact input (full-width on Mobile matching flx-design.html)
                EditText contact = FlxUiKit.inputField(act, p, s.t("fb.contact"), st.feedbackContact);
                contact.setMinHeight(FlxUiKit.dp(act, 36));
                contact.setBackground(FlxUiKit.roundedRect(act, p.bgCard, p.borderHairline, 9));
                LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                cLp.bottomMargin = FlxUiKit.dp(act, 10);
                contact.setLayoutParams(cLp);
                bodyHost.addView(contact);

                // 4. Collapsible Sanitized Diagnostics Box
                LinearLayout diagBox = new LinearLayout(act);
                diagBox.setOrientation(LinearLayout.VERTICAL);
                diagBox.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 9));
                diagBox.setPadding(FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 9));
                LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                dLp.bottomMargin = FlxUiKit.dp(act, 10);
                diagBox.setLayoutParams(dLp);

                LinearLayout dRow = new LinearLayout(act);
                dRow.setOrientation(LinearLayout.HORIZONTAL);
                dRow.setGravity(Gravity.CENTER_VERTICAL);

                LinearLayout dMeta = new LinearLayout(act);
                dMeta.setOrientation(LinearLayout.VERTICAL);
                dMeta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                dMeta.addView(FlxUiKit.label(act, p, s.t("fb.diag_title"), 12, false));
                dMeta.addView(FlxUiKit.muted(act, p, s.t("fb.diag_sub"), 11));
                ((LinearLayout.LayoutParams) dMeta.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
                dRow.addView(dMeta);

                String pvLbl = previewDiag[0] ? (zh ? "\u6536\u8D77" : "Hide") : (zh ? "\u67E5\u770B" : "View");
                TextView pvBtn = FlxUiKit.ghostAction(act, p, pvLbl, v -> {
                    st.feedbackText = text.getText().toString();
                    st.feedbackContact = contact.getText().toString();
                    previewDiag[0] = !previewDiag[0];
                    run();
                });
                pvBtn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
                pvBtn.setPadding(FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 3), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 3));
                dRow.addView(pvBtn);

                View sw = FlxUiKit.pillSwitch(act, p, st.feedbackIncludeDiag, true, 0, v -> {
                    st.feedbackText = text.getText().toString();
                    st.feedbackContact = contact.getText().toString();
                    st.feedbackIncludeDiag = !st.feedbackIncludeDiag;
                    run();
                });
                ((LinearLayout.LayoutParams) sw.getLayoutParams()).setMarginStart(FlxUiKit.dp(act, 4));
                dRow.addView(sw);
                diagBox.addView(dRow);

                if (previewDiag[0]) {
                    diagBox.addView(buildDiagPreviewCard(act, p, s, store, zh));
                }
                bodyHost.addView(diagBox);

                // 5. Community Links Row (GitHub / Community / Email)
                LinearLayout links = new LinearLayout(act);
                links.setOrientation(LinearLayout.HORIZONTAL);
                links.setGravity(Gravity.CENTER_VERTICAL);
                links.addView(FlxUiKit.ghostAction(act, p, "GitHub", v -> {
                    try { act.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/zhpigh/flx"))); }
                    catch (Exception ignored) { }
                }));
                links.addView(FlxUiKit.muted(act, p, " \u00B7 ", 11));
                links.addView(FlxUiKit.ghostAction(act, p, zh ? "\u4EA4\u6D41\u7FA4" : "Community", v ->
                    Toast.makeText(act, "github.com/zhpigh/flx/discussions", Toast.LENGTH_SHORT).show()));
                links.addView(FlxUiKit.muted(act, p, " \u00B7 ", 11));
                links.addView(FlxUiKit.ghostAction(act, p, zh ? "\u90AE\u4EF6" : "Email", v -> {
                    ClipboardManager cm = (ClipboardManager) act.getSystemService(Context.CLIPBOARD_SERVICE);
                    if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-email", "feedback@flx.dev"));
                    Toast.makeText(act, s.t("common.copied") + " feedback@flx.dev", Toast.LENGTH_SHORT).show();
                }));
                bodyHost.addView(links);

                // 6. Sticky Bottom Footer: Cancel + Send
                TextView cancelBtn = FlxUiKit.secondaryButton(act, p, s.t("common.cancel"), v -> {
                    st.feedbackText = text.getText().toString();
                    st.feedbackContact = contact.getText().toString();
                    if (dlg[0] != null) dlg[0].dismiss();
                });
                LinearLayout.LayoutParams f1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
                f1.setMarginEnd(FlxUiKit.dp(act, 8));
                cancelBtn.setLayoutParams(f1);
                footerHost.addView(cancelBtn);

                TextView sendBtn = FlxUiKit.primaryButton(act, p, zh ? "\u53D1\u9001" : "Send", v -> {
                    String raw = text.getText().toString().trim();
                    if (raw.isEmpty() && st.feedbackScreenshots.isEmpty()) return;
                    st.feedbackText = "";
                    st.feedbackContact = contact.getText().toString().trim();
                    FeedbackPreview pv = FlxFeedbackSanitizer.buildPreview("bug",
                        raw.isEmpty() ? "screenshot_feedback" : raw, s.getLang(), p.themeId, Collections.emptyList());
                    String shortId = pv.id.length() > 6 ? pv.id.substring(0, 6).toUpperCase() : "OK";
                    submittedId[0] = "FB-" + shortId;
                    st.feedbackScreenshots.clear();
                    Toast.makeText(act, s.t("fb.sent_toast"), Toast.LENGTH_SHORT).show();
                    run();
                });
                boolean readyInit = !(st.feedbackText == null ? "" : st.feedbackText.trim()).isEmpty()
                    || !st.feedbackScreenshots.isEmpty();
                sendBtn.setAlpha(readyInit ? 1f : 0.45f);
                sendBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.3f));
                footerHost.addView(sendBtn);

                text.addTextChangedListener(new TextWatcher() {
                    @Override public void beforeTextChanged(CharSequence cs, int a, int b, int c) { }
                    @Override public void onTextChanged(CharSequence cs, int a, int b, int c) { }
                    @Override public void afterTextChanged(Editable e) {
                        st.feedbackText = e == null ? "" : e.toString();
                        boolean ready = !st.feedbackText.trim().isEmpty() || !st.feedbackScreenshots.isEmpty();
                        sendBtn.setAlpha(ready ? 1f : 0.45f);
                    }
                });
            }
        };
        rebuild.run();

        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("fb.title"), null, bodyHost, footerHost, false);
        return dlg[0];
    }

    private static View buildDiagPreviewCard(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, boolean zh
    ) {
        LinearLayout card = new LinearLayout(act);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(FlxUiKit.roundedRect(act, p.bgCard, p.borderHairline, 7));
        card.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 8));
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        cLp.topMargin = FlxUiKit.dp(act, 8);
        card.setLayoutParams(cLp);

        String modeName;
        if (!FlxVpnService.isTunnelActive()) {
            modeName = zh ? "\u672A\u5F00\u542F" : "Off";
        } else {
            String rm = store.getRoutingMode();
            modeName = "global".equals(rm) ? s.t("home.mode_global")
                : ("direct".equals(rm) ? s.t("home.mode_direct") : s.t("home.mode_rule"));
        }
        card.addView(kvRow(act, p, zh ? "\u8F6F\u4EF6\u7248\u672C" : "Version", "v1.0.1", true, p.textPrimary));
        card.addView(kvRow(act, p, zh ? "\u7CFB\u7EDF\u73AF\u5883" : "System", "Android " + Build.VERSION.RELEASE, false, p.textPrimary));
        card.addView(kvRow(act, p, zh ? "\u4EE3\u7406\u6A21\u5F0F" : "Proxy Mode", modeName, false, p.textPrimary));
        card.addView(kvRow(act, p, zh ? "\u9690\u79C1\u4FDD\u62A4" : "Privacy",
            zh ? "\u5DF2\u9690\u85CF\u654F\u611F\u4FE1\u606F" : "Sensitive data redacted", false, p.statusSuccess));
        return card;
    }

    private static View kvRow(Activity act, FlxPalette p, String k, String v, boolean mono, int valColor) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setPadding(0, FlxUiKit.dp(act, 2), 0, FlxUiKit.dp(act, 2));
        TextView kt = FlxUiKit.muted(act, p, k, 11);
        kt.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(kt);
        TextView vt = new TextView(act);
        vt.setText(v);
        vt.setTextColor(valColor);
        vt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        if (mono) vt.setTypeface(Typeface.MONOSPACE);
        row.addView(vt);
        return row;
    }

    private static void buildSubmittedState(
        Activity act, FlxPalette p, FlxStrings s, boolean zh, String refId,
        LinearLayout bodyHost, LinearLayout footerHost, Dialog[] dlg
    ) {
        LinearLayout box = new LinearLayout(act);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setGravity(Gravity.CENTER_HORIZONTAL);
        box.setPadding(FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 20), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 14));

        FrameLayout badge = new FrameLayout(act);
        int bSz = FlxUiKit.dp(act, 40);
        badge.setLayoutParams(new LinearLayout.LayoutParams(bSz, bSz));
        badge.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderStrong, 20));
        ImageView okIc = new ImageView(act);
        okIc.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHECK, p.statusSuccess, FlxUiKit.dp(act, 20)));
        okIc.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(act, 20), FlxUiKit.dp(act, 20), Gravity.CENTER));
        badge.addView(okIc);
        ((LinearLayout.LayoutParams) badge.getLayoutParams()).bottomMargin = FlxUiKit.dp(act, 10);
        box.addView(badge);

        box.addView(FlxUiKit.heading(act, p, zh ? "\u611F\u8C22\u4F60\u7684\u53CD\u9988" : "Thank you for your feedback", 15));
        TextView msg = FlxUiKit.muted(act, p,
            zh ? "\u6211\u4EEC\u5DF2\u6536\u5230\u8FD9\u6761\u5185\u5BB9\uFF0C\u4F1A\u5C3D\u5FEB\u67E5\u770B\u5E76\u6301\u7EED\u6539\u8FDB\u3002"
               : "We received your note and will review it soon.", 12);
        msg.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams mLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        mLp.topMargin = FlxUiKit.dp(act, 6);
        msg.setLayoutParams(mLp);
        box.addView(msg);

        TextView idTv = FlxUiKit.muted(act, p, refId, 11);
        idTv.setTypeface(Typeface.MONOSPACE);
        LinearLayout.LayoutParams iLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        iLp.topMargin = FlxUiKit.dp(act, 6);
        idTv.setLayoutParams(iLp);
        box.addView(idTv);
        bodyHost.addView(box);

        TextView okBtn = FlxUiKit.primaryButton(act, p, zh ? "\u597D\u7684" : s.t("common.done"), v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        okBtn.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        footerHost.addView(okBtn);
    }
}
