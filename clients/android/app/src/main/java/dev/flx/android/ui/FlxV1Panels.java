// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.os.Build;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.model.FlxFeedbackSanitizer;
import dev.flx.android.model.FlxFeedbackSanitizer.FeedbackPreview;
import dev.flx.android.model.FlxV1Models.HomeSummaryCell;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.Collections;
import java.util.List;

/**
 * Exact `flx-design.html` navigation chrome & themed Feedback Sheet:
 * - Phone bottom bar (`首页 / 代理 / 组网 / 反馈 / 设置`, crisp top hairline, `#F8F8F8` / `#131313`)
 * - Tablet sidebar (`首页 / 代理 / 组网` + footer `反馈 / 设置`)
 * - Feedback sheet following active Light/Dark theme with clean dismiss and local redaction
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
        nav.setBackgroundColor(p.barChrome());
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
            tv.setSingleLine(true);
            tv.setEllipsize(TextUtils.TruncateAt.END);
            tv.setGravity(Gravity.CENTER);
            tv.setPadding(FlxUiKit.dp(ctx, 2), 0, FlxUiKit.dp(ctx, 2), 0);
            if (Build.VERSION.SDK_INT >= 26) {
                tv.setAutoSizeTextTypeUniformWithConfiguration(8, 10, 1, TypedValue.COMPLEX_UNIT_SP);
            }
            if (active) tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
            LinearLayout.LayoutParams tl = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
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
        Context ctx, FlxPalette p, FlxStrings s, V1RuntimeState st, V1Callbacks cb, Runnable dismiss
    ) {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);

        box.addView(FlxUiKit.muted(ctx, p, s.t("fb.desc"), 12));

        EditText text = FlxUiKit.inputField(ctx, p, s.t("fb.hint"), st.feedbackText);
        text.setSingleLine(false);
        text.setMinLines(4);
        text.setGravity(Gravity.TOP | Gravity.START);
        LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        tLp.topMargin = FlxUiKit.dp(ctx, 10);
        tLp.bottomMargin = FlxUiKit.dp(ctx, 8);
        text.setLayoutParams(tLp);
        box.addView(text);

        EditText contact = FlxUiKit.inputField(ctx, p, s.t("fb.contact"), st.feedbackContact);
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        cLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        contact.setLayoutParams(cLp);
        box.addView(contact);

        LinearLayout diagCard = new LinearLayout(ctx);
        diagCard.setOrientation(LinearLayout.VERTICAL);
        diagCard.setBackground(FlxUiKit.roundedRect(ctx, p.bgExpand, p.borderHairline, 9));
        diagCard.setPadding(FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 11), FlxUiKit.dp(ctx, 10));

        LinearLayout diagTop = new LinearLayout(ctx);
        diagTop.setOrientation(LinearLayout.HORIZONTAL);
        diagTop.setGravity(Gravity.CENTER_VERTICAL);
        TextView diagTitle = FlxUiKit.label(ctx, p, s.t("fb.diag_title"), 12, false);
        diagTitle.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        diagTop.addView(diagTitle);

        LinearLayout previewBox = new LinearLayout(ctx);
        previewBox.setOrientation(LinearLayout.VERTICAL);
        previewBox.setVisibility(View.GONE);
        previewBox.setBackground(FlxUiKit.roundedRect(ctx, p.bgCard, p.borderHairline, 7));
        previewBox.setPadding(FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 10), FlxUiKit.dp(ctx, 8));
        LinearLayout.LayoutParams pvLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        pvLp.topMargin = FlxUiKit.dp(ctx, 8);
        previewBox.setLayoutParams(pvLp);
        previewBox.addView(FlxUiKit.muted(ctx, p, "v1.0.1 \u00B7 Android " + Build.VERSION.RELEASE + " \u00B7 " + s.t("set.about_privacy_val"), 11));

        TextView toggleView = FlxUiKit.ghostAction(ctx, p, s.t("fb.diag_view"), null);
        toggleView.setOnClickListener(v -> {
            boolean show = previewBox.getVisibility() != View.VISIBLE;
            previewBox.setVisibility(show ? View.VISIBLE : View.GONE);
            toggleView.setText(show ? s.t("fb.diag_hide") : s.t("fb.diag_view"));
        });
        diagTop.addView(toggleView);

        final boolean[] inc = {st.feedbackIncludeDiag};
        LinearLayout swWrap = new LinearLayout(ctx);
        swWrap.setPadding(FlxUiKit.dp(ctx, 6), 0, 0, 0);
        Runnable renderSw = new Runnable() {
            @Override public void run() {
                swWrap.removeAllViews();
                swWrap.addView(FlxUiKit.pillSwitch(ctx, p, inc[0], true, 0, v -> {
                    inc[0] = !inc[0];
                    st.feedbackIncludeDiag = inc[0];
                    run();
                }));
            }
        };
        renderSw.run();
        diagTop.addView(swWrap);
        diagCard.addView(diagTop);
        diagCard.addView(previewBox);
        box.addView(diagCard);

        LinearLayout btnRow = new LinearLayout(ctx);
        btnRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams brLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        brLp.topMargin = FlxUiKit.dp(ctx, 12);
        btnRow.setLayoutParams(brLp);

        TextView cancelBtn = FlxUiKit.secondaryButton(ctx, p, s.t("common.cancel"), v -> {
            if (dismiss != null) dismiss.run();
        });
        LinearLayout.LayoutParams c1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        c1.setMarginEnd(FlxUiKit.dp(ctx, 8));
        cancelBtn.setLayoutParams(c1);
        btnRow.addView(cancelBtn);

        TextView submitBtn = FlxUiKit.primaryButton(ctx, p, s.t("fb.submit_btn"), v -> {
            String raw = text.getText().toString().trim();
            if (raw.isEmpty()) return;
            st.feedbackText = "";
            st.feedbackContact = contact.getText().toString().trim();
            FeedbackPreview pv = FlxFeedbackSanitizer.buildPreview("bug", raw, s.getLang(), p.themeId, Collections.emptyList());
            st.lastBackupStatus = pv.id;
            Toast.makeText(ctx, s.t("fb.sent_toast"), Toast.LENGTH_SHORT).show();
            if (dismiss != null) dismiss.run();
            cb.onStateChanged();
        });
        submitBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.4f));
        btnRow.addView(submitBtn);
        box.addView(btnRow);
        return box;
    }
}
