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
        boolean zh = s.isZh();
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

        TextView title = FlxUiKit.heading(ctx, p, zh ? "\u5F00\u59CB\u4F7F\u7528 flx" : "Get started with flx", 18);
        title.setGravity(Gravity.CENTER);
        wrap.addView(title);

        TextView sub = FlxUiKit.muted(ctx, p,
            zh ? "\u5BFC\u5165\u8BA2\u9605\u5F00\u542F\u52A0\u5BC6\u4EE3\u7406\uFF0C\u6216\u5C06\u4F60\u7684\u6240\u6709\u8BBE\u5907\u8FDE\u6210\u4E13\u5C5E\u79C1\u5BC6\u7F51\u7EDC"
               : "Import a subscription for encrypted proxy, or unify your devices into a private network", 12);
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
        boolean zh = s.isZh();
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        card.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));
        card.addView(FlxUiKit.heading(ctx, p, sceneZero
            ? (zh ? "\u4EE3\u7406\u4E0A\u7F51" : "Proxy Access")
            : (zh ? "\u5C1A\u672A\u6DFB\u52A0\u8BA2\u9605\u6216\u8282\u70B9" : "No subscriptions or nodes yet"), 14));

        TextView sub = FlxUiKit.muted(ctx, p,
            zh ? "\u5BFC\u5165\u8BA2\u9605\u94FE\u63A5\u6216\u5355\u4E2A\u8282\u70B9\uFF0C\u6309\u89C4\u5219\u52A0\u5BC6\u8BBF\u95EE\u4E92\u8054\u7F51"
               : "Import a subscription link or node to browse with rule-based encryption", 12);
        LinearLayout.LayoutParams sLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        sLp.topMargin = FlxUiKit.dp(ctx, 4);
        sLp.bottomMargin = FlxUiKit.dp(ctx, 12);
        sub.setLayoutParams(sLp);
        card.addView(sub);

        View btn = FlxUiBars.iconTextButton(ctx, p, FlxIcons.Kind.PLUS,
            zh ? "\u6DFB\u52A0\u8BA2\u9605\u6216\u8282\u70B9" : "Add Subscription or Node", true, v -> onAddProxy.run());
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
        boolean zh = s.isZh();
        LinearLayout card = FlxUiKit.mobCard(ctx, p);
        card.setPadding(FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14), FlxUiKit.dp(ctx, 14));
        card.addView(FlxUiKit.heading(ctx, p, sceneZero
            ? (zh ? "\u8BBE\u5907\u7EC4\u7F51" : "Device Mesh")
            : (zh ? "\u8FDE\u63A5\u4F60\u7684\u6240\u6709\u8BBE\u5907" : "Connect all your devices"), 14));

        TextView sub = FlxUiKit.muted(ctx, p,
            zh ? "\u5C06\u7535\u8111\u3001\u624B\u673A\u3001\u670D\u52A1\u5668\u4E0E\u5185\u7F51\u8BBE\u5907\u8FDE\u6210\u4E00\u5F20\u4E13\u5C5E\u79C1\u5BC6\u7F51\u7EDC\uFF0C\u968F\u65F6\u968F\u5730\u5B89\u5168\u76F4\u8FDE"
               : "Unify your computers, phones, servers, and LAN devices into one private direct network", 12);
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
        boolean zh = s.isZh();
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ));

        View addBtn = FlxUiBars.iconTextButton(ctx, p, FlxIcons.Kind.PLUS,
            zh ? "\u6DFB\u52A0\u8BBE\u5907" : "Add Device", true, v -> onAddDevice.run());
        LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        b1.setMarginEnd(FlxUiKit.dp(ctx, 8));
        addBtn.setLayoutParams(b1);
        row.addView(addBtn);

        View shareBtn = FlxUiBars.iconTextButton(ctx, p, FlxIcons.Kind.SHARE,
            zh ? "\u5206\u4EAB\u94FE\u63A5" : "Share Link", false, v -> onShareLink.run());
        shareBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(shareBtn);
        return row;
    }
}
