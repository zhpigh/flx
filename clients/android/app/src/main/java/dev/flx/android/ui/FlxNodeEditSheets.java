// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.ArrayList;
import java.util.List;

/**
 * Subscription Edit (`fetchVia` + `userAgent`) & Node Edit (`protocol`, `host`, `port`, `dialerProxy`)
 * bottom sheets (`AND-12`).
 */
final class FlxNodeEditSheets {
    private FlxNodeEditSheets() { }

    static Dialog showEditSubSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, V1RuntimeState v1,
        String groupKey, Runnable onSaved
    ) {
        final Dialog[] dlg = new Dialog[1];
        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);

        String subUrl = store.getSubscriptions().isEmpty() ? "" : store.getSubscriptions().get(0);
        EditText urlEt = FlxUiKit.inputField(act, p, "https://...", subUrl);
        urlEt.setTypeface(Typeface.MONOSPACE);
        LinearLayout.LayoutParams uLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        uLp.bottomMargin = FlxUiKit.dp(act, 10);
        urlEt.setLayoutParams(uLp);
        body.addView(urlEt);

        body.addView(FlxUiKit.muted(act, p, s.t("nodes.sub_fetch_via"), 11));
        final String[] via = {v1.subFetchVia};
        LinearLayout viaSeg = FlxUiKit.segmentedControl(act, p, FlxV1Models.SUB_FETCH_VIA,
            new String[]{s.t("common.default"), s.t("rules.out_direct"), s.t("rules.out_proxy")},
            via[0], k -> via[0] = k);
        LinearLayout.LayoutParams vLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        vLp.topMargin = FlxUiKit.dp(act, 4); vLp.bottomMargin = FlxUiKit.dp(act, 10);
        viaSeg.setLayoutParams(vLp);
        body.addView(viaSeg);

        body.addView(FlxUiKit.muted(act, p, s.t("nodes.sub_ua"), 11));
        final String[] ua = {v1.subUserAgent};
        LinearLayout uaSeg = FlxUiKit.segmentedControl(act, p, FlxV1Models.SUB_USER_AGENTS,
            new String[]{"flx", "Clash", "Shadowrocket"}, ua[0], k -> ua[0] = k);
        LinearLayout.LayoutParams uaLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        uaLp.topMargin = FlxUiKit.dp(act, 4);
        uaSeg.setLayoutParams(uaLp);
        body.addView(uaSeg);

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        TextView cancel = FlxProxySheets.footerActionBtn(act, p, s.t("common.cancel"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        LinearLayout.LayoutParams c1 = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34));
        c1.setMarginEnd(FlxUiKit.dp(act, 8)); cancel.setLayoutParams(c1);
        footer.addView(cancel);

        TextView save = FlxProxySheets.footerActionBtn(act, p, s.t("common.save"), true, v -> {
            v1.subFetchVia = via[0];
            v1.subUserAgent = ua[0];
            String u = urlEt.getText().toString().trim();
            if (!u.isEmpty()) store.addSubscriptionUrl(u);
            if (dlg[0] != null) dlg[0].dismiss();
            if (onSaved != null) onSaved.run();
        });
        save.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
        footer.addView(save);

        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("nodes.edit_sub") + " \u00B7 " + groupKey, null, body, footer, false);
        return dlg[0];
    }

    static Dialog showEditNodeSheet(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store, FlxNode node, Runnable onSaved
    ) {
        final Dialog[] dlg = new Dialog[1];
        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);

        EditText nameEt = FlxUiKit.inputField(act, p, "Name", node.name);
        EditText protoEt = FlxUiKit.inputField(act, p, "VLESS / Hysteria2", node.protocol);
        EditText hostEt = FlxUiKit.inputField(act, p, "Host", node.server);
        EditText portEt = FlxUiKit.inputField(act, p, "443", String.valueOf(node.port));
        EditText dialerEt = FlxUiKit.inputField(act, p, s.t("nodes.dialer_proxy"), "");
        EditText[] fields = {nameEt, protoEt, hostEt, portEt, dialerEt};
        for (EditText et : fields) {
            et.setTypeface(Typeface.MONOSPACE);
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            lp.bottomMargin = FlxUiKit.dp(act, 8);
            et.setLayoutParams(lp);
            body.addView(et);
        }

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        TextView cancel = FlxProxySheets.footerActionBtn(act, p, s.t("common.cancel"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        LinearLayout.LayoutParams c1 = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34));
        c1.setMarginEnd(FlxUiKit.dp(act, 8)); cancel.setLayoutParams(c1);
        footer.addView(cancel);

        TextView save = FlxProxySheets.footerActionBtn(act, p, s.t("common.save"), true, v -> {
            String nm = nameEt.getText().toString().trim();
            String pr = protoEt.getText().toString().trim();
            String hs = hostEt.getText().toString().trim();
            int pt = node.port;
            try { pt = Integer.parseInt(portEt.getText().toString().trim()); } catch (Exception ignored) { }
            List<FlxNode> updated = new ArrayList<>();
            for (FlxNode n : store.getNodes()) {
                if (n.id.equals(node.id)) {
                    updated.add(new FlxNode(n.id, nm.isEmpty() ? n.name : nm, pr.isEmpty() ? n.protocol : pr,
                        hs.isEmpty() ? n.server : hs, pt, n.iso, n.group, n.rawUri, n.rttMs));
                } else {
                    updated.add(n);
                }
            }
            store.saveNodes(updated);
            if (dlg[0] != null) dlg[0].dismiss();
            if (onSaved != null) onSaved.run();
        });
        save.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
        footer.addView(save);

        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t("nodes.edit_node"), null, body, footer, false);
        return dlg[0];
    }
}
