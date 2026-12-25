// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;

namespace Flx.Windows.Shell
{
    public sealed record FlxReleaseScope(
        bool ShowBuiltinAi,
        bool ShowLiveConns,
        bool ShowV2Devices,
        bool ShowTrafficTakeoverToggle,
        bool OpenAccessHttpOnly
    )
    {
        public static readonly FlxReleaseScope V1Desktop = new(
            ShowBuiltinAi: false,
            ShowLiveConns: false,
            ShowV2Devices: false,
            ShowTrafficTakeoverToggle: true,
            OpenAccessHttpOnly: false
        );
    }

    public static class FlxV1Navigation
    {
        public static readonly IReadOnlyList<string> DesktopPrimaryNav = new[] { "home", "proxy", "mesh" };
        public static readonly IReadOnlyList<string> DesktopFooterNav = new[] { "feedback", "settings" };
        public static readonly IReadOnlyList<string> SettingsTabsV1 = new[]
        {
            "general", "open_access", "permissions", "logs", "advanced", "about"
        };
    }

    public sealed record FlxHomeSummaryCell(string Id, string Line1Label, string Line2Value, string Line3Detail);

    public sealed record FlxToastSpec(string Message, bool IsMultiline, int CornerRadiusPx, bool HasLogo = false, int DurationMs = 2400)
    {
        public static FlxToastSpec Create(string message, int durationMs = 2400)
        {
            string trimmed = (message ?? string.Empty).Trim();
            bool multi = trimmed.Contains('\n') || trimmed.Length > 34;
            return new FlxToastSpec(trimmed, multi, multi ? 14 : 999, HasLogo: false, DurationMs: durationMs);
        }
    }

    public sealed record FlxGeneralDesktopPrefs(
        bool LaunchAtLogin = false,
        bool SilentToTray = false,
        string OnCloseAction = "tray",
        bool TrayShowSpeed = true
    );

    public sealed record FlxAdvancedDesktopPrefs(
        string DnsMode = "fakeip",
        int ProxyPort = 7890,
        bool LanShare = false,
        string CustomRelayUrl = ""
    );

    public sealed record FlxSubscriptionRecord(
        string SubId,
        string Name,
        string Url,
        IReadOnlyList<string> NodeNames,
        string FetchVia = "auto",
        string UserAgent = "flx",
        double UsedGb = 0.0,
        double TotalGb = 100.0,
        int ExpiresDays = 30,
        string? SyncError = null,
        bool Expanded = true
    );

    public sealed record FlxRuleEntryRecord(
        string RuleId,
        string Name,
        IReadOnlyList<string> Addresses,
        IReadOnlyList<string> Apps,
        string Action = "proxy",
        string ExitTarget = FlxRoutingModes.AutoFastestOutbound,
        string Strategy = FlxNodeStrategies.Fastest,
        bool Enabled = true,
        bool Expanded = false
    );

    public sealed record FlxRuleGroupRecord(
        string GroupId,
        string Name,
        string Kind,
        IReadOnlyList<FlxRuleEntryRecord> Rules
    );

    public sealed record FlxNearbyDeviceRecord(string DeviceId, string Name, string Ip, string Kind = "laptop");

    public sealed record FlxAuditLogEntry(
        string EntryId,
        string Timestamp,
        string Actor,
        string Action,
        string Detail,
        string Status = "ok",
        bool Undoable = true
    );

    public sealed record FlxPairSessionRecord(
        string ActiveTab,
        string TargetLanId,
        string PairLink,
        string ShortCode,
        string SasCode,
        string SasState,
        string SasPeerName
    )
    {
        public static FlxPairSessionRecord CreateDefault() => new(
            ActiveTab: "connect",
            TargetLanId: "personal",
            PairLink: "flx://pair?k=win-pub-ed25519&t=AB12CD34",
            ShortCode: "AB12-CD34",
            SasCode: string.Empty,
            SasState: "idle",
            SasPeerName: string.Empty
        );
    }

    public sealed record FlxRemoteRuleSetRecord(
        string Id,
        string Name,
        string Url,
        string Format = "mrs",
        string Outbound = "proxy",
        int UpdateIntervalHours = 24
    );

    public sealed record FlxRuleDbState(
        string GeoVersion,
        string GeoAutoUpdate,
        string GeoSourceUrl,
        IReadOnlyList<FlxRemoteRuleSetRecord> RemoteRuleSets
    )
    {
        public static FlxRuleDbState CreateDefault() => new(
            GeoVersion: "v2026.12.24",
            GeoAutoUpdate: "daily",
            GeoSourceUrl: "https://rules.flx.dev/geosite-geoip.dat",
            RemoteRuleSets: Array.Empty<FlxRemoteRuleSetRecord>()
        );
    }

    public sealed record FlxSubFetchOptions(string FetchVia = "auto", string UserAgent = "flx");

    public sealed record FlxMeshSelfDeviceState(
        string DeviceName,
        bool ShieldsUp,
        bool AllowExitNode,
        bool SubnetSharingEnabled,
        IReadOnlyList<string> SubnetRoutes,
        string CustomRelayUrl,
        IReadOnlyList<string> CircleIds,
        IReadOnlyDictionary<string, string> LanIps
    )
    {
        public static FlxMeshSelfDeviceState CreateDefault() => new(
            DeviceName: Environment.MachineName,
            ShieldsUp: false,
            AllowExitNode: false,
            SubnetSharingEnabled: false,
            SubnetRoutes: new[] { "192.168.1.0/24" },
            CustomRelayUrl: string.Empty,
            CircleIds: new[] { "personal" },
            LanIps: new Dictionary<string, string> { ["personal"] = "100.64.1.1" }
        );
    }

