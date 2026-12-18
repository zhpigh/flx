// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// Declarative view descriptors for the native WinUI 3 / Fluent desktop shell.
    /// Guarantees 1:1 product parity with macOS:
    /// - Pure 2-mode segmented toggle (`Rule | Global`)
    /// - Pinned top `Auto Select (Fastest)` row skipping airport info placeholder nodes
    /// - Decoupled sort & filter controls
    /// - Zero bare trash icons: hover `...` overflow button + right-click context menu
    /// - 4-layer rules workbench + per-node `allow_only` / `direct_bypass` + `rules.test` attribution
    /// - Permanent device pairing (QR + Link + Short Code + Regenerate + First-Time Approval)
    ///   with relay URL hidden behind an Advanced disclosure by default
    /// - 3-state device lifecycle (Connected -> Disconnect keep record -> Reconnect / Forget)
    /// - Subscription sovereignty summary + owner decision (`nodes_only` / `full` / `reject`)
    /// - Windows Defender 1-click allow + automatic retest card
    /// </summary>
    public sealed record DesktopRowAction(string ActionId, string Label, bool Destructive);

    public sealed record DesktopNodeRowModel(
        string NodeId,
        string Title,
        string Subtitle,
        string RegionIso,
        string Protocol,
        int? RttMs,
        bool IsPinnedAutoSelect,
        bool IsSelected,
        bool HasBareTrashIcon,
        IReadOnlyList<DesktopRowAction> HoverOverflowAndContextMenu
    );

    public sealed record DesktopMeshPeerRowModel(
        string PeerId,
        string DisplayName,
        string StateLabel,
        string MediumLabel,
        string OwnershipBadge,
        bool CanDisconnectKeepRecord,
        bool CanReconnectWithoutScan,
        bool CanForgetDevice,
        bool NeedsFirstTimeApproval
    );

    public static class FlxWindowsViewModelBuilder
    {
        public static IReadOnlyList<string> BuildForegroundModeTabs() => FlxRoutingModes.UiModes;

        public static IReadOnlyList<DesktopNodeRowModel> BuildNodeList(
            IReadOnlyList<OutboundNodeRecord> allNodes,
            IReadOnlyDictionary<string, NodePolicyRecord> policies,
            string selectedOutbound,
            NodeFilterScope filterScope,
            string? filterValue,
            string? searchQuery,
            NodeSortMode sortMode
        )
        {
            var rows = new List<DesktopNodeRowModel>();
            var fastest = NodeCollectionPipeline.ResolveAutoFastest(allNodes, policies);
            bool autoSelected = string.Equals(selectedOutbound, FlxRoutingModes.AutoFastestOutbound, StringComparison.OrdinalIgnoreCase);

            rows.Add(new DesktopNodeRowModel(
                NodeId: FlxRoutingModes.AutoFastestOutbound,
                Title: "Auto Select (Fastest)",
                Subtitle: fastest != null ? $"Current fastest: {fastest.Name}" : "Probing eligible nodes...",
                RegionIso: fastest?.RegionIso ?? "AUTO",
                Protocol: fastest?.Protocol ?? "AUTO",
                RttMs: fastest?.LastRttMs,
                IsPinnedAutoSelect: true,
                IsSelected: autoSelected,
                HasBareTrashIcon: false,
                HoverOverflowAndContextMenu: new[]
                {
                    new DesktopRowAction("probe_all", "Test All Latencies", false)
                }
            ));

            var filtered = NodeCollectionPipeline.FilterAndSort(allNodes, filterScope, filterValue, searchQuery, sortMode);
            foreach (var node in filtered)
            {
                bool hasPolicy = policies.TryGetValue(node.Name, out var pol)
                    && (pol.ModeOverride != "follow_global" || pol.AllowOnly.Count > 0 || pol.DirectBypass.Count > 0);
                rows.Add(new DesktopNodeRowModel(
                    NodeId: node.Name,
                    Title: node.Name,
                    Subtitle: hasPolicy ? $"{node.Protocol} · Custom node policy" : node.Protocol,
                    RegionIso: node.RegionIso,
                    Protocol: node.Protocol,
                    RttMs: node.LastRttMs,
                    IsPinnedAutoSelect: false,
                    IsSelected: string.Equals(selectedOutbound, node.Name, StringComparison.Ordinal),
                    HasBareTrashIcon: false,
                    HoverOverflowAndContextMenu: new[]
                    {
                        new DesktopRowAction("node_policy", "Node Exclusive Rules...", false),
                        new DesktopRowAction("probe_node", "Test Latency", false),
                        new DesktopRowAction("remove_node", "Remove Node", true)
                    }
                ));
            }
            return rows;
        }

        public static IReadOnlyList<DesktopMeshPeerRowModel> BuildMeshPeerRows(IEnumerable<MeshPeerDevice> peers)
        {
            return peers.Select(p => new DesktopMeshPeerRowModel(
                PeerId: p.PeerId,
                DisplayName: p.DisplayName,
                StateLabel: p.LifecycleState switch
                {
                    MeshDeviceLifecycleState.Connected => "Connected",
                    MeshDeviceLifecycleState.Disconnected => "Disconnected (Saved)",
                    _ => "Awaiting First-Time Approval"
                },
                MediumLabel: p.RttMs.HasValue && p.RttMs.Value > 0
                    ? $"{p.Medium} · {FlxLatencyFormatter.FormatMs(p.RttMs)}"
                    : $"{p.Medium} · {FlxLatencyFormatter.UnmeasuredPlaceholder}",
                OwnershipBadge: p.Ownership == DeviceOwnership.Mine ? "My Device (Auto Sync)" : "Other Device (Approval Required)",
                CanDisconnectKeepRecord: p.LifecycleState == MeshDeviceLifecycleState.Connected,
                CanReconnectWithoutScan: p.LifecycleState == MeshDeviceLifecycleState.Disconnected,
                CanForgetDevice: p.LifecycleState != MeshDeviceLifecycleState.PendingApproval,
                NeedsFirstTimeApproval: p.LifecycleState == MeshDeviceLifecycleState.PendingApproval
            )).ToList();
        }

        public static string FormatMatchedLayerLabel(string matchedLayerWire) => matchedLayerWire switch
        {
            "anti_self_lockout" => "Layer 1 · Anti-Self-Lockout Pin",
            "node_policy" => "Layer 2 · Per-Node Exclusive Policy",
            "user_rule" => "Layer 3 · Flexible User Rule",
            _ => "Layer 4 · Global / Rule Default"
        };

        public static string FormatSubscriptionShareChoice(SubscriptionShareDecision decision) => decision switch
        {
            SubscriptionShareDecision.NodesOnly => "Share Nodes Only (Hide Subscription Link)",
            SubscriptionShareDecision.Full => "Share Full Subscription",
            _ => "Reject Request"
        };
    }
}
