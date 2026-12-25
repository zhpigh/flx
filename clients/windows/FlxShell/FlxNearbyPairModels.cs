// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Text.RegularExpressions;

namespace Flx.Windows.Shell
{
    public enum FlxPairModalTab { Join, Share }

    public enum FlxPairInputKind { None, Link, ShortCode, Cidr, LanIp, Raw }

    public sealed record FlxPairInputMatch(FlxPairInputKind Kind, string BadgeZh, string BadgeEn);

    public sealed record FlxNearbyDevice(
        string NodeId,
        string DisplayName,
        string OsKind,
        string PubkeyHex,
        string PubkeyFingerprint,
        string LanIp,
        int Port,
        bool Trusted,
        string Source,
        string SasCode
    );

    public sealed record FlxPairHelpCategory(
        string Id,
        string TitleZh,
        string TitleEn,
        string DescZh,
        string DescEn,
        IReadOnlyList<string> StepsZh,
        IReadOnlyList<string> StepsEn,
        string? CliCommand = null,
        string? DockerCommand = null
    );

    public sealed record FlxPairModalSpec(
        FlxPairModalTab DefaultTabOnAddTrigger,
        bool SegmentTabsHaveIcons,
        string Tab1TitleZh,
        string Tab2TitleZh,
        string ShareFirstFieldLabelZh,
        string ShareSecondFieldLabelZh,
        int NearbyListMaxHeightPx,
        bool ToastHasLogo,
        int ToastSingleLineRadiusPx,
        int ToastMultiLineRadiusPx
    );

    public sealed record FlxEmptyStateSpec(
        string Scene0TitleZh,
        string Scene0SubtitleZh,
        string ProxyEmptyTitleZh,
        string ProxyEmptySubtitleZh,
        string ProxyPrimaryCtaZh,
        string MeshEmptyTitleZh,
        string MeshEmptySubtitleZh,
        string MeshPrimaryCtaZh,
        string MeshSecondaryCtaZh
    );

    public static class FlxNearbyPairContract
    {
        private static readonly Regex ShortCodeRe = new(@"^FLX-[A-Z0-9]{4}-[A-Z0-9]{4}$", RegexOptions.IgnoreCase | RegexOptions.Compiled);
        private static readonly Regex CidrRe = new(@"^\d{1,3}(\.\d{1,3}){3}/\d{1,2}$", RegexOptions.Compiled);
        private static readonly Regex LanIpRe = new(@"^\d{1,3}(\.\d{1,3}){3}(:\d+)?$", RegexOptions.Compiled);

        public const string ChevronCollapsed = "\u203A";
        public const string ChevronExpanded = "\u2304";

        public static string ChevronGlyph(bool expanded, bool isRtl = false) =>
            expanded ? ChevronExpanded : (isRtl ? "\u2039" : ChevronCollapsed);

        public static FlxPairModalSpec DesktopModalSpec { get; } = new(
            DefaultTabOnAddTrigger: FlxPairModalTab.Join,
            SegmentTabsHaveIcons: false,
            Tab1TitleZh: "添加设备",
            Tab2TitleZh: "分享链接",
            ShareFirstFieldLabelZh: "配对链接",
            ShareSecondFieldLabelZh: "配对短码",
            NearbyListMaxHeightPx: 152,
            ToastHasLogo: false,
            ToastSingleLineRadiusPx: 999,
            ToastMultiLineRadiusPx: 14
        );

        public static FlxEmptyStateSpec EmptyStateSpec { get; } = new(
            Scene0TitleZh: "开始使用 flx",
            Scene0SubtitleZh: "导入订阅开启加密代理，或将你的所有设备连成专属私密网络",
            ProxyEmptyTitleZh: "尚未添加订阅或节点",
            ProxyEmptySubtitleZh: "导入订阅链接或单个节点，按规则加密访问互联网",
            ProxyPrimaryCtaZh: "+ 添加订阅或节点",
            MeshEmptyTitleZh: "连接你的所有设备",
            MeshEmptySubtitleZh: "将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连",
            MeshPrimaryCtaZh: "+ 添加设备",
            MeshSecondaryCtaZh: "\u2191 分享链接"
        );

