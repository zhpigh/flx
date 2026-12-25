// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import dev.flx.android.mesh.FlxNearbyDiscoveryBridge;
import dev.flx.android.mesh.FlxNearbyDiscoveryBridge.HelpCategory;
import dev.flx.android.mesh.FlxNearbyDiscoveryBridge.NearbyDevice;
import java.util.List;

/**
 * Shared bottom Nearby Devices list (strictly 116dp / 2.5-row cap on mobile),
 * 6-digit SAS verification views (waiting & incoming request), and 5-category Connection Help.
 */
final class FlxPairSubViews {
    private FlxPairSubViews() { }

    interface NearbyActions {
        void onOpenHelp();
        void onRefreshNearby();
        void onSelectNearby(NearbyDevice dev);
    }

    static View buildNearbySection(
        Activity act, FlxPalette p, FlxStrings s,
        boolean scanning, List<NearbyDevice> devices, NearbyActions actions
    ) {
        boolean zh = s.isZh();
        LinearLayout sec = new LinearLayout(act);
        sec.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.topMargin = FlxUiKit.dp(act, 12);
        sec.setLayoutParams(sLp);
        sec.addView(FlxUiKit.hairline(act, p, 0));

        LinearLayout hdr = new LinearLayout(act);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPadding(0, FlxUiKit.dp(act, 10), 0, FlxUiKit.dp(act, 6));
        String title = scanning
            ? (zh ? "\u6B63\u5728\u626B\u63CF\u9644\u8FD1\u7684\u8BBE\u5907\u2026" : "Scanning nearby devices...")
            : (zh ? "\u9644\u8FD1\u7684\u8BBE\u5907" : "Nearby Devices");
        TextView tv = FlxUiKit.heading(act, p, title, 12);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(tv);
        if (scanning) {
            View sp = FlxUiBars.monochromeSpinner(act, p, 12);
            ((LinearLayout.LayoutParams) sp.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            hdr.addView(sp);
        }
        hdr.addView(FlxUiKit.ghostAction(act, p, zh ? "\u8FDE\u63A5\u5E2E\u52A9" : "Connection Help", v -> actions.onOpenHelp()));
        hdr.addView(FlxUiKit.ghostAction(act, p, zh ? "\u5237\u65B0" : "Refresh", v -> actions.onRefreshNearby()));
        sec.addView(hdr);

        // Strictly 116dp max height (2.5 rows) on mobile phones, 152dp on tablet
        boolean isTablet = act.getResources().getConfiguration().smallestScreenWidthDp >= 600;
        int capPx = FlxUiKit.dp(act, isTablet ? 152 : 116);
        MaxHeightScrollView sv = new MaxHeightScrollView(act, capPx);
        sv.setVerticalScrollBarEnabled(true);
        sv.setNestedScrollingEnabled(true);
        sv.setContentDescription("flx_nearby_list_scroll");

        LinearLayout list = new LinearLayout(act);
        list.setOrientation(LinearLayout.VERTICAL);
        if (devices == null || devices.isEmpty()) {
            TextView empty = FlxUiKit.muted(act, p,
                zh ? "\u6682\u672A\u53D1\u73B0\u540C\u5C40\u57DF\u7F51 flx \u8BBE\u5907" : "No nearby flx devices detected yet", 11);
            empty.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 10));
            empty.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 8));
            list.addView(empty);
        } else {
            for (int i = 0; i < devices.size(); i++) {
                NearbyDevice d = devices.get(i);
                LinearLayout row = new LinearLayout(act);
                row.setOrientation(LinearLayout.HORIZONTAL);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setBackground(FlxUiKit.pressableRect(act, p.bgExpand, p.borderHairline, 8, !p.isLightSurface, false));
                row.setPadding(FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 7), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 7));
                LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                if (i > 0) rLp.topMargin = FlxUiKit.dp(act, 6);
                row.setLayoutParams(rLp);

                FlxIcons.Kind ik = ("ios".equalsIgnoreCase(d.osKind) || "android".equalsIgnoreCase(d.osKind) || "harmonyos".equalsIgnoreCase(d.osKind))
                    ? FlxIcons.Kind.PHONE : FlxIcons.Kind.LAPTOP;
                ImageView iv = new ImageView(act);
                iv.setImageDrawable(FlxIcons.create(ik, p.textSecondary, FlxUiKit.dp(act, 16)));
                LinearLayout.LayoutParams iLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 16));
                iLp.setMarginEnd(FlxUiKit.dp(act, 8));
                iv.setLayoutParams(iLp);
                row.addView(iv);

                LinearLayout meta = new LinearLayout(act);
                meta.setOrientation(LinearLayout.VERTICAL);
                meta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                TextView nm = FlxUiKit.label(act, p, d.displayName, 12, true);
                nm.setSingleLine(true); nm.setEllipsize(TextUtils.TruncateAt.END);
                meta.addView(nm);
                String trustTxt = d.trusted ? (zh ? "\u5DF2\u4FE1\u4EFB" : "Trusted") : (zh ? "\u5C40\u57DF\u7F51\u53D1\u73B0" : "LAN Discovered");
                TextView sub = FlxUiKit.muted(act, p, d.osKind + " \u00B7 " + d.lanIp + " \u00B7 " + trustTxt, 10);
                sub.setSingleLine(true); sub.setEllipsize(TextUtils.TruncateAt.END);
                meta.addView(sub);
                row.addView(meta);

                String actLbl = d.trusted ? (zh ? "\u76F4\u8FDE" : "Direct") : (zh ? "\u8FDE\u63A5" : "Connect");
                TextView btn = d.trusted
                    ? FlxUiKit.secondaryButton(act, p, actLbl, v -> actions.onSelectNearby(d))
                    : FlxUiKit.primaryButton(act, p, actLbl, v -> actions.onSelectNearby(d));
                btn.setMinHeight(FlxUiKit.dp(act, 28));
                btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
                btn.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 3), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 3));
                row.addView(btn);
                row.setOnClickListener(v -> actions.onSelectNearby(d));
                list.addView(row);
            }
        }
        sv.addView(list);
        sec.addView(sv);

        TextView foot = FlxUiKit.muted(act, p,
            zh ? "\u540C\u4E00 Wi-Fi \u6216\u5C40\u57DF\u7F51\u4E2D\u7684 flx \u8BBE\u5907\u4F1A\u81EA\u52A8\u663E\u793A\u5728\u6B64"
               : "flx devices on the same Wi-Fi or LAN appear here automatically", 10);
        foot.setPadding(0, FlxUiKit.dp(act, 6), 0, 0);
        sec.addView(foot);
        return sec;
    }

    static void buildHelpView(
        Activity act, FlxPalette p, FlxStrings s, Dialog dlg,
        String pairUri, String shortCode, String[] selectedId, int[] serverTab,
        LinearLayout body, LinearLayout footer, Runnable onBackToMain, Runnable rebuild
    ) {
        boolean zh = s.isZh();
        List<HelpCategory> cats = FlxNearbyDiscoveryBridge.buildHelpCategories(pairUri, shortCode);
        body.addView(subNavBar(act, p, zh ? "\u8FDE\u63A5\u5E2E\u52A9" : "Connection Help", v -> {
            if (!selectedId[0].isEmpty()) { selectedId[0] = ""; rebuild.run(); }
            else onBackToMain.run();
        }));

        if (selectedId[0].isEmpty()) {
            for (int i = 0; i < cats.size(); i++) {
                HelpCategory c = cats.get(i);
                LinearLayout row = new LinearLayout(act);
                row.setOrientation(LinearLayout.HORIZONTAL);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setBackground(FlxUiKit.pressableRect(act, p.bgExpand, p.borderHairline, 9, !p.isLightSurface, false));
                row.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 10));
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                if (i > 0) lp.topMargin = FlxUiKit.dp(act, 8);
                row.setLayoutParams(lp);
                LinearLayout meta = new LinearLayout(act);
                meta.setOrientation(LinearLayout.VERTICAL);
                meta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                meta.addView(FlxUiKit.heading(act, p, zh ? c.titleZh : c.titleEn, 13));
                meta.addView(FlxUiKit.muted(act, p, zh ? c.descZh : c.descEn, 11));
                row.addView(meta);
                ImageView ch = new ImageView(act);
                ch.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CHEVRON_RIGHT, p.textMuted, FlxUiKit.dp(act, 14)));
                row.addView(ch);
                row.setOnClickListener(v -> { selectedId[0] = c.id; rebuild.run(); });
                body.addView(row);
            }
        } else {
            HelpCategory cur = null;
            for (HelpCategory c : cats) { if (c.id.equals(selectedId[0])) { cur = c; break; } }
            if (cur == null) return;
            TextView tt = FlxUiKit.heading(act, p, zh ? cur.titleZh : cur.titleEn, 14);
            tt.setPadding(0, 0, 0, FlxUiKit.dp(act, 8));
            body.addView(tt);
            String[] steps = zh ? cur.stepsZh : cur.stepsEn;
            for (int i = 0; i < steps.length; i++) {
                TextView st = FlxUiKit.muted(act, p, (i + 1) + ". " + steps[i], 12);
                st.setPadding(0, 0, 0, FlxUiKit.dp(act, 6));
                body.addView(st);
            }
            if (cur.cliCommand != null && !cur.cliCommand.isEmpty()) {
                if (cur.dockerCommand != null && !cur.dockerCommand.isEmpty()) {
                    LinearLayout seg = FlxUiKit.segmentedControl(act, p,
                        new String[]{"cli", "docker"},
                        zh ? new String[]{"Linux \u547D\u4EE4\u884C", "Docker \u5BB9\u5668"} : new String[]{"Linux CLI", "Docker"},
                        serverTab[0] == 1 ? "docker" : "cli",
                        k -> { serverTab[0] = "docker".equals(k) ? 1 : 0; rebuild.run(); });
                    LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                    );
                    slp.topMargin = FlxUiKit.dp(act, 6); slp.bottomMargin = FlxUiKit.dp(act, 8);
                    seg.setLayoutParams(slp);
                    body.addView(seg);
                }
                final String cmd = (serverTab[0] == 1 && cur.dockerCommand != null) ? cur.dockerCommand : cur.cliCommand;
                TextView code = new TextView(act);
                code.setText(cmd);
                code.setTextColor(p.textPrimary);
                code.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
                code.setTypeface(Typeface.MONOSPACE);
                code.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 8));
                code.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 9));
                body.addView(code);

                TextView copyCmd = FlxUiKit.primaryButton(act, p, zh ? "\u4E00\u952E\u590D\u5236\u547D\u4EE4" : "Copy Command", v -> {
                    ClipboardManager cm = (ClipboardManager) act.getSystemService(Context.CLIPBOARD_SERVICE);
                    if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-cmd", cmd));
                    FlxToast.show(dlg, act, zh ? "\u5DF2\u590D\u5236\u547D\u4EE4" : "Command copied");
                });
                copyCmd.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
                footer.addView(copyCmd);
            }
        }
    }

    static void buildSasView(
        Activity act, FlxPalette p, FlxStrings s, Dialog dlg,
        NearbyDevice dev, boolean incoming, boolean[] allowSubnet, boolean[] allowExit,
        LinearLayout body, LinearLayout footer, Runnable onBack, Runnable onConfirmed
    ) {
        boolean zh = s.isZh();
        body.addView(subNavBar(act, p, incoming
            ? (zh ? "\u5165\u7F51\u8BF7\u6C42\u786E\u8BA4" : "Join Request")
            : (zh ? "\u5B89\u5168\u6838\u5BF9\u7801\u786E\u8BA4" : "Security Verification"), v -> onBack.run()));

        LinearLayout card = new LinearLayout(act);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setGravity(Gravity.CENTER_HORIZONTAL);
        card.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 12));
        card.setPadding(FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 16), FlxUiKit.dp(act, 16));
        card.addView(FlxUiKit.heading(act, p, dev != null ? dev.displayName : "LAN Peer", 14));

        String sas = (dev != null && dev.sasCode != null && !dev.sasCode.isEmpty()) ? dev.sasCode : "482 917";
        TextView sasTv = new TextView(act);
        sasTv.setText(sas);
        sasTv.setTextColor(p.textPrimary);
        sasTv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 28);
        sasTv.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        sasTv.setPadding(0, FlxUiKit.dp(act, 10), 0, FlxUiKit.dp(act, 8));
        card.addView(sasTv);

        TextView note = FlxUiKit.muted(act, p,
            zh ? "\u8BF7\u786E\u8BA4\u53CC\u65B9\u5C4F\u5E55\u4E0A\u663E\u793A\u7684 6 \u4F4D\u5B89\u5168\u6838\u5BF9\u7801\u5B8C\u5168\u4E00\u81F4"
               : "Verify that both screens display the exact same 6-digit security code", 11);
        note.setGravity(Gravity.CENTER);
        card.addView(note);
        body.addView(card);

        if (incoming) {
            LinearLayout permBox = FlxUiKit.mobCard(act, p);
            ((LinearLayout.LayoutParams) permBox.getLayoutParams()).topMargin = FlxUiKit.dp(act, 10);
            permBox.addView(toggleRow(act, p, zh ? "\u5141\u8BB8\u8BBF\u95EE\u5B50\u7F51" : "Allow subnet access", allowSubnet));
            permBox.addView(FlxUiKit.hairline(act, p, 0));
            permBox.addView(toggleRow(act, p, zh ? "\u5141\u8BB8\u4F5C\u4E3A\u51FA\u53E3\u8282\u70B9" : "Allow as exit node", allowExit));
            body.addView(permBox);

            TextView rej = FlxUiKit.secondaryButton(act, p, zh ? "\u62D2\u7EDD" : "Reject", v -> onBack.run());
            TextView once = FlxUiKit.secondaryButton(act, p, zh ? "\u5141\u8BB8\u672C\u6B21" : "Allow Once", v -> {
                FlxToast.show(dlg, act, zh ? "\u5DF2\u5141\u8BB8\u672C\u6B21\u8FDE\u63A5" : "Allowed once"); onConfirmed.run();
            });
            TextView trust = FlxUiKit.primaryButton(act, p, zh ? "\u59CB\u7EC8\u4FE1\u4EFB" : "Always Trust", v -> {
                FlxToast.show(dlg, act, zh ? "\u5DF2\u6DFB\u52A0\u4E3A\u4FE1\u4EFB\u8BBE\u5907" : "Device trusted"); onConfirmed.run();
            });
            LinearLayout.LayoutParams f1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            f1.setMarginEnd(FlxUiKit.dp(act, 6)); rej.setLayoutParams(f1);
            LinearLayout.LayoutParams f2 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            f2.setMarginEnd(FlxUiKit.dp(act, 6)); once.setLayoutParams(f2);
            trust.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.1f));
            footer.addView(rej); footer.addView(once); footer.addView(trust);
        } else {
            TextView cancel = FlxUiKit.secondaryButton(act, p, zh ? "\u53D6\u6D88" : "Cancel", v -> onBack.run());
            LinearLayout.LayoutParams c1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            c1.setMarginEnd(FlxUiKit.dp(act, 8)); cancel.setLayoutParams(c1);
            TextView ok = FlxUiKit.primaryButton(act, p, zh ? "\u786E\u8BA4\u4E00\u81F4\u5E76\u8FDE\u63A5" : "Confirm & Connect", v -> {
                FlxToast.show(dlg, act, zh ? "\u5DF2\u786E\u8BA4\u5B89\u5168\u7801\uFF0C\u6B63\u5728\u8FDE\u63A5\u2026" : "Verified, connecting...");
                onConfirmed.run();
            });
            ok.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.3f));
            footer.addView(cancel); footer.addView(ok);
        }
    }

    private static View toggleRow(Activity act, FlxPalette p, String label, boolean[] state) {
        LinearLayout r = new LinearLayout(act);
        r.setOrientation(LinearLayout.HORIZONTAL);
        r.setGravity(Gravity.CENTER_VERTICAL);
        r.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 9));
        TextView tv = FlxUiKit.label(act, p, label, 12, false);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        r.addView(tv);
        r.addView(FlxUiKit.pillSwitch(act, p, state[0], true, 0, v -> state[0] = !state[0]));
        return r;
    }

    private static View subNavBar(Activity act, FlxPalette p, String title, View.OnClickListener onBack) {
        LinearLayout bar = new LinearLayout(act);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.bottomMargin = FlxUiKit.dp(act, 10);
        bar.setLayoutParams(lp);
        TextView back = FlxUiKit.secondaryButton(act, p, "< " + (title != null ? "\u8FD4\u56DE" : "Back"), onBack);
        back.setMinHeight(FlxUiKit.dp(act, 30));
        back.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        back.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4));
        bar.addView(back);
        TextView tv = FlxUiKit.heading(act, p, title, 13);
        tv.setPadding(FlxUiKit.dp(act, 10), 0, 0, 0);
        bar.addView(tv);
        return bar;
    }

    private static final class MaxHeightScrollView extends ScrollView {
        private final int maxHeightPx;
        MaxHeightScrollView(Context ctx, int maxHeightPx) { super(ctx); this.maxHeightPx = maxHeightPx; }
        @Override protected void onMeasure(int widthSpec, int heightSpec) {
            super.onMeasure(widthSpec, MeasureSpec.makeMeasureSpec(maxHeightPx, MeasureSpec.AT_MOST));
        }
    }
}
