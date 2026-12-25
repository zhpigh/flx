// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.vpn;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.net.VpnService;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import dev.flx.android.R;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.mesh.FlxMeshVirtualLan;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import java.io.IOException;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Production Android `VpnService` hosting dual-overlay TUN routing:
 * - Fake-IP `198.18.0.0/15` (`+1` gateway, `+2` DNS) for Rule/Global CN-direct proxy split.
 * - CGNAT `100.64.0.0/10` virtual LAN + MagicDNS `100.100.100.100` (`*.flx`) overlay.
 * - Per-node policy, placeholder-safe auto-select exit, and `addDisallowedApplication` anti-loop.
 */
public final class FlxVpnService extends VpnService {
    public static final String ACTION_START = "dev.flx.android.vpn.START";
    public static final String ACTION_STOP = "dev.flx.android.vpn.STOP";
    public static final String ACTION_STATE_CHANGED = "dev.flx.android.vpn.STATE_CHANGED";
    public static final String EXTRA_MODE = "routing_mode";
    public static final String EXTRA_NODE_NAME = "node_name";
    public static final String EXTRA_AUTO_SELECT = "auto_select_exit";
    public static final String EXTRA_MESH_IP = "mesh_virtual_ip";

    private static final String CHANNEL_ID = "flx_tunnel_channel";
    private static final int NOTIFICATION_ID = 10808;
    private static final String FAKE_IP_GATEWAY = "198.18.0.1";
    private static final String FAKE_IP_DNS = "198.18.0.2";
    private static final int DEFAULT_MTU = 1400;

    private static final AtomicBoolean ACTIVE = new AtomicBoolean(false);
    private static final FlxRoutingEngine ROUTING_ENGINE = new FlxRoutingEngine();
    private static volatile FlxMeshVirtualLan virtualLan =
        new FlxMeshVirtualLan("android-flx", "0123456789abcdef0123456789abcdef", "");
    private static volatile String activeMode = FlxRoutingEngine.MODE_RULE;
    private static volatile String activeNode = "Tokyo Edge 01";
    private static volatile boolean autoSelectEnabled = true;
    private static volatile String meshVirtualIp = virtualLan.getLocalIdentity().virtualIp;
    private static volatile long connectedSinceMs = 0L;
    private static volatile String engineBackend = FlxFfiBridge.BACKEND_BUILTIN;

    private ParcelFileDescriptor tunInterface;
    private long nativeEngineHandle = 0L;

    public static String getEngineBackend() {
        return engineBackend;
    }

    public static boolean isTunnelActive() {
        return ACTIVE.get();
    }

    public static String getActiveMode() {
        return activeMode;
    }

    public static String getActiveNode() {
        return activeNode;
    }

    public static boolean isAutoSelectEnabled() {
        return autoSelectEnabled;
    }

    public static String getMeshVirtualIp() {
        return meshVirtualIp;
    }

    public static long getConnectedSinceMs() {
        return connectedSinceMs;
    }

    public static FlxRoutingEngine getRoutingEngine() {
        return ROUTING_ENGINE;
    }

    public static FlxMeshVirtualLan getVirtualLan() {
        return virtualLan;
    }

    public static FlxRoutingEngine.RouteDecision evaluateRoute(String target) {
        return ROUTING_ENGINE.evaluate(target, activeMode, activeNode);
    }

    public static String resolveMagicDns(String hostname) {
        return virtualLan.resolveMagicDns(hostname);
    }

