// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;

namespace Flx.Windows.Shell
{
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
        string VirtualIp,
        string StateLabel,
        string MediumLabel,
        string OwnershipBadge,
        bool CanDisconnectKeepRecord,
        bool CanReconnectWithoutScan,
        bool CanForgetDevice,
        bool NeedsFirstTimeApproval
    );

    /// <summary>
    /// Localized declarative view descriptors for the WinUI 3 desktop shell.
    /// Every user-visible string routes through `FlxDynamicI18n.Translate` with canonical V1 terms.
    /// </summary>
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
            NodeSortMode sortMode,
            string locale = "en"
        )
        {
            string T(string zh, string en) => FlxDynamicI18n.Translate(zh, en, locale);
            var rows = new List<DesktopNodeRowModel>();
            var fastest = NodeCollectionPipeline.ResolveAutoFastest(allNodes, policies);
            bool autoSelected = string.Equals(selectedOutbound, FlxRoutingModes.AutoFastestOutbound, StringComparison.OrdinalIgnoreCase);

            rows.Add(new DesktopNodeRowModel(
                NodeId: FlxRoutingModes.AutoFastestOutbound,
                Title: T("速度优先", "Auto Select (Fastest)"),
                Subtitle: fastest != null ? $"{T("当前出口", "Active Exit")}: {fastest.Name}" : T("正在测速...", "Probing eligible nodes..."),
                RegionIso: fastest?.RegionIso ?? "AUTO",
                Protocol: fastest?.Protocol ?? "AUTO",
                RttMs: fastest?.LastRttMs,
                IsPinnedAutoSelect: true,
                IsSelected: autoSelected,
                HasBareTrashIcon: false,
                HoverOverflowAndContextMenu: new[]
                {
                    new DesktopRowAction("probe_all", T("全部测速", "Test All"), false)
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
                    Subtitle: hasPolicy ? $"{node.Protocol} · {T("自定义规则", "Custom node policy")}" : node.Protocol,
                    RegionIso: node.RegionIso,
                    Protocol: node.Protocol,
                    RttMs: node.LastRttMs,
                    IsPinnedAutoSelect: false,
                    IsSelected: string.Equals(selectedOutbound, node.Name, StringComparison.Ordinal),
                    HasBareTrashIcon: false,
                    HoverOverflowAndContextMenu: new[]
                    {
                        new DesktopRowAction("set_exit", T("设为出口", "Set as Exit"), false),
                        new DesktopRowAction("edit_node", T("编辑节点", "Edit Node"), false),
                        new DesktopRowAction("probe_node", T("单独测速", "Test Latency"), false),
                        new DesktopRowAction("remove_node", T("删除节点", "Remove Node"), true)
                    }
                ));
            }
            return rows;
        }

        public static IReadOnlyList<DesktopMeshPeerRowModel> BuildMeshPeerRows(
            IEnumerable<MeshPeerDevice> peers,
            string locale = "en"
        )
        {
            string T(string zh, string en) => FlxDynamicI18n.Translate(zh, en, locale);
            return peers.Select(p => new DesktopMeshPeerRowModel(
                PeerId: p.PeerId,
                DisplayName: p.DisplayName,
                VirtualIp: p.VirtualIp,
                StateLabel: p.LifecycleState switch
                {
                    MeshDeviceLifecycleState.Connected => T("在线", "Online"),
                    MeshDeviceLifecycleState.Disconnected => T("已暂停", "Paused"),
                    _ => T("等待验证", "Awaiting Approval")
                },
                MediumLabel: p.RttMs.HasValue && p.RttMs.Value > 0
                    ? $"{p.Medium} · {FlxLatencyFormatter.FormatMs(p.RttMs)}"
                    : $"{p.Medium} · {FlxLatencyFormatter.UnmeasuredPlaceholder}",
                OwnershipBadge: p.Ownership == DeviceOwnership.Mine ? T("我的设备", "My Device") : T("协作成员", "Shared Peer"),
                CanDisconnectKeepRecord: p.LifecycleState == MeshDeviceLifecycleState.Connected,
                CanReconnectWithoutScan: p.LifecycleState == MeshDeviceLifecycleState.Disconnected,
                CanForgetDevice: p.LifecycleState != MeshDeviceLifecycleState.PendingApproval,
                NeedsFirstTimeApproval: p.LifecycleState == MeshDeviceLifecycleState.PendingApproval
            )).ToList();
        }

        public static string FormatMatchedLayerLabel(string matchedLayerWire, string locale = "en")
        {
            string T(string zh, string en) => FlxDynamicI18n.Translate(zh, en, locale);
            return matchedLayerWire switch
            {
                "anti_self_lockout" => T("防自锁保护", "Anti-Self-Lockout Pin"),
                "node_policy" => T("节点专属策略", "Per-Node Exclusive Policy"),
                "user_rule" => T("自定义规则", "User Rule"),
                _ => T("兜底规则", "Fallback Rule")
            };
        }

        public static string FormatSubscriptionShareChoice(SubscriptionShareDecision decision, string locale = "en")
        {
            string T(string zh, string en) => FlxDynamicI18n.Translate(zh, en, locale);
            return decision switch
            {
                SubscriptionShareDecision.NodesOnly => T("仅共享节点", "Share Nodes Only"),
                SubscriptionShareDecision.Full => T("共享完整订阅", "Share Full Subscription"),
                _ => T("拒绝", "Reject")
            };
        }
    }
}
