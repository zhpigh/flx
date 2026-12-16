// SPDX-License-Identifier: Apache-2.0

package dev.flx.tv;

import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Pure-Java Leanback Android TV state controller aligned 1:1 with Wave 18B/29A contracts:
 * - Remote D-Pad focus navigation (Up / Down / Left / Right / Center / Menu)
 * - Pure 2-mode switch (`rule` | `global`)
 * - Permanent 1-device-1-code pairing (`pair.regenerate`, ttlSecs=0)
 * - Placeholder-safe `auto:fastest` exit selection & Mesh egress borrowing
 * - Dynamic `libflx_ffi.so` probe with graceful fallback to built-in light core.
 */
public final class FlxTvState {
    public static final String MODE_RULE = "rule";
    public static final String MODE_GLOBAL = "global";
    public static final String AUTO_FASTEST = "auto:fastest";
    public static final String BACKEND_NATIVE = "native_flx_ffi";
    public static final String BACKEND_BUILTIN = "builtin_light_core";

    public enum FocusSlot {
        POWER_TOGGLE,
        MODE_RULE,
        MODE_GLOBAL,
        EXIT_AUTO_FASTEST,
        BORROW_MESH_EGRESS,
        PERMANENT_PAIR_CODE
    }

    public static final class TvNode {
        public final String name;
        public final String regionIso;
        public final String protocol;
        public final int rttMs;
        public final boolean placeholder;
        public final boolean ruleOnly;

        public TvNode(String name, String regionIso, String protocol, int rttMs, boolean placeholder, boolean ruleOnly) {
            this.name = name;
            this.regionIso = regionIso;
            this.protocol = protocol;
            this.rttMs = rttMs;
            this.placeholder = placeholder;
            this.ruleOnly = ruleOnly;
        }
    }

    private static final String CODE_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    private static final SecureRandom RNG = new SecureRandom();

    private boolean connected = false;
    private String mode = MODE_RULE;
    private String selectedOutbound = AUTO_FASTEST;
    private String routingTag = "ATV48K92";
    private String meshPeerName = "Owner Phone";
    private String meshPeerId = "peer-phone";
    private boolean meshPeerConnected = true;
    private FocusSlot focusedSlot = FocusSlot.POWER_TOGGLE;
    private boolean menuOpen = false;
    private final List<TvNode> nodes = new ArrayList<>();
    private final String runtimeBackend;

    public FlxTvState() {
        nodes.add(new TvNode("SG-Marina-01", "SG", "Hysteria2", 26, false, false));
        nodes.add(new TvNode("JP-Tokyo-01", "JP", "VLESS", 36, false, false));
        nodes.add(new TvNode("US-West-01", "US", "VLESS", 118, false, false));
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

    public boolean isConnected() { return connected; }
    public String getMode() { return mode; }
    public String getSelectedOutbound() { return selectedOutbound; }
    public String getRoutingTag() { return routingTag; }
    public boolean isPermanentPairing() { return true; }
    public int getPairingTtlSecs() { return 0; }
    public FocusSlot getFocusedSlot() { return focusedSlot; }
    public boolean isMenuOpen() { return menuOpen; }
    public String getRuntimeBackend() { return runtimeBackend; }
    public String getMeshPeerName() { return meshPeerName; }
    public boolean isMeshPeerConnected() { return meshPeerConnected; }
    public List<TvNode> getNodes() { return Collections.unmodifiableList(nodes); }

    public String getPermanentShortCode() {
        String clean = routingTag.toUpperCase().replaceAll("[^A-Z0-9]", "");
        if (clean.length() >= 8) {
            return clean.substring(0, 4) + "-" + clean.substring(4, 8);
        }
        return clean;
    }

    public String getPermanentPairUri() {
        return "flx://pair?tag=" + routingTag + "&permanent=1";
    }

    public TvNode resolveFastestExit() {
        TvNode best = null;
        for (TvNode n : nodes) {
            if (n.placeholder || n.ruleOnly) {
                continue;
            }
            if (best == null || (n.rttMs > 0 && n.rttMs < best.rttMs)) {
                best = n;
            }
        }
        return best;
    }

    public String getActiveExitSummary() {
        if (selectedOutbound.startsWith("mesh:")) {
            return "Mesh Egress: " + meshPeerName + " (LAN 2 ms)";
        }
        TvNode fastest = resolveFastestExit();
        if (AUTO_FASTEST.equals(selectedOutbound) && fastest != null) {
            return "Auto Select (Fastest) -> " + fastest.name + " [" + fastest.regionIso + " " + fastest.rttMs + "ms]";
        }
        return selectedOutbound;
    }

    public void setMode(String rawMode) {
        this.mode = MODE_GLOBAL.equalsIgnoreCase(rawMode) ? MODE_GLOBAL : MODE_RULE;
    }

    public void toggleConnected() {
        this.connected = !this.connected;
    }

    public void selectAutoFastest() {
        this.selectedOutbound = AUTO_FASTEST;
    }

    public void borrowMeshEgress() {
        if (meshPeerConnected) {
            this.selectedOutbound = "mesh:" + meshPeerId;
        }
    }

    public String regeneratePermanentCode() {
        StringBuilder sb = new StringBuilder(8);
        for (int i = 0; i < 8; i++) {
            sb.append(CODE_ALPHABET.charAt(RNG.nextInt(CODE_ALPHABET.length())));
        }
        String candidate = sb.toString();
        if (candidate.equals(routingTag)) {
            candidate = "ATV92R44";
        }
        routingTag = candidate;
        return getPermanentShortCode();
    }

    public void moveFocusDown() {
        FocusSlot[] all = FocusSlot.values();
        focusedSlot = all[(focusedSlot.ordinal() + 1) % all.length];
    }

    public void moveFocusUp() {
        FocusSlot[] all = FocusSlot.values();
        focusedSlot = all[(focusedSlot.ordinal() - 1 + all.length) % all.length];
    }

    public void moveFocusLeft() {
        if (focusedSlot == FocusSlot.MODE_GLOBAL) {
            focusedSlot = FocusSlot.MODE_RULE;
        }
    }

    public void moveFocusRight() {
        if (focusedSlot == FocusSlot.MODE_RULE) {
            focusedSlot = FocusSlot.MODE_GLOBAL;
        }
    }

    public void toggleMenu() {
        menuOpen = !menuOpen;
    }

    public void activateFocusedSlot() {
        switch (focusedSlot) {
            case POWER_TOGGLE:
                toggleConnected();
                break;
            case MODE_RULE:
                setMode(MODE_RULE);
                break;
            case MODE_GLOBAL:
                setMode(MODE_GLOBAL);
                break;
            case EXIT_AUTO_FASTEST:
                selectAutoFastest();
                break;
            case BORROW_MESH_EGRESS:
                borrowMeshEgress();
                break;
            case PERMANENT_PAIR_CODE:
                regeneratePermanentCode();
                break;
        }
    }

    public void setFocusedSlot(FocusSlot slot) {
        if (slot != null) {
            this.focusedSlot = slot;
        }
    }
}