    /**
     * Builds the JSON config handed to `flx_tunnel_start_with_fd` on Android `VpnService`:
     * disables 4-byte BSD `utun` PI framing (`IFF_NO_PI` raw L3 IPv4/IPv6) and passes
     * `local_mesh_ipv4` so `flx-capture`'s `tun_icmp` pipeline responds to self-VIP ICMP.
     */
    public static String buildTunnelStartConfigJson(String mode, int mtu, String localMeshIpv4) {
        String safeMode = FlxRoutingEngine.MODE_GLOBAL.equals(mode)
            ? FlxRoutingEngine.MODE_GLOBAL
            : FlxRoutingEngine.MODE_RULE;
        int safeMtu = Math.max(576, Math.min(65535, mtu));
        StringBuilder sb = new StringBuilder();
        sb.append("{\"mode\":\"").append(safeMode)
            .append("\",\"mtu\":").append(safeMtu)
            .append(",\"utun_pi_header\":false,\"zero_vps_mesh\":true");
        if (FlxMeshVirtualLan.isValidCgnatHostIp(localMeshIpv4)) {
            sb.append(",\"local_mesh_ipv4\":\"").append(localMeshIpv4).append("\"");
        }
        sb.append("}");
        return sb.toString();
    }

    /**
     * Wraps `VpnService.protect(int)` so probing the TUN device fd itself does not fail with
     * `ENOTSOCK` on Android `/dev/tun`, while every real outbound socket fd is still protected.
     */
    public static FlxFfiBridge.ProtectSocketCallback createSocketProtectCallback(
        int tunFd,
        FlxFfiBridge.ProtectSocketCallback platformProtect
    ) {
        return socketFd -> {
            if (socketFd == tunFd) {
                return true;
            }
            return platformProtect != null && platformProtect.protectSocket(socketFd);
        };
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent != null ? intent.getAction() : ACTION_START;
        if (ACTION_STOP.equals(action)) {
            teardownTunnel();
            stopForeground(true);
            stopSelf();
            return START_NOT_STICKY;
        }
        syncStateFromStoreAndIntent(intent);
        startAsForeground();
        establishTunnel();
        return START_STICKY;
    }

    @Override
    public void onRevoke() {
        teardownTunnel();
        super.onRevoke();
    }

    @Override
    public void onDestroy() {
        teardownTunnel();
        super.onDestroy();
    }

    private void syncStateFromStoreAndIntent(Intent intent) {
        FlxStateStore store = new FlxStateStore(this);
        String deviceFp = store.getOrCreateDeviceFingerprint();
        String permCode = store.getPermanentShortCode();
        virtualLan = new FlxMeshVirtualLan("android-flx", deviceFp, permCode);
        meshVirtualIp = virtualLan.getLocalIdentity().virtualIp;
        store.savePermanentIdentity(deviceFp, virtualLan.getLocalIdentity().shortCode, meshVirtualIp);

        activeMode = store.getRoutingMode();
        autoSelectEnabled = store.isAutoSelectExit();
        if (intent != null) {
            String mode = intent.getStringExtra(EXTRA_MODE);
            if (FlxRoutingEngine.MODE_GLOBAL.equals(mode) || FlxRoutingEngine.MODE_RULE.equals(mode)) {
                activeMode = mode;
            }
            if (intent.hasExtra(EXTRA_AUTO_SELECT)) {
                autoSelectEnabled = intent.getBooleanExtra(EXTRA_AUTO_SELECT, autoSelectEnabled);
            }
            String explicitVip = intent.getStringExtra(EXTRA_MESH_IP);
            if (FlxMeshVirtualLan.isValidCgnatHostIp(explicitVip)) {
                meshVirtualIp = explicitVip;
            }
        }

        List<FlxNode> nodes = store.getNodes();
        FlxNode chosen = autoSelectEnabled
            ? FlxRoutingEngine.selectBestExit(nodes, ROUTING_ENGINE.getNodePoliciesSnapshot())
            : store.getSelectedNode();
        if (chosen != null && !FlxRoutingEngine.isPlaceholderNode(chosen)) {
            activeNode = chosen.name;
        } else if (intent != null) {
            String node = intent.getStringExtra(EXTRA_NODE_NAME);
            if (node != null && !node.isEmpty()) {
                activeNode = node;
            }
        }
    }

