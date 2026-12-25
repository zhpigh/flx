// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.net.TrafficStats;
import android.os.Handler;
import android.widget.TextView;
import java.lang.ref.WeakReference;
import java.util.Locale;

/**
 * 1-second real-time throughput meter for Mobile Home (`↓ ... · ↑ ...`).
 * Reads live Android `TrafficStats` RX/TX byte deltas and updates ONLY the bound speed TextView
 * in place while the Activity is resumed AND proxy is ON (zero full-tree re-inflation, zero leak).
 */
public final class FlxTrafficMeter {
    private static final long TICK_MS = 1000L;

    private final Handler handler;
    private WeakReference<TextView> boundView = new WeakReference<>(null);
    private boolean resumed = false;
    private boolean proxyOn = false;
    private long lastRx = -1L;
    private long lastTx = -1L;
    private long lastTsMs = 0L;
    private long lastDownBps = 0L;
    private long lastUpBps = 0L;

    private final Runnable ticker = new Runnable() {
        @Override public void run() {
            if (!resumed || !proxyOn) return;
            sampleDelta();
            TextView tv = boundView.get();
            if (tv != null) tv.setText(currentLabel());
            handler.postDelayed(this, TICK_MS);
        }
    };

    public FlxTrafficMeter(Handler mainHandler) {
        this.handler = mainHandler;
    }

    public void bindView(TextView speedView, boolean active) {
        this.boundView = new WeakReference<>(speedView);
        boolean wasActive = this.proxyOn;
        this.proxyOn = active;
        if (!active || speedView == null) {
            stopTicker();
            resetCounters();
            return;
        }
        if (!wasActive) resetCounters();
        speedView.setText(currentLabel());
        if (resumed) startTicker();
    }

    public void onResume() {
        resumed = true;
        if (proxyOn && boundView.get() != null) startTicker();
    }

    public void onPause() {
        resumed = false;
        stopTicker();
    }

    public void detach() {
        resumed = false;
        proxyOn = false;
        stopTicker();
        boundView = new WeakReference<>(null);
    }

    public String currentLabel() {
        return formatPair(lastDownBps, lastUpBps);
    }

    private void startTicker() {
        handler.removeCallbacks(ticker);
        if (lastTsMs == 0L) sampleDelta();
        handler.postDelayed(ticker, TICK_MS);
    }

    private void stopTicker() {
        handler.removeCallbacks(ticker);
    }

    private void resetCounters() {
        lastRx = -1L;
        lastTx = -1L;
        lastTsMs = 0L;
        lastDownBps = 0L;
        lastUpBps = 0L;
    }

    private void sampleDelta() {
        long now = android.os.SystemClock.elapsedRealtime();
        long rx = TrafficStats.getTotalRxBytes();
        long tx = TrafficStats.getTotalTxBytes();
        if (rx == TrafficStats.UNSUPPORTED || tx == TrafficStats.UNSUPPORTED) {
            lastDownBps = 0L;
            lastUpBps = 0L;
            return;
        }
        if (lastTsMs > 0L && lastRx >= 0L && lastTx >= 0L && now > lastTsMs) {
            long dtMs = Math.max(1L, now - lastTsMs);
            long dRx = Math.max(0L, rx - lastRx);
            long dTx = Math.max(0L, tx - lastTx);
            lastDownBps = (dRx * 1000L) / dtMs;
            lastUpBps = (dTx * 1000L) / dtMs;
        } else {
            lastDownBps = 0L;
            lastUpBps = 0L;
        }
        lastRx = rx;
        lastTx = tx;
        lastTsMs = now;
    }

    public static String formatSpeed(long bytesPerSec) {
        long b = Math.max(0L, bytesPerSec);
        if (b < 1024L) return b + " B/s";
        if (b < 1024L * 1024L) return String.format(Locale.US, "%.1f KB/s", b / 1024.0);
        if (b < 1024L * 1024L * 1024L) return String.format(Locale.US, "%.1f MB/s", b / (1024.0 * 1024.0));
        return String.format(Locale.US, "%.2f GB/s", b / (1024.0 * 1024.0 * 1024.0));
    }

    public static String formatPair(long downBps, long upBps) {
        return "\u2193 " + formatSpeed(downBps) + " \u00B7 \u2191 " + formatSpeed(upBps);
    }
}