        public static FlxPairInputMatch DetectPairInput(string? raw)
        {
            string s = (raw ?? string.Empty).Trim();
            if (s.Length == 0) return new FlxPairInputMatch(FlxPairInputKind.None, string.Empty, string.Empty);
            if (s.StartsWith("flx://", StringComparison.OrdinalIgnoreCase) || s.Contains("flx://pair", StringComparison.OrdinalIgnoreCase))
                return new FlxPairInputMatch(FlxPairInputKind.Link, "flx 配对链接", "flx Pair Link");
            if (ShortCodeRe.IsMatch(s))
                return new FlxPairInputMatch(FlxPairInputKind.ShortCode, "配对短码", "Pair Short Code");
            if (CidrRe.IsMatch(s))
                return new FlxPairInputMatch(FlxPairInputKind.Cidr, "局域网子网段", "LAN Subnet CIDR");
            if (LanIpRe.IsMatch(s))
                return new FlxPairInputMatch(FlxPairInputKind.LanIp, "局域网地址", "LAN Address");
            return new FlxPairInputMatch(FlxPairInputKind.Raw, "配对凭证", "Pair Token");
        }

        public static IReadOnlyList<FlxPairHelpCategory> BuildHelpCategories(string pairUri, string shortCode)
        {
            string token = string.IsNullOrWhiteSpace(shortCode) ? "FLX-A4F9-C2E1" : shortCode.Trim();
            string uri = string.IsNullOrWhiteSpace(pairUri) ? $"flx://pair?code={token}" : pairUri.Trim();
            return new[]
            {
                new FlxPairHelpCategory(
                    "desktop", "电脑", "Desktop", "macOS / Windows / Linux / 鸿蒙 PC", "macOS / Windows / Linux / HarmonyOS PC",
                    new[] { "在目标电脑打开 flx，点击「添加设备」。", "扫描二维码，或粘贴配对链接 / 配对短码。", "确认双方 6 位安全核对码一致后同意入网。" },
                    new[] { "Open flx on the computer and click Add Device.", "Scan QR or paste pair link / pair short code.", "Verify matching 6-digit SAS code on both screens." }),
                new FlxPairHelpCategory(
                    "mobile", "手机与平板", "Phone & Tablet", "iOS / Android / 鸿蒙", "iOS / Android / HarmonyOS",
                    new[] { "在手机端打开 flx，点击「+ 添加设备」并扫码。", "同一 Wi-Fi 下也可在底部「附近的设备」一键连接。" },
                    new[] { "Open flx mobile, tap + Add Device -> Scan.", "Or tap a device in Nearby Devices on the same Wi-Fi." }),
                new FlxPairHelpCategory(
                    "server", "Linux 服务器 / Docker", "Linux Server / Docker", "Linux 命令行 | Docker 自动带当前令牌", "Linux CLI | Docker with current LAN token",
                    new[] { "在服务器执行以下命令行或 Docker 命令即可接入当前局域网。" },
                    new[] { "Run the Linux CLI or Docker command below on your server." },
                    CliCommand: $"curl -fsSL https://get.flx.network/install.sh | sh && flx mesh join \"{uri}\"",
                    DockerCommand: $"docker run -d --name flx --restart unless-stopped --net=host --cap-add=NET_ADMIN ghcr.io/zhpigh/flx:latest mesh join \"{uri}\""),
                new FlxPairHelpCategory(
                    "lan_devices", "免装 flx 访问内网设备", "LAN Devices (No App)", "NAS / 打印机 / 摄像头 — 子网路由引导", "NAS / Printers / Cameras via subnet routing",
                    new[] { "在内网常在线主机上启用「共享本地子网」并填入内网网段（如 192.168.1.0/24）。", "其他组网设备即可直接访问 NAS、打印机或摄像头。" },
                    new[] { "Enable Share Local Subnet on an always-on host and advertise e.g. 192.168.1.0/24.", "All mesh peers can reach your NAS, printers, and cameras directly." }),
                new FlxPairHelpCategory(
                    "router", "路由器", "Router", "OpenWrt / 软路由网关一键命令与子网广播", "OpenWrt / soft-router gateway & subnet broadcast",
                    new[] { "SSH 登录路由器后运行以下命令，一键开启局域网子网广播。" },
                    new[] { "SSH into your router and run the command below to advertise your LAN subnet." },
                    CliCommand: $"opkg update && opkg install flx && flx mesh join \"{uri}\" --advertise-routes=192.168.1.0/24")
            };
        }
    }
}