    private void startAsForeground() {
        Notification notification = buildNotification();
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
        } else {
            startForeground(NOTIFICATION_ID, notification);
        }
    }

    private void establishTunnel() {
        teardownTunnel();
        Builder builder = new Builder()
            .setSession("flx")
            .setMtu(DEFAULT_MTU)
            .addAddress(FAKE_IP_GATEWAY, 15)
            .addAddress(meshVirtualIp, FlxMeshVirtualLan.CGNAT_PREFIX_LEN)
            .addDnsServer(FAKE_IP_DNS)
            .addDnsServer(FlxMeshVirtualLan.MAGIC_DNS_IP)
            .addSearchDomain(FlxMeshVirtualLan.MAGIC_DNS_TLD);

        // Route Fake-IP /15 (Rule/Global proxy split) and 100.64.0.0/10 (CGNAT virtual LAN)
        // while keeping LAN/USB device connectivity intact in pure-Java shell mode.
        builder.addRoute("198.18.0.0", 15);
        builder.addRoute(FlxMeshVirtualLan.CGNAT_NETWORK, FlxMeshVirtualLan.CGNAT_PREFIX_LEN);
        try {
            builder.addDisallowedApplication(getPackageName());
        } catch (PackageManager.NameNotFoundException ignored) {
            // Package always exists.
        }

        ParcelFileDescriptor pfd = builder.establish();
        if (pfd == null) {
            ACTIVE.set(false);
            notifyStateChanged();
            return;
        }
        tunInterface = pfd;
        FlxFfiBridge.ProbeResult probe = FlxFfiBridge.probe();
        engineBackend = probe.backend;
        int tunFd = pfd.getFd();
        String engineCfg = "{\"mode\":\"" + activeMode + "\",\"mtu\":" + DEFAULT_MTU + "}";
        String tunCfg = buildTunnelStartConfigJson(activeMode, DEFAULT_MTU, meshVirtualIp);
        nativeEngineHandle = FlxFfiBridge.createEngineOrFallback(engineCfg);
        if (nativeEngineHandle != 0L) {
            FlxFfiBridge.attachProtectCallbackOrFallback(
                nativeEngineHandle,
                createSocketProtectCallback(tunFd, this::protect)
            );
            FlxFfiBridge.startTunnelOrFallback(nativeEngineHandle, tunFd, tunCfg);
        }
        connectedSinceMs = System.currentTimeMillis();
        ACTIVE.set(true);
        notifyStateChanged();
    }

    private void teardownTunnel() {
        ACTIVE.set(false);
        connectedSinceMs = 0L;
        if (nativeEngineHandle != 0L) {
            FlxFfiBridge.stopAndDestroyOrFallback(nativeEngineHandle);
            nativeEngineHandle = 0L;
        }
        if (tunInterface != null) {
            try {
                tunInterface.close();
            } catch (IOException ignored) {
                // Ignore close error.
            }
            tunInterface = null;
        }
        notifyStateChanged();
    }

    private void notifyStateChanged() {
        Intent i = new Intent(ACTION_STATE_CHANGED);
        i.setPackage(getPackageName());
        sendBroadcast(i);
    }

    private Notification buildNotification() {
        String title = "flx";
        String text = getString(R.string.vpn_notif_active)
            + " · " + activeNode + " (" + activeMode + ") · " + meshVirtualIp;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            NotificationManager mgr = getSystemService(NotificationManager.class);
            if (mgr != null) {
                NotificationChannel ch = new NotificationChannel(
                    CHANNEL_ID,
                    getString(R.string.vpn_channel_name),
                    NotificationManager.IMPORTANCE_LOW
                );
                mgr.createNotificationChannel(ch);
            }
            return new Notification.Builder(this, CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_launcher)
                .setContentTitle(title)
                .setContentText(text)
                .setOngoing(true)
                .build();
        }
        @SuppressWarnings("deprecation")
        Notification n = new Notification.Builder(this)
            .setSmallIcon(R.drawable.ic_launcher)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .build();
        return n;
    }
}
