// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.vpn;

import dev.flx.android.model.FlxNode;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Pure-Java 4-layer routing, CN direct GeoIP/domain split, per-node policy,
 * and placeholder-safe auto-select exit engine for `FlxVpnService`.
 */
public final class FlxRoutingEngine {
    public static final String MODE_RULE = "rule";
    public static final String MODE_GLOBAL = "global";
    public static final String MODE_DIRECT = "direct";

    public static final String LAYER_ANTI_SELF_LOCKOUT = "anti_self_lockout";
    public static final String LAYER_MESH_VIRTUAL_LAN = "mesh_virtual_lan";
    public static final String LAYER_NODE_POLICY = "node_policy";
    public static final String LAYER_USER_RULE = "user_rule";
    public static final String LAYER_GEOIP_CN_DIRECT = "geoip_cn_direct";
    public static final String LAYER_GLOBAL_DEFAULT = "global_default";

    public static final String OUTBOUND_DIRECT = "direct";
    public static final String OUTBOUND_MESH_TUN = "mesh_tun";

    public static final String POLICY_FOLLOW_GLOBAL = "follow_global";
    public static final String POLICY_FORCE_GLOBAL = "force_global";
    public static final String POLICY_RULE_ONLY = "rule_only";

    private static final List<String> CN_DIRECT_DOMAINS = Collections.unmodifiableList(Arrays.asList(
        "cn", "baidu.com", "bdstatic.com", "qq.com", "weixin.qq.com", "wechat.com",
        "taobao.com", "tmall.com", "alicdn.com", "aliyun.com", "alipay.com", "jd.com",
        "163.com", "126.com", "bilibili.com", "hdslb.com", "zhihu.com", "douyin.com",
        "bytedance.com", "meituan.com", "xiaohongshu.com", "weibo.com", "mi.com",
        "xiaomi.com", "huawei.com", "oppo.com", "vivo.com", "tencent.com", "sina.com.cn"
    ));

    private static final List<String> CN_AND_LAN_CIDRS = Collections.unmodifiableList(Arrays.asList(
        "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16",
        "1.0.1.0/24", "1.2.0.0/16", "14.16.0.0/12", "27.0.0.0/11", "36.0.0.0/10",
        "39.128.0.0/10", "42.80.0.0/12", "58.14.0.0/15", "59.32.0.0/11", "60.0.0.0/10",
        "61.128.0.0/10", "101.0.0.0/10", "106.0.0.0/10", "110.0.0.0/9", "111.0.0.0/10",
        "112.0.0.0/9", "113.0.0.0/9", "114.0.0.0/9", "115.0.0.0/9", "116.0.0.0/9",
        "117.0.0.0/9", "118.0.0.0/9", "119.0.0.0/9", "120.0.0.0/9", "121.0.0.0/9",
        "122.0.0.0/9", "123.0.0.0/9", "124.0.0.0/9", "125.0.0.0/9", "180.64.0.0/10",
        "182.0.0.0/10", "183.0.0.0/10", "218.0.0.0/10", "219.128.0.0/10",
        "220.160.0.0/11", "221.0.0.0/10", "222.0.0.0/10", "223.64.0.0/10"
    ));

    private static final List<String> PLACEHOLDER_KEYWORDS = Collections.unmodifiableList(Arrays.asList(
        "traffic reset", "expire date", "expiration", "remaining", "days left",
        "next reset", "reset date", "剩余流量", "流量剩余", "套餐到期", "到期时间",
        "过期时间", "距离下次重置", "下次重置", "官网", "重置", "永久域名", "公告", "续费"
    ));

    public static final class UserRule {
        public final String id;
        public final String matchType; // "domain_suffix" | "ip_cidr"
        public final String value;
        public final String outbound;
        public final boolean enabled;

        public UserRule(String id, String matchType, String value, String outbound, boolean enabled) {
            this.id = id;
            this.matchType = matchType;
            this.value = value;
            this.outbound = outbound;
            this.enabled = enabled;
        }
    }

    public static final class NodePolicy {
        public final String nodeName;
        public final String modeOverride; // follow_global | force_global | rule_only
        public final List<String> allowOnly;
        public final List<String> directBypass;

        public NodePolicy(String nodeName, String modeOverride, List<String> allowOnly, List<String> directBypass) {
            this.nodeName = nodeName;
            this.modeOverride = modeOverride == null ? POLICY_FOLLOW_GLOBAL : modeOverride;
            this.allowOnly = allowOnly == null ? Collections.emptyList() : new ArrayList<>(allowOnly);
            this.directBypass = directBypass == null ? Collections.emptyList() : new ArrayList<>(directBypass);
        }
    }

