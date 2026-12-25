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
        hdr.setPaddingRelative(0, FlxUiKit.dp(act, 10), 0, FlxUiKit.dp(act, 6));
        String title = scanning ? s.t("mesh.nearby_scanning") : s.t("mesh.nearby_title");
        TextView tv = FlxUiKit.heading(act, p, title, 12);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(tv);
        if (scanning) {
            View sp = FlxUiBars.monochromeSpinner(act, p, 12);
            ((LinearLayout.LayoutParams) sp.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            hdr.addView(sp);
        }
        hdr.addView(FlxUiKit.ghostAction(act, p, s.t("mesh.conn_help"), v -> actions.onOpenHelp()));
        hdr.addView(FlxUiKit.ghostAction(act, p, s.t("mesh.refresh"), v -> actions.onRefreshNearby()));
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
            TextView empty = FlxUiKit.muted(act, p, s.t("mesh.nearby_empty"), 11);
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
                row.setPaddingRelative(FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 7), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 7));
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
                String trustTxt = d.trusted ? s.t("mesh.trusted") : s.t("mesh.lan_discovered");
                TextView sub = FlxUiKit.muted(act, p, d.osKind + " \u00B7 " + d.lanIp + " \u00B7 " + trustTxt, 10);
                sub.setSingleLine(true); sub.setEllipsize(TextUtils.TruncateAt.END);
                meta.addView(sub);
                row.addView(meta);

                String actLbl = d.trusted ? s.t("mesh.direct_btn") : s.t("mesh.connect_btn");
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

        TextView foot = FlxUiKit.muted(act, p, s.t("mesh.nearby_foot"), 10);
        foot.setPaddingRelative(0, FlxUiKit.dp(act, 6), 0, 0);
        sec.addView(foot);
        return sec;
    }

    static void buildHelpView(
        Activity act, FlxPalette p, FlxStrings s, Dialog dlg,
        String pairUri, String shortCode, String[] selectedId, int[] serverTab,
        LinearLayout body, LinearLayout footer, Runnable onBackToMain, Runnable onOpenSelfSubnet, Runnable rebuild
    ) {
        List<HelpCategory> cats = FlxNearbyDiscoveryBridge.buildHelpCategories(pairUri, shortCode);
        body.addView(subNavBar(act, p, s, s.t("mesh.conn_help"), v -> {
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
                row.setPaddingRelative(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 10));
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                if (i > 0) lp.topMargin = FlxUiKit.dp(act, 8);
                row.setLayoutParams(lp);
                LinearLayout meta = new LinearLayout(act);
                meta.setOrientation(LinearLayout.VERTICAL);
                meta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
                meta.addView(FlxUiKit.heading(act, p, s.localized(c.titleZh, c.titleEn), 13));
                meta.addView(FlxUiKit.muted(act, p, s.localized(c.descZh, c.descEn), 11));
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
            TextView tt = FlxUiKit.heading(act, p, s.localized(cur.titleZh, cur.titleEn), 14);
            tt.setPadding(0, 0, 0, FlxUiKit.dp(act, 8));
            body.addView(tt);
            String[] steps = s.getLang() != null && s.getLang().startsWith("zh") ? cur.stepsZh : cur.stepsEn;
            for (int i = 0; i < steps.length; i++) {
                TextView st = FlxUiKit.muted(act, p, (i + 1) + ". " + steps[i], 12);
                st.setPadding(0, 0, 0, FlxUiKit.dp(act, 6));
                body.addView(st);
            }
            if (cur.cliCommand != null && !cur.cliCommand.isEmpty()) {
                if (cur.dockerCommand != null && !cur.dockerCommand.isEmpty()) {
                    LinearLayout seg = FlxUiKit.segmentedControl(act, p,
                        new String[]{"cli", "docker"},
                        new String[]{s.t("mesh.cli_linux"), s.t("mesh.cli_docker")},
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

                TextView copyCmd = FlxUiKit.primaryButton(act, p, s.t("mesh.copy_cmd"), v -> {
                    ClipboardManager cm = (ClipboardManager) act.getSystemService(Context.CLIPBOARD_SERVICE);
                    if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-cmd", cmd));
                    FlxToast.show(dlg, act, s.t("mesh.cmd_copied"));
                });
                copyCmd.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
                footer.addView(copyCmd);
            } else if ("subnet".equals(cur.id) && onOpenSelfSubnet != null) {
                TextView shareBtn = FlxUiKit.primaryButton(act, p, s.t("mesh.open_self_subnet"), v -> onOpenSelfSubnet.run());
                shareBtn.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
                footer.addView(shareBtn);
            }
        }
    }

    static void buildSasView(
        Activity act, FlxPalette p, FlxStrings s, Dialog dlg,
        NearbyDevice dev, boolean incoming, boolean[] allowSubnet, boolean[] allowExit,
        LinearLayout body, LinearLayout footer, Runnable onBack, Runnable onConfirmed
    ) {
        body.addView(subNavBar(act, p, s, incoming
            ? s.t("mesh.sas_join_title") : s.t("mesh.sas_verify_title"), v -> onBack.run()));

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

        TextView note = FlxUiKit.muted(act, p, s.t("mesh.sas_note"), 11);
        note.setGravity(Gravity.CENTER);
        card.addView(note);
        body.addView(card);

        if (incoming) {
            LinearLayout permBox = FlxUiKit.mobCard(act, p);
            ((LinearLayout.LayoutParams) permBox.getLayoutParams()).topMargin = FlxUiKit.dp(act, 10);
            permBox.addView(toggleRow(act, p, s.t("mesh.sas_allow_subnet"), allowSubnet));
            permBox.addView(FlxUiKit.hairline(act, p, 0));
            permBox.addView(toggleRow(act, p, s.t("mesh.sas_allow_exit"), allowExit));
            body.addView(permBox);

            TextView rej = FlxUiKit.secondaryButton(act, p, s.t("mesh.sas_reject"), v -> onBack.run());
            TextView once = FlxUiKit.secondaryButton(act, p, s.t("mesh.sas_once"), v -> {
                FlxToast.show(dlg, act, s.t("mesh.sas_once_toast")); onConfirmed.run();
            });
            TextView trust = FlxUiKit.primaryButton(act, p, s.t("mesh.sas_trust"), v -> {
                FlxToast.show(dlg, act, s.t("mesh.sas_trust_toast")); onConfirmed.run();
            });
            LinearLayout.LayoutParams f1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            f1.setMarginEnd(FlxUiKit.dp(act, 6)); rej.setLayoutParams(f1);
            LinearLayout.LayoutParams f2 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            f2.setMarginEnd(FlxUiKit.dp(act, 6)); once.setLayoutParams(f2);
            trust.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.1f));
            footer.addView(rej); footer.addView(once); footer.addView(trust);
        } else {
            TextView cancel = FlxUiKit.secondaryButton(act, p, s.t("common.cancel"), v -> onBack.run());
            LinearLayout.LayoutParams c1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            c1.setMarginEnd(FlxUiKit.dp(act, 8)); cancel.setLayoutParams(c1);
            TextView ok = FlxUiKit.primaryButton(act, p, s.t("mesh.sas_confirm"), v -> {
                FlxToast.show(dlg, act, s.t("mesh.sas_connecting"));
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

    private static View subNavBar(Activity act, FlxPalette p, FlxStrings s, String title, View.OnClickListener onBack) {
        LinearLayout bar = new LinearLayout(act);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.bottomMargin = FlxUiKit.dp(act, 10);
        bar.setLayoutParams(lp);
        TextView back = FlxUiKit.secondaryButton(act, p, "< " + s.t("common.back"), onBack);
        back.setMinHeight(FlxUiKit.dp(act, 30));
        back.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        back.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4));
        bar.addView(back);
        TextView tv = FlxUiKit.heading(act, p, title, 13);
        tv.setPaddingRelative(FlxUiKit.dp(act, 10), 0, 0, 0);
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
