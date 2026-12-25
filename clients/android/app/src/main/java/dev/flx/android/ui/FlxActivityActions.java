// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.Manifest;
import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.net.VpnService;
import android.os.Build;
import android.os.Handler;
import android.provider.Settings;
import android.widget.Toast;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.qr.FlxQrDecoder;
import dev.flx.android.vpn.FlxVpnService;
import java.io.InputStream;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.function.Consumer;

/**
 * Activity side-effect helpers: VPN toggle, native QR scanner (`FlxQrScannerActivity`),
 * gallery QR decoding (`FlxQrDecoder`), SAF pickers, real runtime permission requests,
 * subscription import, RTT ping, and sanitized log export.
 */
final class FlxActivityActions {
    static final int REQ_VPN_PREPARE = 1001;
    static final int REQ_SCAN_QR = 1003;
    static final int REQ_SAF_EXPORT = 1004;
    static final int REQ_SAF_IMPORT = 1005;
    static final int REQ_PICK_QR_PROXY = 1006;
    static final int REQ_PICK_QR_PAIR = 1007;
    static final int REQ_PICK_FB_IMG = 1008;
    static final int REQ_PERM_RUNTIME = 1009;

    private FlxActivityActions() { }

    static void toggleVpn(Activity act, FlxStateStore store) {
        if (FlxVpnService.isTunnelActive()) {
            act.startService(new Intent(act, FlxVpnService.class).setAction(FlxVpnService.ACTION_STOP));
            return;
        }
        Intent prep = VpnService.prepare(act);
        if (prep != null) act.startActivityForResult(prep, REQ_VPN_PREPARE);
        else startVpnService(act, store);
    }

    static void startVpnService(Activity act, FlxStateStore store) {
        FlxNode active = store.getSelectedNode();
        Intent start = new Intent(act, FlxVpnService.class).setAction(FlxVpnService.ACTION_START)
            .putExtra(FlxVpnService.EXTRA_MODE, store.getRoutingMode())
            .putExtra(FlxVpnService.EXTRA_NODE_NAME, active != null ? active.name : "flx");
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) act.startForegroundService(start);
        else act.startService(start);
    }

    static void handlePermissionGrant(Activity act, String permKey, Runnable refresh) {
        if ("vpn".equals(permKey)) {
            Intent prep = VpnService.prepare(act);
            if (prep != null) act.startActivityForResult(prep, REQ_VPN_PREPARE);
            else refresh.run();
            return;
        }
        if ("camera".equals(permKey)) {
            act.requestPermissions(new String[]{Manifest.permission.CAMERA}, REQ_PERM_RUNTIME);
            return;
        }
        if ("notify".equals(permKey) && Build.VERSION.SDK_INT >= 33) {
            act.requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, REQ_PERM_RUNTIME);
            return;
        }
        if ("bg".equals(permKey)) {
            try {
                act.startActivity(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS));
                return;
            } catch (Exception ignored) { }
        }
        if ("local_net".equals(permKey)) {
            try {
                act.startActivity(new Intent(Settings.ACTION_WIFI_SETTINGS));
                return;
            } catch (Exception ignored) { }
        }
        try {
            act.startActivity(new Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", act.getPackageName(), null)
            ));
        } catch (Exception ignored) { }
    }

    static void exportLogs(Activity act, FlxRulesAuditStore rulesStore, FlxStrings s) {
        ClipboardManager cm = (ClipboardManager) act.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-logs", "{\"logs\":" + rulesStore.getLogs().size() + "}"));
        Toast.makeText(act, s.t("set.logs_exported"), Toast.LENGTH_SHORT).show();
    }

    static void launchSaf(Activity act, FlxStrings s, String action, String mime, String title, int reqCode) {
        try {
            Intent intent = new Intent(action);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType(mime);
            if (title != null) intent.putExtra(Intent.EXTRA_TITLE, title);
            act.startActivityForResult(intent, reqCode);
        } catch (Exception e) { Toast.makeText(act, s.t("common.unavailable"), Toast.LENGTH_SHORT).show(); }
    }

    /** Launches built-in pure Apache-2.0 `FlxQrScannerActivity` (never delegates externally). */
    @SuppressWarnings("deprecation")
    static void launchQrScanner(Activity act, String mode) {
        Intent scan = new Intent(act, FlxQrScannerActivity.class);
        scan.putExtra(FlxQrScannerActivity.EXTRA_MODE, mode == null ? "any" : mode);
        act.startActivityForResult(scan, REQ_SCAN_QR);
        act.overridePendingTransition(0, 0);
    }

    static void decodeQrFromImageUri(
        Activity act, Uri uri, FlxStrings s, ExecutorService io, Handler main, Consumer<String> onDecoded
    ) {
        io.submit(() -> {
            String decoded = null;
            try (InputStream is = act.getContentResolver().openInputStream(uri)) {
                Bitmap bmp = BitmapFactory.decodeStream(is);
                if (bmp != null) {
                    decoded = FlxQrDecoder.decodeBitmap(bmp);
                    bmp.recycle();
                }
            } catch (Throwable ignored) { }
            final String hit = decoded;
            main.post(() -> {
                if (hit != null && !hit.trim().isEmpty()) {
                    onDecoded.accept(hit.trim());
                } else {
                    Toast.makeText(act,
                        s.isZh() ? "\u672A\u5728\u56FE\u7247\u4E2D\u8BC6\u522B\u5230\u6709\u6548\u4E8C\u7EF4\u7801" : "No valid QR code found",
                        Toast.LENGTH_SHORT).show();
                }
            });
        });
    }

    static void importNodesOrSubscription(
        Activity act, FlxStateStore store, FlxRulesAuditStore rulesStore,
        ExecutorService io, Handler main, String raw, Runnable refresh
    ) {
        io.submit(() -> {
            try {
                List<FlxNode> imported = (raw.startsWith("http://") || raw.startsWith("https://"))
                    ? FlxNode.fetchSubscription(raw, "")
                    : FlxNode.parseNodesPayload(raw, "Manual");
                if (raw.startsWith("http") && !imported.isEmpty()) store.addSubscriptionUrl(raw);
                if (!imported.isEmpty()) store.addNodes(imported);
                rulesStore.appendLog("me", "nodes.import", String.valueOf(imported.size()));
                main.post(refresh);
            } catch (Exception e) { main.post(() -> Toast.makeText(act, e.getMessage(), Toast.LENGTH_SHORT).show()); }
        });
    }

    static void pingNodes(FlxStateStore store, ExecutorService io, Handler main, Runnable refresh) {
        io.submit(() -> {
            List<FlxNode> nodes = store.getNodes();
            for (FlxNode n : nodes) n.rttMs = FlxNode.measureTcpRttMs(n.server, n.port, 2500);
            store.saveNodes(nodes);
            main.post(refresh);
        });
    }
}
