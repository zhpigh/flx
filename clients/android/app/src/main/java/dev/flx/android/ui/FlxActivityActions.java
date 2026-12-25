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
        FlxToast.show(act, s.t("set.logs_exported"));
    }

    static void launchSaf(Activity act, FlxStrings s, String action, String mime, String title, int reqCode) {
        try {
            Intent intent = new Intent(action);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType(mime);
            if (title != null) intent.putExtra(Intent.EXTRA_TITLE, title);
            act.startActivityForResult(intent, reqCode);
        } catch (Exception e) { FlxToast.show(act, s.t("common.unavailable")); }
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
                    FlxToast.show(act, s.t("qr.not_found"));
                }
            });
        });
    }

    static void importNodesOrSubscription(
        Activity act, FlxStateStore store, FlxRulesAuditStore rulesStore,
        dev.flx.android.model.FlxV1Models.V1RuntimeState v1,
        ExecutorService io, Handler main, String raw, Runnable refresh
    ) {
        io.submit(() -> {
            try {
                boolean wasEmpty = store.getNodes().isEmpty();
                boolean isHttp = raw.startsWith("http://") || raw.startsWith("https://");
                List<FlxNode> imported = isHttp
                    ? FlxNode.fetchSubscription(raw, "")
                    : FlxNode.parseNodesPayload(raw, "Manual");
                if (isHttp && !imported.isEmpty()) store.addSubscriptionUrl(raw);
                if (!imported.isEmpty()) {
                    store.addNodes(imported);
                    String grp = imported.get(0).group == null ? "Default" : imported.get(0).group;
                    if (v1 != null) {
                        v1.subSyncErrorByGroup.remove(grp);
                        v1.subUsageByGroup.put(grp, imported.size() + " nodes");
                    }
                    if (wasEmpty) {
                        store.setSelectedNodeId(imported.get(0).id);
                        store.setAutoSelectExit(true);
                    }
                }
                rulesStore.appendLog("me", "nodes.import", String.valueOf(imported.size()));
                main.post(refresh);
            } catch (Exception e) {
                if (v1 != null) v1.subSyncErrorByGroup.put("Default", e.getMessage() == null ? "Network error" : e.getMessage());
                main.post(() -> { FlxToast.show(act, e.getMessage()); refresh.run(); });
            }
        });
    }

    static void refreshSubscriptionGroup(
        Activity act, FlxStateStore store, FlxRulesAuditStore rulesStore,
        dev.flx.android.model.FlxV1Models.V1RuntimeState v1, FlxStrings s,
        String groupKey, ExecutorService io, Handler main, Runnable refresh
    ) {
        io.submit(() -> {
            List<String> urls = store.getSubscriptions();
            if (urls.isEmpty()) {
                main.post(() -> { FlxToast.show(act, s.t("nodes.refresh_all")); refresh.run(); });
                return;
            }
            for (String url : urls) {
                try {
                    List<FlxNode> fetched = FlxNode.fetchSubscription(url, groupKey == null || "Default".equals(groupKey) ? "" : groupKey);
                    if (!fetched.isEmpty()) {
                        store.addNodes(fetched);
                        String grp = groupKey != null && !groupKey.isEmpty() ? groupKey
                            : (fetched.get(0).group == null ? "Default" : fetched.get(0).group);
                        if (v1 != null) {
                            v1.subSyncErrorByGroup.remove(grp);
                            v1.subUsageByGroup.put(grp, fetched.size() + s.t("nodes.count_suffix"));
                        }
                        if (rulesStore != null) rulesStore.appendLog("me", "sub.refresh", grp + ":" + fetched.size());
                    }
                } catch (Exception e) {
                    String key = (groupKey == null || groupKey.isEmpty()) ? "Default" : groupKey;
                    if (v1 != null) v1.subSyncErrorByGroup.put(key, e.getMessage() == null ? "HTTP fetch failed" : e.getMessage());
                }
            }
            main.post(refresh);
        });
    }

    static void pingSingleNode(FlxStateStore store, String nodeId, ExecutorService io, Handler main, Runnable refresh) {
        io.submit(() -> {
            List<FlxNode> nodes = store.getNodes();
            for (FlxNode n : nodes) {
                if (n.id.equals(nodeId)) n.rttMs = FlxNode.measureTcpRttMs(n.server, n.port, 2500);
            }
            store.saveNodes(nodes);
            main.post(refresh);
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
