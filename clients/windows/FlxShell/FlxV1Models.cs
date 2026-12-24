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
            int totalRules
        )
        {
            bool isAuto = string.Equals(selectedOutbound, FlxRoutingModes.AutoFastestOutbound, StringComparison.OrdinalIgnoreCase);
            string rtt = FlxLatencyFormatter.FormatMs(activeNode?.LastRttMs);
            return new[]
            {
                new FlxHomeSummaryCell(
                    "mode",
                    "Proxy Mode",
                    routingMode == FlxRoutingModes.Global ? "Global" : "Rule",
                    routingMode == FlxRoutingModes.Global ? "All traffic via proxy" : $"{totalRules} routing rules"
                ),
                new FlxHomeSummaryCell(
                    "scope",
                    "Exit Scope",
                    isAuto ? "All Nodes" : (activeNode?.RegionIso ?? "Manual"),
                    $"{totalNodes} available nodes"
                ),
                new FlxHomeSummaryCell(
                    "strategy",
                    "Node Strategy",
                    isAuto ? "Fastest" : "Pinned",
                    isAuto ? "Auto pick lowest RTT" : "Fixed single node"
                ),
                new FlxHomeSummaryCell(
                    "exit",
                    "Active Exit",
                    connected ? (activeNode?.Name ?? "Auto") : "Off",
                    connected ? $"{rtt} · {activeNode?.Protocol ?? "VLESS"}" : "Enable proxy to route"
                )
            };
        }
    }
}
