// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// Foreground routing modes exposed in the desktop mode toggle: Rule | Global | Direct.
    /// </summary>
    public static class FlxRoutingModes
    {
        public const string Rule = "rule";
        public const string Global = "global";
        public const string Direct = "direct";
        public const string DirectRuleAction = "direct";
        public const string AutoFastestOutbound = "auto:fastest";

        public static readonly IReadOnlyList<string> UiModes = new[] { Rule, Global, Direct };

        public static string NormalizeForegroundMode(string? raw)
        {
            string v = (raw ?? string.Empty).Trim().ToLowerInvariant();
            if (v == Global) return Global;
            if (v == Direct) return Direct;
            return Rule;
        }
    }

    public static class FlxNodeStrategies
    {
        public const string Fastest = "fastest";
        public const string Failover = "failover";
        public const string Random = "random";
        public static readonly IReadOnlyList<string> All = new[] { Fastest, Failover, Random };

        public static string Normalize(string? raw)
        {
            string v = (raw ?? string.Empty).Trim().ToLowerInvariant();
            if (v == Failover) return Failover;
            if (v == Random) return Random;
            return Fastest;
        }
    }

    public enum NodeSortMode { Default, LatencyAsc, NameAsc, RegionAsc }
    public enum NodeFilterScope { All, ReachableOnly, Region, Protocol }
    public enum NodePolicyMode { FollowGlobal, ForceGlobal, RuleOnly }
    public enum MatchedLayer { AntiSelfLockout, NodePolicy, UserRule, GlobalDefault }
    public enum MeshDeviceLifecycleState { PendingApproval, Connected, Disconnected }
    public enum DeviceOwnership { Mine, Other }
    public enum SubscriptionShareDecision { NodesOnly, Full, Reject }

    public sealed record OutboundNodeRecord(
        string Name,
        string Server,
        int Port,
        string Protocol,
        string RegionIso,
        string Group,
        int? LastRttMs,
        bool IsBuiltin,
        bool IsInfoNode
    )
    {
        public bool IsInfoPlaceholder =>
            !IsBuiltin && (IsInfoNode || PlaceholderNodeDetector.IsPlaceholder(Name, Server, Port));
    }

    /// <summary>
    /// Mirrors `crates/flx-core/src/config/placeholder.rs` so airport announcement banners
    /// and dummy 127.x / 0.0.0.0 / 198.18.x records are always excluded from Auto Select.
    /// </summary>
    public static class PlaceholderNodeDetector
    {
        private static readonly string[] Keywords =
        {
            "traffic reset", "expire date", "expiration", "remaining", "days left",
            "next reset", "reset date", "剩余流量", "流量剩余", "套餐到期",
            "到期时间", "过期时间", "距离下次重置", "下次重置", "官网", "重置",
            "永久域名", "最新地址", "公告", "续费", "有效期", "节点更新"
        };

        public static bool IsPlaceholderName(string name)
        {
            string lower = (name ?? string.Empty).Trim().ToLowerInvariant();
            if (string.IsNullOrEmpty(lower)) return false;
            foreach (string kw in Keywords)
            {
                if (lower.Contains(kw, StringComparison.Ordinal)) return true;
            }
            string compact = string.Concat(lower.Where(c => !char.IsWhiteSpace(c)));
            return compact.Contains("gb|", StringComparison.Ordinal)
                || compact.Contains("tb|", StringComparison.Ordinal)
                || compact.Contains("gb/", StringComparison.Ordinal)
                || compact.Contains("tb/", StringComparison.Ordinal);
        }

        public static bool IsPlaceholderServer(string server)
        {
            string s = (server ?? string.Empty).Trim().ToLowerInvariant();
            if (string.IsNullOrEmpty(s) || s == "localhost" || s.EndsWith(".localhost", StringComparison.Ordinal))
                return true;
            if (s == "::" || s == "::1" || s == "[::]" || s == "[::1]")
                return true;
            string[] parts = s.Split('.');
            if (parts.Length == 4 && byte.TryParse(parts[0], out byte o0) && byte.TryParse(parts[1], out byte o1))
            {
                if (o0 == 0 || o0 == 127) return true;
                if (o0 == 198 && (o1 == 18 || o1 == 19)) return true;
            }
            return false;
        }

        public static bool IsPlaceholder(string name, string server, int port)
        {
            string lower = (name ?? string.Empty).Trim().ToLowerInvariant();
            if (lower == "direct" || lower == "reject") return false;
            return port <= 0 || IsPlaceholderServer(server) || IsPlaceholderName(name);
        }
    }

    public sealed record RuleConditionSpec(
        string Type,
        string Value,
        string? Host = null,
        int? Port = null,
        string? PathPrefix = null,
        string? Process = null,
        string? TargetHost = null,
        bool? IncludeChildren = null
    )
    {
        public static readonly IReadOnlyList<string> CanonicalTypes = new[]
        {
            "service_pack",
            "app_process",
            "domain_suffix",
            "ip_cidr",
            "api_endpoint",
            "process_and_target"
        };
    }

    public sealed record UserRuleRecord(
        string Id,
        bool Enabled,
        RuleConditionSpec Condition,
        string Outbound
    );

    public sealed record NodePolicyRecord(
        string NodeName,
        string ModeOverride,
        IReadOnlyList<RuleConditionSpec> AllowOnly,
        IReadOnlyList<RuleConditionSpec> DirectBypass
    )
    {
        public static readonly IReadOnlyList<string> CanonicalModes = new[]
        {
            "follow_global",
            "force_global",
            "rule_only"
        };
    }

    public sealed record RuleTestResult(
        string InputTarget,
        string CanonicalHost,
        int? Port,
        string? Path,
        string Mode,
        string MatchedLayerWire,
        string? MatchedRuleId,
        string ResolvedOutbound,
        bool FailClosed,
        IReadOnlyList<string> FallbackCandidates
    )
    {
        public static readonly IReadOnlyList<string> CanonicalMatchedLayers = new[]
        {
            "anti_self_lockout",
            "node_policy",
            "user_rule",
            "global_default"
        };
    }

    /// <summary>
    /// One permanent pairing code per device (QR + Pairing Link + Short Code).
    /// Default never expires (`TtlSecs == 0`, `Permanent == true`), supports on-demand
    /// `pair.regenerate` and first-time peer approval; relay URL stays hidden by default.
    /// </summary>
    public sealed record PermanentPairingState(
        string Uri,
        string ShortCode,
        string RoutingTag,
        string PubkeyFingerprint,
        bool Permanent,
        int TtlSecs,
        bool RelayAutoSelected,
        bool ShowAdvancedRelayInput,
        string? CustomRelayUrl
    )
    {
        public static string FormatShortCode(string routingTag)
        {
            string clean = new string((routingTag ?? string.Empty)
                .ToUpperInvariant()
                .Where(char.IsLetterOrDigit)
                .Take(8)
                .ToArray());
            if (clean.Length <= 4) return clean;
            return $"{clean[..4]}-{clean[4..]}";
        }
    }

    public sealed record MeshPeerDevice(
        string PeerId,
        string DisplayName,
        string VirtualIp,
        string Medium,
        int? RttMs,
        MeshDeviceLifecycleState LifecycleState,
        DeviceOwnership Ownership,
        bool SharesEgress
    );

    /// <summary>
    /// Subscription sovereignty summary: default hides raw subscription URL (`UrlHidden = true`),
    /// auto-syncs for own devices (`Ownership == Mine`), and gates others via owner decision
    /// (`nodes_only` / `full` / `reject`).
    /// </summary>
    public sealed record SubscriptionShareSummary(
        string Group,
        int NodeCount,
        IReadOnlyList<string> RegionTags,
        bool UrlHidden,
        bool AutoSyncOwnDevices
    );

    public sealed record PendingSubscriptionShareRequest(
        string RequestId,
        string PeerId,
        string PeerDisplayName,
        string Group,
        DeviceOwnership PeerOwnership
    );

    public sealed record DefenderFirewallStatus(
        bool RuleInstalled,
        bool LocalLoopbackOk,
        bool UdpMeshReachable,
        string LastCheckedIso,
        IReadOnlyList<string> GuideSteps
    )
    {
        public static DefenderFirewallStatus CreateDefaultGuide() => new(
            RuleInstalled: false,
            LocalLoopbackOk: true,
            UdpMeshReachable: false,
            LastCheckedIso: string.Empty,
            GuideSteps: new[]
            {
                "1. Click 'Allow in Windows Defender' to add inbound/outbound rules for flx-service.exe (UDP P2P + mDNS).",
                "2. If prompted by Windows Defender Security Alert, allow Private networks for flx.",
                "3. Click 'Retest Connectivity' to verify bidirectional P2P reachability."
            }
        );
    }

    public static class NodeCollectionPipeline
    {
        public static OutboundNodeRecord? ResolveAutoFastest(
            IEnumerable<OutboundNodeRecord> nodes,
            IReadOnlyDictionary<string, NodePolicyRecord> policies
        )
        {
            var eligible = nodes.Where(n =>
            {
                if (n.IsBuiltin || n.IsInfoPlaceholder) return false;
                if (policies.TryGetValue(n.Name, out var pol) && pol.ModeOverride == "rule_only") return false;
                return true;
            }).ToList();

            return eligible
                .Where(n => n.LastRttMs.HasValue && n.LastRttMs.Value > 0)
                .OrderBy(n => n.LastRttMs!.Value)
                .FirstOrDefault() ?? eligible.FirstOrDefault();
        }

        public static IReadOnlyList<OutboundNodeRecord> FilterAndSort(
            IEnumerable<OutboundNodeRecord> nodes,
            NodeFilterScope filterScope,
            string? filterValue,
            string? searchQuery,
            NodeSortMode sortMode
        )
        {
            IEnumerable<OutboundNodeRecord> q = nodes.Where(n => !n.IsBuiltin && !n.IsInfoPlaceholder);

            if (filterScope == NodeFilterScope.ReachableOnly)
                q = q.Where(n => n.LastRttMs.HasValue && n.LastRttMs.Value > 0);
            else if (filterScope == NodeFilterScope.Region && !string.IsNullOrWhiteSpace(filterValue))
                q = q.Where(n => string.Equals(n.RegionIso, filterValue, StringComparison.OrdinalIgnoreCase));
            else if (filterScope == NodeFilterScope.Protocol && !string.IsNullOrWhiteSpace(filterValue))
                q = q.Where(n => string.Equals(n.Protocol, filterValue, StringComparison.OrdinalIgnoreCase));

            if (!string.IsNullOrWhiteSpace(searchQuery))
            {
                string needle = searchQuery.Trim();
                q = q.Where(n =>
                    n.Name.Contains(needle, StringComparison.OrdinalIgnoreCase)
                    || n.RegionIso.Contains(needle, StringComparison.OrdinalIgnoreCase)
                    || n.Protocol.Contains(needle, StringComparison.OrdinalIgnoreCase));
            }

            return sortMode switch
            {
                NodeSortMode.LatencyAsc => q.OrderBy(n => n.LastRttMs ?? int.MaxValue).ThenBy(n => n.Name, StringComparer.Ordinal).ToList(),
                NodeSortMode.NameAsc => q.OrderBy(n => n.Name, StringComparer.OrdinalIgnoreCase).ToList(),
                NodeSortMode.RegionAsc => q.OrderBy(n => n.RegionIso, StringComparer.OrdinalIgnoreCase).ThenBy(n => n.LastRttMs ?? int.MaxValue).ToList(),
                _ => q.ToList()
            };
        }
    }
}
