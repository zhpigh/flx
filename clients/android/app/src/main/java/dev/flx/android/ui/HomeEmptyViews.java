// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.R;

/**
 * 1:1 `flx-design.html` Scene 0, Scene 1 (Proxy configured, Mesh empty),
 * and Scene 2 (Mesh configured, Proxy empty) cards for Android Mobile & Tablet:
 * - Scene 0 Mobile: vertically centered inside `ScrollView(fillViewport=true)` with zero scroll on standard phones.
 * - Scene 0 Tablet: 2-column capability grid.
 * - Symmetric empty-state CTA buttons keep crisp `+` and `↑` vector icons.
 */
final class HomeEmptyViews {
    private HomeEmptyViews() { }

    static View buildSceneZero(
        Context ctx, FlxPalette p, FlxStrings s, boolean isTablet,
        Runnable onAddProxy, Runnable onAddDevice, Runnable onShareLink
    ) {
        LinearLayout wrap = new LinearLayout(ctx);
        wrap.setOrientation(LinearLayout.VERTICAL);
        wrap.setGravity(Gravity.CENTER);
        wrap.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.MATCH_PARENT
        ));
        wrap.setPadding(FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 8), FlxUiKit.dp(ctx, 4), FlxUiKit.dp(ctx, 8));
        wrap.setContentDescription("flx_scene_zero_root");

        // Brand mark (flx bird logo, theme-adaptive)
        ImageView logo = new ImageView(ctx);
        logo.setImageResource(p.isLightSurface ? R.drawable.ic_flx_logo_light : R.drawable.ic_flx_logo_dark);
        int logoSz = FlxUiKit.dp(ctx, 42);
        LinearLayout.LayoutParams logoLp = new LinearLayout.LayoutParams(logoSz, logoSz);
        logoLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        logo.setLayoutParams(logoLp);
        wrap.addView(logo);

        TextView title = FlxUiKit.heading(ctx, p, s.t("home.empty_title"), 18);
        title.setGravity(Gravity.CENTER);
        wrap.addView(title);

        TextView sub = FlxUiKit.muted(ctx, p, s.t("home.empty_sub"), 12);
        sub.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams subLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        subLp.topMargin = FlxUiKit.dp(ctx, 4);
        subLp.bottomMargin = FlxUiKit.dp(ctx, 16);
        sub.setLayoutParams(subLp);
        wrap.addView(sub);

        View proxyCard = buildProxyEmptyCard(ctx, p, s, true, onAddProxy);
        View meshCard = buildMeshEmptyCard(ctx, p, s, true, onAddDevice, onShareLink);

        if (isTablet) {
            LinearLayout grid = new LinearLayout(ctx);
            grid.setOrientation(LinearLayout.HORIZONTAL);
            grid.setLayoutParams(new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ));
            LinearLayout.LayoutParams p1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            p1.setMarginEnd(FlxUiKit.dp(ctx, 12));
            proxyCard.setLayoutParams(p1);
            meshCard.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            grid.addView(proxyCard);
            grid.addView(meshCard);
            wrap.addView(grid);
        } else {
            wrap.addView(proxyCard);
            wrap.addView(meshCard);
        }
        return wrap;
    }

    static View buildProxyEmptyCard(
        Context ctx, FlxPalette p, FlxStrings s, boolean sceneZero, Runnable onAddProxy
    ) {
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        card.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));
        card.addView(FlxUiKit.heading(ctx, p, sceneZero ? s.t("home.empty_proxy_t0") : s.t("home.empty_proxy_t1"), 14));

        TextView sub = FlxUiKit.muted(ctx, p, s.t("home.empty_proxy_sub"), 12);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.topMargin = FlxUiKit.dp(ctx, 4);
        sLp.bottomMargin = FlxUiKit.dp(ctx, 12);
        sub.setLayoutParams(sLp);
        card.addView(sub);

        View btn = FlxUiBars.iconTextButton(ctx, p, FlxIcons.Kind.PLUS,
            s.t("home.empty_proxy_btn"), true, v -> onAddProxy.run());
        btn.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));
        card.addView(btn);
        return card;
    }

    static View buildMeshEmptyCard(
        Context ctx, FlxPalette p, FlxStrings s, boolean sceneZero,
        Runnable onAddDevice, Runnable onShareLink
    ) {
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        card.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));
        card.addView(FlxUiKit.heading(ctx, p, sceneZero ? s.t("home.empty_mesh_t0") : s.t("home.empty_mesh_t1"), 14));

        TextView sub = FlxUiKit.muted(ctx, p, s.t("home.empty_mesh_sub"), 12);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.topMargin = FlxUiKit.dp(ctx, 4);
        sLp.bottomMargin = FlxUiKit.dp(ctx, 12);
        sub.setLayoutParams(sLp);
        card.addView(sub);

        card.addView(buildSymmetricPairButtons(ctx, p, s, onAddDevice, onShareLink));
        return card;
    }

    static View buildSymmetricPairButtons(
        Context ctx, FlxPalette p, FlxStrings s,
        Runnable onAddDevice, Runnable onShareLink
    ) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));

        View addBtn = FlxUiBars.iconTextButton(ctx, p, FlxIcons.Kind.PLUS,
            s.t("mesh.add_device"), true, v -> onAddDevice.run());
        LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        b1.setMarginEnd(FlxUiKit.dp(ctx, 8));
        addBtn.setLayoutParams(b1);
        row.addView(addBtn);

        View shareBtn = FlxUiBars.iconTextButton(ctx, p, FlxIcons.Kind.SHARE,
            s.t("mesh.share_link"), false, v -> onShareLink.run());
        shareBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(shareBtn);
        return row;
    }
}
