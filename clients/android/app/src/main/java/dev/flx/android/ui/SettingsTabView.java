// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;

/**
 * Settings tab: V1 6-section layout with pure-neutral dual-theme selector (`system | light | dark`),
 * Open Access (HTTP-only), System Permissions (VpnService/Battery), `.flxbackup` SAF, and About.
 */
public final class SettingsTabView {
    public interface Callbacks {
        void onSelectLocale(String localeId);
        void onSelectTheme(String themeId);
    }

    private static final String[][] LOCALES = {
        {"system", "System"},
        {"zh-Hans", "简体中文"},
        {"en", "English"},
        {"ja", "日本語"},
        {"ko", "한국어"},
        {"de", "Deutsch"},
        {"es", "Español"}
    };

    private static final String[][] THEMES = {
        {"system", "System"},
        {"light", "Light"},
        {"dark", "Dark"}
    };

    public static View build(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxStateStore store,
        FlxWave3031Controller w31,
        V1RuntimeState v1State,
        FlxV1Panels.V1Callbacks v1Cb,
        Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);

        // Language Card
        LinearLayout langCard = FlxUiKit.card(ctx, p, 18);
        langCard.addView(FlxUiKit.heading(ctx, p, s.t("settings.language"), 16));
        String curLoc = store.getLocaleId();
        for (int i = 0; i < LOCALES.length; i++) {
            final String id = LOCALES[i][0];
            String label = "system".equals(id) ? s.t("settings.follow_system") : LOCALES[i][1];
            langCard.addView(choiceRow(ctx, p, label, id, id.equals(curLoc), v -> cb.onSelectLocale(id)));
        }
        root.addView(langCard);

        // Appearance Card
        LinearLayout themeCard = FlxUiKit.card(ctx, p, 18);
        themeCard.addView(FlxUiKit.heading(ctx, p, s.t("settings.theme"), 16));
        String curTheme = store.getThemeId();
        for (int i = 0; i < THEMES.length; i++) {
            final String id = THEMES[i][0];
            String label = "system".equals(id) ? s.t("settings.follow_system") : THEMES[i][1];
            themeCard.addView(choiceRow(ctx, p, label, id, id.equals(curTheme), v -> cb.onSelectTheme(id)));
        }
        root.addView(themeCard);

        if (w31 != null) {
            root.addView(FlxWave3031Views.buildFeedbackCard(
                ctx, p, s, w31.showFeedbackPanel, w31.feedbackKind,
                w31.feedbackDraftSummary, w31.feedbackPreview, w31.feedbackConsented,
                w31.feedbackStatusNote, w31.feedbackCallbacks()
            ));
        }

        if (v1State != null && v1Cb != null) {
            root.addView(FlxV1Panels.buildV1SettingsExtras(ctx, p, v1State, v1Cb));
        }

        // Sovereignty & Version Card
        LinearLayout infoCard = FlxUiKit.card(ctx, p, 18);
        infoCard.addView(FlxUiKit.heading(ctx, p, "flx", 16));
        TextView body = FlxUiKit.label(ctx, p, s.t("settings.sovereignty"), 13, true);
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        bLp.topMargin = FlxUiKit.dp(ctx, 6);
        body.setLayoutParams(bLp);
        infoCard.addView(body);

        infoCard.addView(FlxUiKit.hairline(ctx, p, 12));

        LinearLayout verRow = new LinearLayout(ctx);
        verRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView verLabel = FlxUiKit.label(ctx, p, s.t("settings.version"), 13, true);
        verLabel.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        verRow.addView(verLabel);
        TextView verVal = FlxUiKit.label(ctx, p, "0.1.0 (dev.flx.android)", 13, false);
        verVal.setTypeface(Typeface.MONOSPACE);
        verRow.addView(verVal);
        infoCard.addView(verRow);

        root.addView(infoCard);
        return root;
    }

    private static View choiceRow(
        Context ctx,
        FlxPalette p,
        String label,
        String code,
        boolean selected,
        View.OnClickListener onClick
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(FlxUiKit.dp(ctx, 48));
        row.setOnClickListener(onClick);
        row.setPadding(FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 6), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 6));
        if (selected) {
            row.setBackground(FlxUiKit.roundedRect(ctx, p.accentSoft, 0, 10));
        }
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.topMargin = FlxUiKit.dp(ctx, 6);
        row.setLayoutParams(lp);

        TextView tv = FlxUiKit.label(ctx, p, label, 15, false);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        if (selected) {
            tv.setTextColor(p.accent);
            tv.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        }
        row.addView(tv);

        TextView codeView = FlxUiKit.label(ctx, p, code, 12, true);
        codeView.setTypeface(Typeface.MONOSPACE);
        row.addView(codeView);
        return row;
    }
}
