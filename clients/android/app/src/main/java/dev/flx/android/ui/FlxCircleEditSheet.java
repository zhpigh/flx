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
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import dev.flx.android.model.FlxWave3031Store;
import java.util.ArrayList;
import java.util.List;

/**
 * Create / Edit / Delete Mesh LAN Circle bottom sheet wired to `FlxWave3031Store` (`AND-15`).
 */
final class FlxCircleEditSheet {
    private FlxCircleEditSheet() { }

    static Dialog show(
        Activity act, FlxPalette p, FlxStrings s, FlxWave3031Store circleStore,
        CircleItem editing, Runnable onChanged
    ) {
        final Dialog[] dlg = new Dialog[1];
        boolean isEdit = editing != null;
        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);

        body.addView(FlxUiKit.muted(act, p, s.t("w31.circle_name_hint"), 11));
        EditText nameEt = FlxUiKit.inputField(act, p, s.t("w31.circle_name_hint"), isEdit ? editing.displayName : "");
        LinearLayout.LayoutParams lp1 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp1.topMargin = FlxUiKit.dp(act, 5); lp1.bottomMargin = FlxUiKit.dp(act, 12);
        nameEt.setLayoutParams(lp1);
        body.addView(nameEt);

        body.addView(FlxUiKit.muted(act, p, s.t("mesh.circle_cidr_lbl"), 11));
        String defaultCidr = isEdit ? editing.subnetCidr : ("100.64." + (circleStore.getCircles().size() + 1) + ".0/24");
        EditText cidrEt = FlxUiKit.inputField(act, p, "100.64.2.0/24", defaultCidr);
        cidrEt.setTypeface(Typeface.MONOSPACE);
        LinearLayout.LayoutParams lp2 = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp2.topMargin = FlxUiKit.dp(act, 5);
        cidrEt.setLayoutParams(lp2);
        body.addView(cidrEt);

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.CENTER_VERTICAL);
        if (isEdit && !dev.flx.android.model.FlxWave3031Models.PERSONAL_CIRCLE_ID.equals(editing.circleId)) {
            TextView del = FlxProxySheets.footerActionBtn(act, p, s.t("common.delete"), false, v -> {
                List<CircleItem> next = new ArrayList<>();
                for (CircleItem c : circleStore.getCircles()) if (!c.circleId.equals(editing.circleId)) next.add(c);
                circleStore.saveCircles(next);
                if (dlg[0] != null) dlg[0].dismiss();
                if (onChanged != null) onChanged.run();
            });
            del.setTextColor(p.statusDanger);
            del.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
            footer.addView(del);
        }
        View sp = new View(act);
        sp.setLayoutParams(new LinearLayout.LayoutParams(0, 1, 1f));
        footer.addView(sp);

        TextView cancel = FlxProxySheets.footerActionBtn(act, p, s.t("common.cancel"), false, v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        LinearLayout.LayoutParams c1 = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34));
        c1.setMarginEnd(FlxUiKit.dp(act, 8)); cancel.setLayoutParams(c1);
        footer.addView(cancel);

        TextView save = FlxProxySheets.footerActionBtn(act, p, s.t("common.save"), true, v -> {
            String nm = nameEt.getText().toString().trim();
            if (nm.isEmpty()) return;
            String cidr = cidrEt.getText().toString().trim();
            if (cidr.isEmpty()) cidr = defaultCidr;
            List<CircleItem> cur = new ArrayList<>(circleStore.getCircles());
            if (isEdit) {
                for (int i = 0; i < cur.size(); i++) {
                    CircleItem c = cur.get(i);
                    if (c.circleId.equals(editing.circleId)) {
                        cur.set(i, new CircleItem(c.circleId, nm, c.enabled, c.subnetSlot, cidr, c.gatewayIp, c.dnsSuffix, c.vpnShareMode, c.vpnShareTargetGroupId, c.peerCount));
                    }
                }
            } else {
                int slot = cur.size() + 1;
                String id = "lan-" + System.currentTimeMillis();
                cur.add(new CircleItem(id, nm, true, slot, cidr, "100.64." + slot + ".1", id + ".flx",
                    dev.flx.android.model.FlxWave3031Models.VPN_SHARE_DISABLED, "", 1));
            }
            circleStore.saveCircles(cur);
            if (dlg[0] != null) dlg[0].dismiss();
            if (onChanged != null) onChanged.run();
        });
        save.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
        footer.addView(save);

        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t(isEdit ? "mesh.circle_edit_title" : "mesh.circle_new_title"), null, body, footer, false);
        return dlg[0];
    }
}