    public static final class RouteDecision {
        public final String canonicalTarget;
        public final String matchedLayer;
        public final String outbound;
        public final String detail;

        public RouteDecision(String canonicalTarget, String matchedLayer, String outbound, String detail) {
            this.canonicalTarget = canonicalTarget;
            this.matchedLayer = matchedLayer;
            this.outbound = outbound;
            this.detail = detail;
        }
    }

    private final List<UserRule> userRules = new ArrayList<>();
    private final Map<String, NodePolicy> nodePolicies = new HashMap<>();

    public synchronized void setUserRules(List<UserRule> rules) {
        userRules.clear();
        if (rules != null) {
            userRules.addAll(rules);
        }
    }

    public synchronized void putNodePolicy(NodePolicy policy) {
        if (policy != null && policy.nodeName != null && !policy.nodeName.isEmpty()) {
            nodePolicies.put(policy.nodeName, policy);
        }
    }

    public synchronized Map<String, NodePolicy> getNodePoliciesSnapshot() {
        return new HashMap<>(nodePolicies);
    }

    public synchronized RouteDecision evaluate(String rawTarget, String mode, String activeExitName) {
        String host = extractHost(rawTarget);
        String exit = (activeExitName == null || activeExitName.isEmpty()) ? "proxy" : activeExitName;
        String effectiveMode = MODE_GLOBAL.equals(mode) ? MODE_GLOBAL
            : (MODE_DIRECT.equals(mode) ? MODE_DIRECT : MODE_RULE);

        // Layer 1: Anti-self-lockout (loopback & local control plane always direct)
        if (isLoopbackTarget(host)) {
            return new RouteDecision(host, LAYER_ANTI_SELF_LOCKOUT, OUTBOUND_DIRECT, "loopback pinned");
        }

        // Layer 2: 100.64.0.0/10 CGNAT virtual LAN & MagicDNS .flx suffix
        if (host.endsWith(".flx") || matchIpv4Cidr(host, "100.64.0.0/10")) {
            return new RouteDecision(host, LAYER_MESH_VIRTUAL_LAN, OUTBOUND_MESH_TUN, "cgnat-100.64/.flx");
        }

        if (MODE_DIRECT.equals(effectiveMode)) {
            return new RouteDecision(host, LAYER_GLOBAL_DEFAULT, OUTBOUND_DIRECT, "direct_mode");
        }

        // Layer 3: Single-node policy override (directBypass / allowOnly / force_global)
        NodePolicy policy = nodePolicies.get(exit);
        if (policy != null) {
            if (matchesAnyPattern(host, policy.directBypass)) {
                return new RouteDecision(host, LAYER_NODE_POLICY, OUTBOUND_DIRECT, "node direct_bypass");
            }
            if (!policy.allowOnly.isEmpty()) {
                if (matchesAnyPattern(host, policy.allowOnly)) {
                    return new RouteDecision(host, LAYER_NODE_POLICY, exit, "node allow_only match");
                }
                return new RouteDecision(host, LAYER_NODE_POLICY, OUTBOUND_DIRECT, "node allow_only miss");
            }
            if (POLICY_FORCE_GLOBAL.equals(policy.modeOverride)) {
                return new RouteDecision(host, LAYER_NODE_POLICY, exit, "node force_global");
            }
        }

        // Layer 4: User rules -> CN GeoIP/Domain direct (rule mode) -> Global default
        if (MODE_RULE.equals(effectiveMode)) {
            for (UserRule rule : userRules) {
                if (!rule.enabled) continue;
                boolean matched = "ip_cidr".equals(rule.matchType)
                    ? matchIpv4Cidr(host, rule.value)
                    : matchDomainSuffix(host, rule.value);
                if (matched) {
                    return new RouteDecision(host, LAYER_USER_RULE, rule.outbound, "rule:" + rule.id);
                }
            }
            if (isCnDirectTarget(host)) {
                return new RouteDecision(host, LAYER_GEOIP_CN_DIRECT, OUTBOUND_DIRECT, "cn_direct");
            }
            return new RouteDecision(host, LAYER_GLOBAL_DEFAULT, exit, "rule_fallback_proxy");
        }
        return new RouteDecision(host, LAYER_GLOBAL_DEFAULT, exit, "global_proxy");
    }

    public static boolean isCnDirectTarget(String host) {
        if (host == null || host.isEmpty()) return false;
        if (parseIpv4(host) != null) {
            for (String cidr : CN_AND_LAN_CIDRS) {
                if (matchIpv4Cidr(host, cidr)) return true;
            }
            return false;
        }
        for (String suffix : CN_DIRECT_DOMAINS) {
            if (matchDomainSuffix(host, suffix)) return true;
        }
        return false;
    }

