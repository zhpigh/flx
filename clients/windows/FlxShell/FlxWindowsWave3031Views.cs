// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;

namespace Flx.Windows.Shell
{
    public sealed record DesktopCircleSwitcherModel(
        bool Visible,
        string SelectedCircleId,
        string ActiveSubnetCidr,
        string ActiveDnsSuffix,
        string ActiveVpnShareMode,
        bool ShowAdvancedCreateCircle,
        IReadOnlyList<CircleRecord> Circles
    );

    public sealed record DesktopOutboundGroupRowModel(
        string GroupId,
        string Name,
        int PoolSize,
        string StrategyWire,
        string OutagePolicyWire,
        bool Enabled,
        bool IsStrictHold,
        bool HasBareTrashIcon,
        IReadOnlyList<DesktopRowAction> OverflowActions
    );

    public sealed record DesktopFeedbackPanelModel(
        string Title,
        string Subtitle,
        bool Expanded,
        bool HasVerifiedPreview,
        bool UserConsented,
        bool SubmitEnabled,
        string SchemaVersion,
        IReadOnlyList<string> Routes
    );

    /// <summary>
    /// Strategy B monochrome progressive-disclosure view builders & 6-locale copy for Windows Wave 30+31.
    /// </summary>
    public static class FlxWindowsWave3031Views
    {
        public static DesktopCircleSwitcherModel BuildCircleSwitcher(
            IReadOnlyList<CircleRecord> circles,
            string selectedCircleId,
            bool showAdvancedCreateCircle = false
        )
        {
            var list = circles.Count > 0 ? circles : new[] { CircleRecord.CreateDefaultPersonal() };
            var active = list.FirstOrDefault(c => string.Equals(c.CircleId, selectedCircleId, StringComparison.Ordinal))
                ?? list[0];
            return new DesktopCircleSwitcherModel(
                Visible: FlxWave3031Wire.ShouldShowCircleSwitcher(list),
                SelectedCircleId: active.CircleId,
                ActiveSubnetCidr: active.SubnetCidr,
                ActiveDnsSuffix: active.DnsSuffix,
                ActiveVpnShareMode: FlxWave3031Wire.ToWire(active.VpnShareMode),
                ShowAdvancedCreateCircle: showAdvancedCreateCircle,
                Circles: list
            );
        }

        public static IReadOnlyList<DesktopOutboundGroupRowModel> BuildOutboundGroupRows(
            IReadOnlyList<OutboundGroupRecord> groups
        )
        {
            return groups.Select(g => new DesktopOutboundGroupRowModel(
                GroupId: g.GroupId,
                Name: g.Name,
                PoolSize: g.NodeIds.Count,
                StrategyWire: FlxWave3031Wire.ToWire(g.Strategy),
                OutagePolicyWire: FlxWave3031Wire.ToWire(g.OutagePolicy),
                Enabled: g.Enabled,
                IsStrictHold: g.IsStrictHold,
                HasBareTrashIcon: false,
                OverflowActions: new[]
                {
                    new DesktopRowAction("toggle_strict_hold", g.IsStrictHold ? "Switch to Fallback Default" : "Enable StrictHold", false),
                    new DesktopRowAction("toggle_group", g.Enabled ? "Disable Group" : "Enable Group", false),
                    new DesktopRowAction("delete_group", "Remove Group", true)
                }
            )).ToList();
        }

        public static DesktopFeedbackPanelModel BuildFeedbackPanel(
            string locale,
            bool expanded,
            FeedbackPreviewRecord? preview,
            bool userConsented
        )
        {
            bool zh = !string.IsNullOrEmpty(locale) && locale.StartsWith("zh", StringComparison.OrdinalIgnoreCase);
            bool verified = preview != null && preview.Redaction.Verified;
            return new DesktopFeedbackPanelModel(
                Title: zh ? "主权脱敏反馈" : "Sovereign Feedback",
                Subtitle: zh
                    ? "零静默上报：强制本地脱敏预览并经显式确认后方可提交。"
                    : "Zero silent reporting. Mandatory local redaction preview and explicit confirmation.",
                Expanded: expanded,
                HasVerifiedPreview: verified,
                UserConsented: userConsented,
                SubmitEnabled: verified && userConsented,
                SchemaVersion: FlxWave3031Wire.FeedbackSchemaVersion,
                Routes: new[]
                {
                    FlxWave3031Wire.ToWire(FeedbackChannel.AnonymousRelay),
                    FlxWave3031Wire.ToWire(FeedbackChannel.GithubUrl),
                    FlxWave3031Wire.ToWire(FeedbackChannel.Mailto)
                }
            );
        }

        public static string FormatVpnShareLabel(VpnShareMode mode, string locale)
        {
            bool zh = !string.IsNullOrEmpty(locale) && locale.StartsWith("zh", StringComparison.OrdinalIgnoreCase);
            return mode switch
            {
                VpnShareMode.ExitOnly => zh ? "仅共享出口（不暴露订阅）" : "Exit Only (No Secrets)",
                VpnShareMode.FullSubSync => zh ? "完整订阅同步" : "Full Subscription Sync",
                _ => zh ? "已关闭（默认隔离）" : "Disabled (Isolated)"
            };
        }
    }
}
