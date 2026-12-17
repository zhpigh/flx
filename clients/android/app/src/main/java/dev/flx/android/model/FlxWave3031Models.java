// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Wave 31 Multi-Circle Hard Isolation & Custom Outbound Group models for Android.
 * Strictly aligned with daemon contracts (`circle.*`, `group.*`, `route.active_exits`):
 * - Single-circle auto-hide (`shouldShowCircleSwitcher` is false when <= 1 circle).
 * - Per-circle VPN Share defaults to `disabled` (zero secret/exit leakage).
 * - Custom outbound groups support multi-select node pools + `strict_hold` fail-closed policy.
 */
public final class FlxWave3031Models {
    public static final String PERSONAL_CIRCLE_ID = "personal";
    public static final String ISOLATION_HARD = "hard_isolated";

    public static final String VPN_SHARE_DISABLED = "disabled";
    public static final String VPN_SHARE_EXIT_ONLY = "exit_only";
    public static final String VPN_SHARE_FULL_SUB_SYNC = "full_sub_sync";

    public static final String STRATEGY_FASTEST = "fastest";
    public static final String STRATEGY_FAILOVER = "failover";
    public static final String STRATEGY_LOAD_BALANCE = "load_balance";

    public static final String OUTAGE_STRICT_HOLD = "strict_hold";
    public static final String OUTAGE_FALLBACK_DEFAULT = "fallback_default";
    public static final String OUTBOUND_STRICT_HOLD_REJECT = "reject:strict_hold";

    private static final String[] RESERVED_SLUGS = {
        "localhost", "local", "flx", "mesh", "default", "all", "any",
        "system", "admin", "root", "direct", "reject"
    };

    private FlxWave3031Models() { }

    public static final class CircleItem {
        public final String circleId;
        public final String displayName;
        public final boolean enabled;
        public final int subnetSlot;
        public final String subnetCidr;
        public final String gatewayIp;
        public final String dnsSuffix;
        public final String isolationPolicy;
        public final String vpnShareMode;
        public final String vpnShareTargetGroupId;
        public final int peerCount;

        public CircleItem(
            String circleId,
            String displayName,
            boolean enabled,
            int subnetSlot,
            String subnetCidr,
            String gatewayIp,
            String dnsSuffix,
            String vpnShareMode,
            String vpnShareTargetGroupId,
            int peerCount
        ) {
            this.circleId = circleId;
            this.displayName = displayName;
            this.enabled = enabled;
            this.subnetSlot = subnetSlot;
            this.subnetCidr = subnetCidr;
            this.gatewayIp = gatewayIp;
            this.dnsSuffix = dnsSuffix;
            this.isolationPolicy = ISOLATION_HARD;
            this.vpnShareMode = normalizeVpnShareMode(vpnShareMode);
            this.vpnShareTargetGroupId = vpnShareTargetGroupId == null ? "" : vpnShareTargetGroupId;
            this.peerCount = Math.max(0, peerCount);
        }

        public boolean isPersonal() {
            return PERSONAL_CIRCLE_ID.equals(circleId);
        }

        public boolean isVpnShareEnabled() {
            return !VPN_SHARE_DISABLED.equals(vpnShareMode);
        }

        public boolean exposesSubscriptionSecrets() {
            return VPN_SHARE_FULL_SUB_SYNC.equals(vpnShareMode);
        }

        public CircleItem withVpnShare(String mode, String targetGroupId) {
            return new CircleItem(
                circleId, displayName, enabled, subnetSlot, subnetCidr, gatewayIp,
                dnsSuffix, mode, targetGroupId, peerCount
            );
        }

        public CircleItem withEnabled(boolean nextEnabled) {
            return new CircleItem(
                circleId, displayName, nextEnabled, subnetSlot, subnetCidr, gatewayIp,
                dnsSuffix, vpnShareMode, vpnShareTargetGroupId, peerCount
            );
        }

        public JSONObject toJson() {
            JSONObject o = new JSONObject();
            try {
                o.put("circle_id", circleId);
                o.put("display_name", displayName);
                o.put("enabled", enabled);
                o.put("subnet_slot", subnetSlot);
                o.put("subnet_cidr", subnetCidr);
                o.put("gateway_ip", gatewayIp);
                o.put("dns_suffix", dnsSuffix);
                o.put("isolation_policy", isolationPolicy);
                JSONObject pol = new JSONObject();
                pol.put("mode", vpnShareMode);
                pol.put("target_group_id", vpnShareTargetGroupId);
                o.put("vpn_share_policy", pol);
                o.put("peer_count", peerCount);
            } catch (Exception ignored) { }
            return o;
        }