    public static boolean isPlaceholderNode(FlxNode node) {
        if (node == null) return true;
        if (node.port <= 0) return true;
        String srv = node.server == null ? "" : node.server.trim().toLowerCase(Locale.US);
        if (srv.isEmpty() || "localhost".equals(srv) || srv.endsWith(".localhost")
            || matchIpv4Cidr(srv, "127.0.0.0/8")
            || matchIpv4Cidr(srv, "198.18.0.0/15")
            || matchIpv4Cidr(srv, "0.0.0.0/8")) {
            return true;
        }
        String lower = node.name == null ? "" : node.name.trim().toLowerCase(Locale.US);
        for (String kw : PLACEHOLDER_KEYWORDS) {
            if (lower.contains(kw)) return true;
        }
        String compact = lower.replace(" ", "");
        return compact.contains("gb|") || compact.contains("tb|") || compact.contains("gb/");
    }

    public static FlxNode selectBestExit(List<FlxNode> nodes, Map<String, NodePolicy> policies) {
        if (nodes == null || nodes.isEmpty()) return null;
        FlxNode bestReachable = null;
        FlxNode firstValid = null;
        for (FlxNode n : nodes) {
            if (isPlaceholderNode(n)) continue;
            NodePolicy pol = policies == null ? null : policies.get(n.name);
            if (pol != null && POLICY_RULE_ONLY.equals(pol.modeOverride)) continue;
            if (firstValid == null) firstValid = n;
            if (n.rttMs > 0 && (bestReachable == null || n.rttMs < bestReachable.rttMs)) {
                bestReachable = n;
            }
        }
        return bestReachable != null ? bestReachable : firstValid;
    }

    public static boolean matchDomainSuffix(String host, String suffix) {
        if (host == null || suffix == null) return false;
        String h = host.toLowerCase(Locale.US);
        String s = suffix.toLowerCase(Locale.US);
        while (s.startsWith(".")) s = s.substring(1);
        if (s.isEmpty()) return false;
        return h.equals(s) || h.endsWith("." + s);
    }

    public static boolean matchIpv4Cidr(String ip, String cidr) {
        if (ip == null || cidr == null) return false;
        int slash = cidr.indexOf('/');
        if (slash <= 0 || slash >= cidr.length() - 1) return false;
        Long ipVal = parseIpv4(ip);
        Long netVal = parseIpv4(cidr.substring(0, slash));
        if (ipVal == null || netVal == null) return false;
        int prefix;
        try {
            prefix = Integer.parseInt(cidr.substring(slash + 1));
        } catch (NumberFormatException e) {
            return false;
        }
        if (prefix < 0 || prefix > 32) return false;
        long mask = prefix == 0 ? 0L : (0xFFFFFFFFL << (32 - prefix)) & 0xFFFFFFFFL;
        return (ipVal & mask) == (netVal & mask);
    }

    public static Long parseIpv4(String s) {
        if (s == null || s.isEmpty()) return null;
        String[] parts = s.split("\\.", -1);
        if (parts.length != 4) return null;
        long out = 0L;
        for (String p : parts) {
            if (p.isEmpty() || p.length() > 3) return null;
            int oct;
            try {
                oct = Integer.parseInt(p);
            } catch (NumberFormatException e) {
                return null;
            }
            if (oct < 0 || oct > 255) return null;
            out = (out << 8) | oct;
        }
        return out;
    }

    private static boolean matchesAnyPattern(String host, List<String> patterns) {
        for (String pat : patterns) {
            if (pat == null || pat.isEmpty()) continue;
            if (pat.contains("/") ? matchIpv4Cidr(host, pat) : matchDomainSuffix(host, pat)) {
                return true;
            }
        }
        return false;
    }

    private static boolean isLoopbackTarget(String host) {
        return "localhost".equals(host)
            || host.endsWith(".localhost")
            || "::1".equals(host)
            || matchIpv4Cidr(host, "127.0.0.0/8");
    }

    public static String extractHost(String rawTarget) {
        if (rawTarget == null) return "";
        String s = rawTarget.trim().toLowerCase(Locale.US);
        int scheme = s.indexOf("://");
        if (scheme >= 0) s = s.substring(scheme + 3);
        int slash = s.indexOf('/');
        if (slash >= 0) s = s.substring(0, slash);
        if (s.startsWith("[")) {
            int end = s.indexOf(']');
            return end > 0 ? s.substring(1, end) : s;
        }
        int colon = s.indexOf(':');
        return colon > 0 ? s.substring(0, colon) : s;
    }
}
