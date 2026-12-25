// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxFeedbackSanitizer;
import dev.flx.android.model.FlxFeedbackSanitizer.FeedbackPreview;
import dev.flx.android.model.FlxV1Models.HomeSummaryCell;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.Collections;
import java.util.List;

/**
 * Pixel-faithful `flx-design.html` navigation chrome & zero-tab Feedback modal view:
 * - Phone bottom bar (`首页 / 代理 / 组网 / 反馈 / 设置`, localized, 0.5dp top hairline)
 * - Tablet sidebar (`首页 / 代理 / 组网` + footer `反馈 / 设置`)
 * - Zero-Tab Feedback modal with mandatory local redaction preview & explicit consent
 */
public final class FlxV1Panels {
    public interface V1Callbacks {
        void onExportBackupSaf();
        void onImportBackupSaf();
        void onResetPreferences();
        void onStateChanged();
    }

    public interface NavCallbacks {
        void onSelectTab(int tabIndex);
    }

    public static View buildTabletSidebar(Context ctx, FlxPalette p, FlxStrings s, int currentTab, NavCallbacks cb) {
        LinearLayout sb = new LinearLayout(ctx);
        sb.setOrientation(LinearLayout.VERTICAL);
        sb.setBackgroundColor(p.bgSidebar);
        sb.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 16), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12));
        sb.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 156), LinearLayout.LayoutParams.MATCH_PARENT));
        sb.addView(FlxUiKit.heading(ctx, p, "flx", 18));

        String[] primary = {s.t("tab.home"), s.t("tab.nodes"), s.t("tab.mesh")};
        for (int i = 0; i < 3; i++) {
            final int idx = i;
            sb.addView(sidebarButton(ctx, p, primary[i], currentTab == i, v -> cb.onSelectTab(idx)));
        }
        View spacer = new View(ctx);
        spacer.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        sb.addView(spacer);
        sb.addView(sidebarButton(ctx, p, s.t("tab.feedback"), false, v -> cb.onSelectTab(3)));
        sb.addView(sidebarButton(ctx, p, s.t("tab.settings"), currentTab == 4, v -> cb.onSelectTab(4)));
        return sb;
    }

    private static View sidebarButton(Context ctx, FlxPalette p, String label, boolean active, View.OnClickListener onClick) {
        TextView tv = FlxUiKit.label(ctx, p, label, 13, !active);
        tv.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8));
        tv.setMinHeight(FlxUiKit.dp(ctx, 36));
        tv.setGravity(Gravity.CENTER_VERTICAL);
        if (active) tv.setBackground(FlxUiKit.roundedRect(ctx, p.bgSidebarActive, 0, 7));
        tv.setOnClickListener(onClick);
        return tv;
    }

    public static View buildPhoneBottomNav(Context ctx, FlxPalette p, FlxStrings s, int currentTab, NavCallbacks cb) {
        LinearLayout nav = new LinearLayout(ctx);
        nav.setOrientation(LinearLayout.HORIZONTAL);
        nav.setBackgroundColor(p.bgCanvas);
        nav.setPadding(FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 10));

        FlxIcons.Kind[] icons = {
            FlxIcons.Kind.HOME, FlxIcons.Kind.NODES, FlxIcons.Kind.MESH,
            FlxIcons.Kind.FEEDBACK, FlxIcons.Kind.SETTINGS
        };
        String[] labels = {
            s.t("tab.home"), s.t("tab.nodes"), s.t("tab.mesh"),
            s.t("tab.feedback"), s.t("tab.settings")
        };

        for (int i = 0; i < 5; i++) {
            final int idx = i;
            boolean active = (currentTab == i && i != 3);
            int color = active ? p.textPrimary : p.textMuted;
            LinearLayout item = new LinearLayout(ctx);
            item.setOrientation(LinearLayout.VERTICAL);
            item.setGravity(Gravity.CENTER);
            item.setMinimumHeight(FlxUiKit.dp(ctx, 46));
            item.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            item.setOnClickListener(v -> cb.onSelectTab(idx));

            ImageView iv = new ImageView(ctx);
            iv.setImageDrawable(FlxIcons.create(icons[i], color, FlxUiKit.dp(ctx, 20)));
            iv.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(ctx, 20), FlxUiKit.dp(ctx, 20)));
            item.addView(iv);

            TextView tv = new TextView(ctx);
            tv.setText(labels[i]);
            tv.setTextColor(color);
            tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 10);
            if (active) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
            LinearLayout.LayoutParams tl = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            tl.topMargin = FlxUiKit.dp(ctx, 2);
            tv.setLayoutParams(tl);
            item.addView(tv);
            nav.addView(item);
        }
        return nav;
    }

    public static LinearLayout buildUniformHomeGrid(
        Context ctx, FlxPalette p, List<HomeSummaryCell> cells, boolean isTablet
    ) {
        LinearLayout box = FlxUiKit.mobCard(ctx, p);
        if (isTablet) {
            LinearLayout row = new LinearLayout(ctx);
            row.setOrientation(LinearLayout.HORIZONTAL);
            for (HomeSummaryCell cell : cells) row.addView(buildSummaryCell(ctx, p, cell));
            box.addView(row);
        } else {
            LinearLayout r1 = new LinearLayout(ctx);
            r1.setOrientation(LinearLayout.HORIZONTAL);
            r1.addView(buildSummaryCell(ctx, p, cells.get(0)));
            r1.addView(FlxUiKit.vHairline(ctx, p));
            r1.addView(buildSummaryCell(ctx, p, cells.get(1)));
            box.addView(r1);
            box.addView(FlxUiKit.hairline(ctx, p, 0));
            LinearLayout r2 = new LinearLayout(ctx);
            r2.setOrientation(LinearLayout.HORIZONTAL);
            r2.addView(buildSummaryCell(ctx, p, cells.get(2)));
            r2.addView(FlxUiKit.vHairline(ctx, p));
            r2.addView(buildSummaryCell(ctx, p, cells.get(3)));
            box.addView(r2);
        }
        return box;
    }

    private static View buildSummaryCell(Context ctx, FlxPalette p, HomeSummaryCell cell) {
        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setPadding(FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 12), FlxUiKit.dp(ctx, 10));
        col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        col.addView(FlxUiKit.muted(ctx, p, cell.line1Label, 10));
        col.addView(FlxUiKit.heading(ctx, p, cell.line2Value, 13));
        TextView l3 = FlxUiKit.muted(ctx, p, cell.line3Detail, 10);
        l3.setTypeface(Typeface.MONOSPACE);
        col.addView(l3);
        return col;
    }

    public static View buildZeroTabFeedbackView(
        Context ctx, FlxPalette p, V1RuntimeState st, V1Callbacks cb, Runnable dismiss
    ) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);

        box.addView(FlxUiKit.muted(ctx, p, "Zero silent telemetry. Diagnostics are redacted locally before you confirm.", 11));

        EditText text = FlxUiKit.inputField(ctx, p, "Describe an issue or suggestion...", st.feedbackText);
        text.setSingleLine(false);
        text.setMinLines(3);
        LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        tLp.topMargin = FlxUiKit.dp(ctx, 10);
        tLp.bottomMargin = FlxUiKit.dp(ctx, 8);
        text.setLayoutParams(tLp);
        box.addView(text);

        EditText contact = FlxUiKit.inputField(ctx, p, "Contact (optional)", st.feedbackContact);
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        cLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        contact.setLayoutParams(cLp);
        box.addView(contact);

        LinearLayout previewBox = new LinearLayout(ctx);
        previewBox.setOrientation(LinearLayout.VERTICAL);
        TextView previewTv = FlxUiKit.muted(ctx, p, "", 10);
        previewTv.setTypeface(Typeface.MONOSPACE);
        previewBox.addView(previewTv);

        CheckBox consent = new CheckBox(ctx);
        consent.setText("I reviewed the redacted preview and consent to submit");
        consent.setTextColor(p.textPrimary);
        consent.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        consent.setVisibility(View.GONE);
        previewBox.addView(consent);
        box.addView(previewBox);

        final FeedbackPreview[] holder = new FeedbackPreview[1];
        TextView sendBtn = FlxUiKit.primaryButton(ctx, p, "Preview Redacted Feedback", null);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.topMargin = FlxUiKit.dp(ctx, 10);
        sendBtn.setLayoutParams(sLp);
        sendBtn.setOnClickListener(v -> {
            String raw = text.getText().toString().trim();
            st.feedbackText = raw;
            st.feedbackContact = contact.getText().toString().trim();
            if (holder[0] == null) {
                if (raw.isEmpty()) return;
                FeedbackPreview pv = FlxFeedbackSanitizer.buildPreview("bug", raw, "zh-Hans", p.themeId, Collections.emptyList());
                holder[0] = pv;
                previewTv.setText("REDACTED (" + pv.redaction.totalRedactions + "): " + pv.sanitizedSummary);
                consent.setVisibility(View.VISIBLE);
                sendBtn.setText("Confirm & Stage Feedback");
            } else if (consent.isChecked()) {
                st.lastBackupStatus = "Feedback staged (" + holder[0].id + ")";
                cb.onStateChanged();
                if (dismiss != null) dismiss.run();
            }
        });
        box.addView(sendBtn);

        TextView foot = FlxUiKit.muted(ctx, p, "GitHub: zhpigh/flx \u00B7 feedback@flx.dev", 10);
        foot.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams fLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        fLp.topMargin = FlxUiKit.dp(ctx, 10);
        foot.setLayoutParams(fLp);
        box.addView(foot);
        return box;
    }
}