        public static CircleItem fromJson(JSONObject o) {
            JSONObject pol = o.optJSONObject("vpn_share_policy");
            int slot = Math.max(1, o.optInt("subnet_slot", 1));
            String cid = o.optString("circle_id", PERSONAL_CIRCLE_ID);
            return new CircleItem(
                cid,
                o.optString("display_name", cid),
                o.optBoolean("enabled", true),
                slot,
                o.optString("subnet_cidr", "100.64." + slot + ".0/24"),
                o.optString("gateway_ip", "100.64." + slot + ".1"),
                o.optString("dns_suffix", cid + ".flx"),
                pol != null ? pol.optString("mode", VPN_SHARE_DISABLED) : VPN_SHARE_DISABLED,
                pol != null ? pol.optString("target_group_id", "") : "",
                o.optInt("peer_count", 0)
            );
        }

        public static CircleItem createDefaultPersonal() {
            return new CircleItem(
                PERSONAL_CIRCLE_ID, "Personal", true, 1,
                "100.64.1.0/24", "100.64.1.1", "personal.flx",
                VPN_SHARE_DISABLED, "", 0
            );
        }

        public static CircleItem createIsolated(String circleId, String displayName, int slot) {
            int safeSlot = Math.max(2, Math.min(250, slot));
            return new CircleItem(
                circleId, displayName, true, safeSlot,
                "100.64." + safeSlot + ".0/24",
                "100.64." + safeSlot + ".1",
                circleId + ".flx",
                VPN_SHARE_DISABLED, "", 0
            );
        }
    }

    public static final class OutboundGroup {
        public final String groupId;
        public final String name;
        public final String kind;
        public final boolean enabled;
        public final List<String> nodeIds;
        public final String strategy;
        public final String outagePolicy;
        public final List<String> bindings;

        public OutboundGroup(
            String groupId,
            String name,
            String kind,
            boolean enabled,
            List<String> nodeIds,
            String strategy,
            String outagePolicy,
            List<String> bindings
        ) {
            this.groupId = groupId;
            this.name = name;
            this.kind = (kind == null || kind.isEmpty()) ? "named" : kind;
            this.enabled = enabled;
            this.nodeIds = nodeIds == null ? Collections.emptyList() : Collections.unmodifiableList(new ArrayList<>(nodeIds));
            this.strategy = normalizeStrategy(strategy);
            this.outagePolicy = normalizeOutagePolicy(outagePolicy);
            this.bindings = bindings == null ? Collections.emptyList() : Collections.unmodifiableList(new ArrayList<>(bindings));
        }

        public boolean isStrictHold() {
            return OUTAGE_STRICT_HOLD.equals(outagePolicy);
        }

        /**
         * Resolves the active exit node for this group pool.
         * Enforces StrictHold: when all pool nodes are unreachable/offline and `outagePolicy` is
         * `strict_hold`, fails closed (`reject:strict_hold`) rather than leaking to `defaultExit`.
         */
        public String resolveExit(List<FlxNode> allNodes, String defaultExit) {
            if (!enabled) {
                return defaultExit;
            }
            List<FlxNode> pool = new ArrayList<>();
            if (allNodes != null) {
                for (FlxNode n : allNodes) {
                    if (nodeIds.contains(n.id) || nodeIds.contains(n.name)) {
                        if (n.rttMs > 0) {
                            pool.add(n);
                        }
                    }
                }
            }
            if (pool.isEmpty()) {
                return isStrictHold() ? OUTBOUND_STRICT_HOLD_REJECT : defaultExit;
            }
            if (STRATEGY_FASTEST.equals(strategy)) {
                FlxNode best = pool.get(0);
                for (int i = 1; i < pool.size(); i++) {
                    if (pool.get(i).rttMs < best.rttMs) {
                        best = pool.get(i);
                    }
                }
                return best.id;
            }
            return pool.get(0).id;
        }

        public JSONObject toJson() {
            JSONObject o = new JSONObject();
            try {
                o.put("group_id", groupId);
                o.put("name", name);
                o.put("kind", kind);
                o.put("enabled", enabled);
                o.put("node_ids", new JSONArray(nodeIds));
                o.put("strategy", strategy);
                o.put("outage_policy", outagePolicy);
                o.put("bindings", new JSONArray(bindings));
            } catch (Exception ignored) { }
            return o;
        }

        public static OutboundGroup fromJson(JSONObject o) {
            List<String> ids = new ArrayList<>();
            JSONArray nArr = o.optJSONArray("node_ids");
            if (nArr != null) {
                for (int i = 0; i < nArr.length(); i++) {
                    String s = nArr.optString(i, "");
                    if (!s.isEmpty()) ids.add(s);
                }
            }
            List<String> binds = new ArrayList<>();
            JSONArray bArr = o.optJSONArray("bindings");
            if (bArr != null) {
                for (int i = 0; i < bArr.length(); i++) {
                    String s = bArr.optString(i, "");
                    if (!s.isEmpty()) binds.add(s);
                }
            }
            String gid = o.optString("group_id", "grp-1");
            return new OutboundGroup(
                gid,
                o.optString("name", gid),
                o.optString("kind", "named"),
                o.optBoolean("enabled", true),
                ids,
                o.optString("strategy", STRATEGY_FASTEST),
                o.optString("outage_policy", OUTAGE_STRICT_HOLD),
                binds
            );
        }
    }