    public sealed record FlxOpenAccessDesktopState(
        bool StdioEnabled,
        bool HttpEnabled,
        int HttpPort,
        int TimeoutSec,
        IReadOnlyList<string> HttpLanCircles,
        bool CliInstalled
    )
    {
        public static FlxOpenAccessDesktopState CreateDefault() => new(
            StdioEnabled: true,
            HttpEnabled: false,
            HttpPort: 7891,
            TimeoutSec: 30,
            HttpLanCircles: Array.Empty<string>(),
            CliInstalled: false
        );
    }

    public sealed record FlxZeroTabFeedbackDraft(
        string Text,
        IReadOnlyList<string> Screenshots,
        string Contact,
        bool IncludeDiagnostics,
        bool PreviewDiagnostics
    )
    {
        public const int MaxScreenshots = 4;
        public bool CanSubmit => !string.IsNullOrWhiteSpace(Text) || Screenshots.Count > 0;
        public static FlxZeroTabFeedbackDraft Empty() => new(string.Empty, Array.Empty<string>(), string.Empty, true, false);
    }

    public sealed record FlxWindowsPermissionItem(
        string Id,
        string Title,
        string TechnicalKey,
        string Description,
        bool Granted
    )
    {
        public static readonly IReadOnlyList<FlxWindowsPermissionItem> Defaults = new[]
        {
            new FlxWindowsPermissionItem(
                "wintun_driver",
                "Wintun Virtual NIC Driver",
                "wintun.dll / FlxWintunBridge",
                "Kernel-mode TUN virtual adapter for full-traffic takeover including non-proxy apps.",
                false
            ),
            new FlxWindowsPermissionItem(
                "windows_firewall",
                "Windows Defender Firewall",
                "New-NetFirewallRule (flx Sovereign Mesh)",
                "Allow inbound UDP/TCP peer-to-peer mesh traffic on private LAN interfaces.",
                false
            ),
            new FlxWindowsPermissionItem(
                "flx_service",
                "Windows Background Service",
                "FlxDaemon (Named Pipe \\\\.\\pipe\\flx-daemon)",
                "Zero-UAC service daemon managing routing, subscriptions, and tunnel lifecycle.",
                true
            ),
            new FlxWindowsPermissionItem(
                "local_lan",
                "Local Network & mDNS",
                "Private Network Profile",
                "Direct LAN peer discovery and per-circle HTTP MCP endpoint access.",
                true
            )
        };
    }

    public static class FlxWindowsV1SummaryBuilder
    {
        public static IReadOnlyList<FlxHomeSummaryCell> BuildFourColumnSummary(
            bool connected,
            string routingMode,
            string selectedOutbound,
            OutboundNodeRecord? activeNode,
            int totalNodes,
            int totalRules,
            string nodeStrategy = FlxNodeStrategies.Fastest,
            string locale = "en"
        )
        {
            string T(string zh, string en) => FlxDynamicI18n.Translate(zh, en, locale);
            bool isAuto = string.Equals(selectedOutbound, FlxRoutingModes.AutoFastestOutbound, StringComparison.OrdinalIgnoreCase);
            string rtt = FlxLatencyFormatter.FormatMs(activeNode?.LastRttMs);
            (string mVal, string mSub) = FlxRoutingModes.NormalizeForegroundMode(routingMode) switch
            {
                FlxRoutingModes.Global => (T("全局", "Global"), T("全部流量走代理", "All traffic via proxy")),
                FlxRoutingModes.Direct => (T("直连", "Direct"), T("全部流量直接连接", "All traffic direct")),
                _ => (T("规则", "Rule"), T("{0} 条规则", "{0} routing rules").Replace("{0}", totalRules.ToString()))
            };
            (string sVal, string sSub) = isAuto
                ? FlxNodeStrategies.Normalize(nodeStrategy) switch
                {
                    FlxNodeStrategies.Failover => (T("故障转移", "Failover"), T("主节点异常时自动顺延切换", "Auto fail over on error")),
                    FlxNodeStrategies.Random => (T("随机均衡", "Load Balance"), T("在可用节点间随机分摊流量", "Distribute randomly")),
                    _ => (T("速度优先", "Fastest"), T("自动选择延迟最低节点", "Auto pick lowest RTT"))
                }
                : (T("手动固定", "Pinned"), T("固定单一节点", "Fixed single node"));

            return new[]
            {
                new FlxHomeSummaryCell("mode", T("代理模式", "Proxy Mode"), mVal, mSub),
                new FlxHomeSummaryCell(
                    "scope",
                    T("出口范围", "Exit Scope"),
                    isAuto ? T("全部节点", "All Nodes") : (activeNode?.RegionIso ?? T("手动", "Manual")),
                    T("{0} 个可用节点", "{0} available nodes").Replace("{0}", totalNodes.ToString())
                ),
                new FlxHomeSummaryCell("strategy", T("节点策略", "Node Strategy"), sVal, sSub),
                new FlxHomeSummaryCell(
                    "exit",
                    T("当前出口", "Active Exit"),
                    connected ? (activeNode?.Name ?? T("自动", "Auto")) : T("未开启", "Off"),
                    connected ? $"{rtt} · {activeNode?.Protocol ?? "VLESS"}" : T("当前不经过 flx 代理，全部流量直接连接", "Direct connection without flx proxy")
                )
            };
        }
    }
}
