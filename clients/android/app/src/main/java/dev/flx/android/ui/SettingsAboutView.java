// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Typeface;
import android.net.Uri;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

/**
 * Settings -> About subpage (`flx-design.html` 5-row About card + frameless brand logo).
 */
final class SettingsAboutView {
    private SettingsAboutView() { }

    static View build(Activity act, FlxPalette p, FlxStrings s, SettingsTabView.Callbacks cb) {
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);

        LinearLayout hero = new LinearLayout(act);
        hero.setOrientation(LinearLayout.VERTICAL);
        hero.setGravity(Gravity.CENTER_HORIZONTAL);
        hero.setPadding(0, FlxUiKit.dp(act, 16), 0, FlxUiKit.dp(act, 18));

        FrameLayout logoBox = new FrameLayout(act);
        logoBox.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 56), FlxUiKit.dp(act, 56)));
        logoBox.setBackground(FlxUiKit.roundedRect(act, p.bgCard, p.borderStrong, 15));
        ImageView logo = new ImageView(act);
        logo.setImageResource(p.isLightSurface
            ? dev.flx.android.R.drawable.ic_flx_logo_light
            : dev.flx.android.R.drawable.ic_flx_logo_dark);
        logo.setLayoutParams(new FrameLayout.LayoutParams(FlxUiKit.dp(act, 34), FlxUiKit.dp(act, 34), Gravity.CENTER));
        logoBox.addView(logo);
        hero.addView(logoBox);

        TextView brand = FlxUiKit.heading(act, p, "flx", 18);
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        bLp.topMargin = FlxUiKit.dp(act, 10);
        brand.setLayoutParams(bLp);
        hero.addView(brand);

        TextView tag = FlxUiKit.muted(act, p, s.t("set.about_tagline"), 12);
        LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        tLp.topMargin = FlxUiKit.dp(act, 3);
        tag.setLayoutParams(tLp);
        hero.addView(tag);
        root.addView(hero);

        LinearLayout card = FlxUiKit.mobCard(act, p);

        LinearLayout vRow = new LinearLayout(act);
        vRow.setOrientation(LinearLayout.HORIZONTAL);
        vRow.setGravity(Gravity.CENTER_VERTICAL);
        vRow.setMinimumHeight(FlxUiKit.dp(act, 52));
        vRow.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
        LinearLayout vLeft = new LinearLayout(act);
        vLeft.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams vlLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        vlLp.setMarginEnd(FlxUiKit.dp(act, 8));
        vLeft.setLayoutParams(vlLp);
        vLeft.addView(FlxUiKit.label(act, p, s.t("set.about_ver"), 13, true));
        TextView ver = FlxUiKit.muted(act, p, "v1.0.1 (Android arm64)", 11);
        ver.setTypeface(Typeface.MONOSPACE);
        vLeft.addView(ver);
        vRow.addView(vLeft);
        vRow.addView(smallBtn(act, p, s.t("set.about_check"), v ->
            Toast.makeText(act, s.t("set.about_latest"), Toast.LENGTH_SHORT).show()
        ));
        card.addView(vRow);
        card.addView(FlxUiKit.hairline(act, p, 0));

        LinearLayout pRow = new LinearLayout(act);
        pRow.setOrientation(LinearLayout.VERTICAL);
        pRow.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
        pRow.addView(FlxUiKit.label(act, p, s.t("set.about_privacy"), 13, true));
        TextView pVal = FlxUiKit.label(act, p, s.t("set.about_privacy_val"), 12, false);
        LinearLayout.LayoutParams pvLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        pvLp.topMargin = FlxUiKit.dp(act, 2);
        pVal.setLayoutParams(pvLp);
        pRow.addView(pVal);
        card.addView(pRow);
        card.addView(FlxUiKit.hairline(act, p, 0));

        LinearLayout lRow = rowBase(act, p, s.t("set.about_lic"));
        TextView lic = FlxUiKit.label(act, p, "Apache-2.0", 12, false);
        lic.setTypeface(Typeface.MONOSPACE);
        lRow.addView(lic);
        card.addView(lRow);
        card.addView(FlxUiKit.hairline(act, p, 0));

        LinearLayout hRow = rowBase(act, p, s.t("set.about_home"));
        hRow.addView(FlxUiKit.label(act, p, "GitHub \u2197", 12, false));
        hRow.setOnClickListener(v -> {
            try { act.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/zhpigh/flx"))); }
            catch (Exception ignored) { }
        });
        card.addView(hRow);
        card.addView(FlxUiKit.hairline(act, p, 0));

        LinearLayout fRow = rowBase(act, p, s.t("set.about_fb"));
        fRow.addView(smallBtn(act, p, s.t("set.about_fb_btn"), v -> cb.onOpenFeedback()));
        card.addView(fRow);

        root.addView(card);
        return root;
    }

    private static LinearLayout rowBase(Activity act, FlxPalette p, String label) {
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(FlxUiKit.dp(act, 46));
        row.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
        TextView kt = FlxUiKit.label(act, p, label, 13, true);
        kt.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(kt);
        return row;
    }

    private static TextView smallBtn(Activity act, FlxPalette p, String text, View.OnClickListener onClick) {
        TextView b = FlxUiKit.secondaryButton(act, p, text, onClick);
        b.setMinHeight(FlxUiKit.dp(act, 28));
        b.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        b.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 4));
        b.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        return b;
    }
}
