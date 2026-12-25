// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.graphics.Typeface;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import java.util.List;

/**
 * Full V1 Device Edit Bottom Sheet (`AND-04`) for both Self (`本机设置`) and Peer (`编辑设备`):
 * - Rename, LAN circles + per-LAN IP, Exit Node toggle, `共享所在物理内网` + CIDR input,
 *   Self `隐身模式` (`shieldsUp`), and Peer Delete with confirmation dialog.
 */
final class FlxDeviceEditSheet {
    private FlxDeviceEditSheet() { }

    static Dialog show(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store,
        FlxRulesAuditStore rulesStore, V1RuntimeState v1, List<CircleItem> circles,
        boolean isSelf, boolean preEnableSubnet, Runnable onChanged
    ) {
        final Dialog[] dlg = new Dialog[1];
        if (isSelf && preEnableSubnet) v1.subnetSharingEnabled = true;

        String defaultName = isSelf
            ? ((v1.selfDeviceName != null && !v1.selfDeviceName.isEmpty()) ? v1.selfDeviceName
                : ((Build.MODEL != null && !Build.MODEL.isEmpty()) ? Build.MODEL : "Android"))
            : store.getPeerName();
        String initIp = isSelf ? store.getMeshVirtualIp() : store.getPeerEndpoint();

        final boolean[] exitOn = {v1.allowExitNode};
        final boolean[] subnetOn = {v1.subnetSharingEnabled};
        final boolean[] stealthOn = {v1.shieldsUp};

        LinearLayout body = new LinearLayout(act);
        body.setOrientation(LinearLayout.VERTICAL);

        body.addView(FlxUiKit.muted(act, p, s.t("mesh.dev_name_lbl"), 11));
        EditText nameEt = FlxUiKit.inputField(act, p, defaultName, defaultName);
        LinearLayout.LayoutParams nLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        nLp.topMargin = FlxUiKit.dp(act, 5); nLp.bottomMargin = FlxUiKit.dp(act, 12);
        nameEt.setLayoutParams(nLp);
        body.addView(nameEt);

        // LAN circles + per-LAN virtual IP
        body.addView(FlxUiKit.muted(act, p, s.t("mesh.dev_lans_lbl"), 11));
        LinearLayout lanCard = FlxUiKit.mobCard(act, p);
        ((LinearLayout.LayoutParams) lanCard.getLayoutParams()).topMargin = FlxUiKit.dp(act, 5);
        List<CircleItem> list = (circles == null || circles.isEmpty())
            ? java.util.Collections.singletonList(CircleItem.createDefaultPersonal()) : circles;
        final EditText[] primaryIpRef = {null};
        for (int i = 0; i < list.size(); i++) {
            if (i > 0) lanCard.addView(FlxUiKit.hairline(act, p, 0));
            CircleItem c = list.get(i);
            LinearLayout r = new LinearLayout(act);
            r.setOrientation(LinearLayout.HORIZONTAL);
            r.setGravity(Gravity.CENTER_VERTICAL);
            r.setPaddingRelative(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 8));
            boolean isDefault = dev.flx.android.model.FlxWave3031Models.PERSONAL_CIRCLE_ID.equals(c.circleId);
            TextView lbl = FlxUiKit.label(act, p, isDefault ? s.t("mesh.default_lan") : c.displayName, 13, false);
            lbl.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            r.addView(lbl);
            EditText ipEt = FlxUiKit.inputField(act, p, "100.64.1.10", i == 0 ? initIp : "100.64." + (i + 1) + ".10");
            ipEt.setTypeface(Typeface.MONOSPACE);
            ipEt.setMinHeight(FlxUiKit.dp(act, 30));
            ipEt.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 124), LinearLayout.LayoutParams.WRAP_CONTENT));
            if (i == 0) primaryIpRef[0] = ipEt;
            r.addView(ipEt);
            lanCard.addView(r);
        }
        body.addView(lanCard);

        // Network sharing & privacy card
        body.addView(FlxUiKit.muted(act, p, s.t("mesh.dev_privacy_lbl"), 11));
        LinearLayout privCard = FlxUiKit.mobCard(act, p);
        ((LinearLayout.LayoutParams) privCard.getLayoutParams()).topMargin = FlxUiKit.dp(act, 5);

        privCard.addView(switchRow(act, p, s.t("mesh.dev_exit_toggle"), exitOn[0], on -> exitOn[0] = on));
        privCard.addView(FlxUiKit.hairline(act, p, 0));

        EditText cidrEt = FlxUiKit.inputField(act, p, s.t("mesh.dev_subnet_hint"), v1.subnetRoutes);
        cidrEt.setTypeface(Typeface.MONOSPACE);
        LinearLayout.LayoutParams cLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        cLp.setMarginStart(FlxUiKit.dp(act, 12)); cLp.setMarginEnd(FlxUiKit.dp(act, 12));
        cLp.bottomMargin = FlxUiKit.dp(act, 10);
        cidrEt.setLayoutParams(cLp);
        cidrEt.setVisibility(subnetOn[0] ? View.VISIBLE : View.GONE);

        privCard.addView(switchRow(act, p, s.t("mesh.dev_subnet_toggle"), subnetOn[0], on -> {
            subnetOn[0] = on;
            cidrEt.setVisibility(on ? View.VISIBLE : View.GONE);
        }));
        privCard.addView(cidrEt);

        if (isSelf) {
            privCard.addView(FlxUiKit.hairline(act, p, 0));
            privCard.addView(switchRow(act, p, s.t("mesh.dev_stealth_toggle"), stealthOn[0], on -> stealthOn[0] = on));
        }
        body.addView(privCard);

        LinearLayout footer = new LinearLayout(act);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.CENTER_VERTICAL);

        if (!isSelf) {
            TextView del = FlxProxySheets.footerActionBtn(act, p, s.t("common.delete"), false, v -> {
                new AlertDialog.Builder(act)
                    .setTitle(s.t("mesh.dev_delete_confirm"))
                    .setMessage(s.t("mesh.dev_delete_msg"))
                    .setNegativeButton(s.t("common.cancel"), null)
                    .setPositiveButton(s.t("common.delete"), (d, w) -> {
                        store.forgetSavedPeer();
                        if (rulesStore != null) rulesStore.appendLog("me", "mesh.forget", defaultName);
                        if (dlg[0] != null) dlg[0].dismiss();
                        if (onChanged != null) onChanged.run();
                    }).show();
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
            String ip = primaryIpRef[0] != null ? primaryIpRef[0].getText().toString().trim() : initIp;
            if (isSelf) {
                if (!nm.isEmpty()) v1.selfDeviceName = nm;
                if (!ip.isEmpty()) store.savePermanentIdentity(store.getOrCreateDeviceFingerprint(), store.getPermanentShortCode(), ip);
                v1.allowExitNode = exitOn[0];
                v1.subnetSharingEnabled = subnetOn[0];
                v1.subnetRoutes = cidrEt.getText().toString().trim();
                v1.shieldsUp = stealthOn[0];
            } else {
                store.savePeer(ip.isEmpty() ? store.getPeerEndpoint() : ip, store.getPeerPin(),
                    nm.isEmpty() ? defaultName : nm, store.getPeerTag());
                v1.allowExitNode = exitOn[0];
                v1.subnetSharingEnabled = subnetOn[0];
                v1.subnetRoutes = cidrEt.getText().toString().trim();
            }
            if (rulesStore != null) rulesStore.appendLog("me", "mesh.device_update", FlxV1Models.buildMeshDeviceUpdateRpc(v1));
            FlxToast.show(act, s.t("mesh.dev_saved"));
            if (dlg[0] != null) dlg[0].dismiss();
            if (onChanged != null) onChanged.run();
        });
        save.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, FlxUiKit.dp(act, 34)));
        footer.addView(save);

        dlg[0] = FlxUiBars.showBottomSheet(act, p, s.t(isSelf ? "mesh.dev_self_title" : "mesh.dev_edit_title"), null, body, footer, false);
        return dlg[0];
    }

    private interface OnToggle { void onToggle(boolean on); }

    private static View switchRow(Activity act, FlxPalette p, String label, boolean initOn, OnToggle cb) {
        final boolean[] st = {initOn};
        LinearLayout row = new LinearLayout(act);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPaddingRelative(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
        TextView tv = FlxUiKit.label(act, p, label, 13, false);
        tv.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(tv);
        final LinearLayout swHolder = new LinearLayout(act);
        Runnable[] draw = new Runnable[1];
        draw[0] = () -> {
            swHolder.removeAllViews();
            swHolder.addView(FlxUiKit.pillSwitch(act, p, st[0], true, 0, v -> {
                st[0] = !st[0];
                draw[0].run();
                cb.onToggle(st[0]);
            }));
        };
        draw[0].run();
        row.addView(swHolder);
        return row;
    }
}
