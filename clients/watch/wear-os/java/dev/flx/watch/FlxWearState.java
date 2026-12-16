// SPDX-License-Identifier: Apache-2.0

package dev.flx.watch;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Pure-Java Wear OS circular dial state & companion controller (`dev.flx.watch`):
 * - 1-tap tunnel toggle (Connected / Paused)
 * - Pure 2-mode switch (`rule` | `global`)
 * - Active node status (ISO region + RTT ms + `auto:fastest` pinned exit)
 * - Round-watch safe bezel inset computation (sin(45) inscribed square margin)
 * - Dynamic `libflx_ffi.so` probe with graceful fallback to built-in light core.
 */
public final class FlxWearState {
    public static final String MODE_RULE = "rule";
    public static final String MODE_GLOBAL = "global";
    public static final String AUTO_FASTEST = "auto:fastest";
    public static final String BACKEND_NATIVE = "native_flx_ffi";
    public static final String BACKEND_BUILTIN = "builtin_light_core";

    public static final class WatchNode {
        public final String outbound;
        public final String label;
        public final String regionIso;
        public final int rttMs;

        public WatchNode(String outbound, String label, String regionIso, int rttMs) {
            this.outbound = outbound;
            this.label = label;
            this.regionIso = regionIso;
            this.rttMs = rttMs;
        }
    }

    private boolean connected = true;
    private String mode = MODE_RULE;
    private int selectedNodeIdx = 0;
    private String pendingPairPeer = null;
    private final List<WatchNode> nodes = new ArrayList<>();
    private final String runtimeBackend;

    public FlxWearState() {
        nodes.add(new WatchNode(AUTO_FASTEST, "Auto Fastest", "SG", 26));
        nodes.add(new WatchNode("JP-Tokyo-01", "JP-Tokyo-01", "JP", 36));
        nodes.add(new WatchNode("US-West-01", "US-West-01", "US", 114));
        this.runtimeBackend = probeNativeFfiBackend();
    }

    public static String probeNativeFfiBackend() {
        try {
            System.loadLibrary("flx_ffi");
            return BACKEND_NATIVE;
        } catch (UnsatisfiedLinkError | SecurityException ignored) {
            return BACKEND_BUILTIN;
        }
    }

    /**
     * Computes inscribed-square bezel padding for round Wear OS screens (~14.64% per side).
     */
    public static int computeRoundInsetPx(int screenWidthPx, boolean isRound) {
        if (!isRound || screenWidthPx <= 0) {
            return Math.max(8, screenWidthPx / 20);
        }
        return (int) Math.round(screenWidthPx * 0.1464466);
    }

    public boolean isConnected() { return connected; }
    public String getMode() { return mode; }
    public String getRuntimeBackend() { return runtimeBackend; }
    public String getPendingPairPeer() { return pendingPairPeer; }
    public List<WatchNode> getNodes() { return Collections.unmodifiableList(nodes); }

    public WatchNode getSelectedNode() {
        return nodes.get(selectedNodeIdx);
    }

    public void toggleTunnel() {
        connected = !connected;
    }

    public void toggleMode() {
        mode = MODE_RULE.equals(mode) ? MODE_GLOBAL : MODE_RULE;
    }

    public void setMode(String raw) {
        mode = MODE_GLOBAL.equalsIgnoreCase(raw) ? MODE_GLOBAL : MODE_RULE;
    }

    public WatchNode cycleNextNode() {
        selectedNodeIdx = (selectedNodeIdx + 1) % nodes.size();
        return getSelectedNode();
    }

    public void setPendingPairPeer(String peerName) {
        pendingPairPeer = peerName;
    }

    public String respondPairApproval(boolean approve) {
        String peer = pendingPairPeer != null ? pendingPairPeer : "unknown";
        pendingPairPeer = null;
        return "{\"method\":\"pair.approve\",\"peer\":\"" + peer + "\",\"approve\":" + approve + "}";
    }

    public String getNodeStatusBadge() {
        WatchNode n = getSelectedNode();
        return n.regionIso + " · " + n.rttMs + " ms · " + n.label;
    }
}
