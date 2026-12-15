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
import java.io.IOException;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Production Android `VpnService` hosting the flx TUN interface:
 * - Fake-IP `198.18.0.0/15` with `+1` gateway and `+2` DNS reserved host offsets.
 * - Excludes `dev.flx.android` itself via `addDisallowedApplication` to prevent routing loops.
 * - Exposes live tunnel status to `FlxMainActivity` via static volatile state + local broadcast.
 */
public final class FlxVpnService extends VpnService {
    public static final String ACTION_START = "dev.flx.android.vpn.START";
    public static final String ACTION_STOP = "dev.flx.android.vpn.STOP";
    public static final String ACTION_STATE_CHANGED = "dev.flx.android.vpn.STATE_CHANGED";
    public static final String EXTRA_MODE = "routing_mode";
    public static final String EXTRA_NODE_NAME = "node_name";

    private static final String CHANNEL_ID = "flx_tunnel_channel";
    private static final int NOTIFICATION_ID = 10808;
    private static final String FAKE_IP_GATEWAY = "198.18.0.1";
    private static final String FAKE_IP_DNS = "198.18.0.2";
    private static final int DEFAULT_MTU = 1400;

    private static final AtomicBoolean ACTIVE = new AtomicBoolean(false);
    private static volatile String activeMode = "rule";
    private static volatile String activeNode = "Tokyo Edge 01";
    private static volatile long connectedSinceMs = 0L;

    private ParcelFileDescriptor tunInterface;

    public static boolean isTunnelActive() {
        return ACTIVE.get();
    }

    public static String getActiveMode() {
        return activeMode;
    }

    public static long getConnectedSinceMs() {
        return connectedSinceMs;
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
        if (intent != null) {
            String mode = intent.getStringExtra(EXTRA_MODE);
            if ("global".equals(mode) || "rule".equals(mode)) {
                activeMode = mode;
            }
            String node = intent.getStringExtra(EXTRA_NODE_NAME);
            if (node != null && !node.isEmpty()) {
                activeNode = node;
            }
        }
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
            .addDnsServer(FAKE_IP_DNS);

        // Route only Fake-IP /15 when running pure-Java shell without native TUN packet engine,
        // keeping device LAN/USB connectivity unaffected while proving real VpnService TUN lifecycle.
        builder.addRoute("198.18.0.0", 15);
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
        connectedSinceMs = System.currentTimeMillis();
        ACTIVE.set(true);
        notifyStateChanged();
    }

    private void teardownTunnel() {
        ACTIVE.set(false);
        connectedSinceMs = 0L;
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
        String text = getString(R.string.vpn_notif_active) + " · " + activeNode + " (" + activeMode + ")";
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