    public static final class ActiveExitSummary {
        public final int activeGroupCount;
        public final int borrowedCircleCount;
        public final boolean ephemeralPoolActive;
        public final boolean capsuleVisible;

        public ActiveExitSummary(int activeGroupCount, int borrowedCircleCount, boolean ephemeralPoolActive) {
            this.activeGroupCount = activeGroupCount;
            this.borrowedCircleCount = borrowedCircleCount;
            this.ephemeralPoolActive = ephemeralPoolActive;
            this.capsuleVisible = activeGroupCount > 0 || borrowedCircleCount > 0 || ephemeralPoolActive;
        }

        public static ActiveExitSummary compute(List<OutboundGroup> groups, List<CircleItem> circles) {
            int activeG = 0;
            boolean ephemeral = false;
            if (groups != null) {
                for (OutboundGroup g : groups) {
                    if (g.enabled && !g.nodeIds.isEmpty()) {
                        activeG++;
                        if ("ephemeral_pool".equals(g.kind)) {
                            ephemeral = true;
                        }
                    }
                }
            }
            int sharedC = 0;
            if (circles != null) {
                for (CircleItem c : circles) {
                    if (c.enabled && c.isVpnShareEnabled()) {
                        sharedC++;
                    }
                }
            }
            return new ActiveExitSummary(activeG, sharedC, ephemeral);
        }
    }

    public static boolean shouldShowCircleSwitcher(List<CircleItem> circles) {
        return circles != null && circles.size() > 1;
    }

    public static String normalizeVpnShareMode(String raw) {
        if (VPN_SHARE_EXIT_ONLY.equals(raw)) return VPN_SHARE_EXIT_ONLY;
        if (VPN_SHARE_FULL_SUB_SYNC.equals(raw)) return VPN_SHARE_FULL_SUB_SYNC;
        return VPN_SHARE_DISABLED;
    }

    public static String normalizeStrategy(String raw) {
        if (STRATEGY_FAILOVER.equals(raw)) return STRATEGY_FAILOVER;
        if (STRATEGY_LOAD_BALANCE.equals(raw)) return STRATEGY_LOAD_BALANCE;
        return STRATEGY_FASTEST;
    }

    public static String normalizeOutagePolicy(String raw) {
        if (OUTAGE_FALLBACK_DEFAULT.equals(raw)) return OUTAGE_FALLBACK_DEFAULT;
        return OUTAGE_STRICT_HOLD;
    }

    public static String makeSlug(String displayName, String prefix, Set<String> existing) {
        String lower = displayName == null ? "" : displayName.toLowerCase(Locale.US);
        StringBuilder out = new StringBuilder();
        boolean prevDash = false;
        for (int i = 0; i < lower.length(); i++) {
            char ch = lower.charAt(i);
            if ((ch >= 'a' && ch <= 'z') || (ch >= '0' && ch <= '9')) {
                out.append(ch);
                prevDash = false;
            } else if (out.length() > 0 && !prevDash) {
                out.append('-');
                prevDash = true;
            }
        }
        while (out.length() > 0 && out.charAt(out.length() - 1) == '-') {
            out.deleteCharAt(out.length() - 1);
        }
        String base = out.toString();
        if (base.isEmpty() || isReserved(base)) {
            int hash = 0x811c9dc5;
            byte[] utf8 = (displayName == null ? "" : displayName).getBytes(java.nio.charset.StandardCharsets.UTF_8);
            for (byte b : utf8) {
                hash = (hash ^ (b & 0xFF)) * 0x01000193;
            }
            base = prefix + "-" + Integer.toHexString(hash & 0xFFFF);
        }
        if (base.length() > 26) {
            base = base.substring(0, 26);
            while (base.endsWith("-")) base = base.substring(0, base.length() - 1);
        }
        String candidate = base;
        int suffix = 2;
        while ((existing != null && existing.contains(candidate)) || isReserved(candidate)) {
            String pfx = base.length() > 24 ? base.substring(0, 24) : base;
            candidate = pfx + "-" + suffix;
            suffix++;
        }
        return candidate;
    }

    private static boolean isReserved(String s) {
        for (String r : RESERVED_SLUGS) {
            if (r.equals(s)) return true;
        }
        return false;
    }
}
