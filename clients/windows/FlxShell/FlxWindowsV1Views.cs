// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;

namespace Flx.Windows.Shell
{
    public sealed record FlxPairTabSpec(string Id, string Label, bool HasIcon, bool Selected);
    public sealed record FlxPairShareField(string Id, int Order, string Label, string Value, bool InlineCopy);
    public sealed record FlxHelpCategorySpec(string Id, string Title, string Hint, string? CtaLabel = null, string? CtaAction = null);
    public sealed record FlxQrModeSpec(string Id, string Label, bool Selected);
    public sealed record FlxLanguageOptionSpec(string Code, string Label, bool Selected, bool IsRtl);

    public sealed record FlxHomeViewModel(
        string SceneMode,
        string HomeView,
        string Scene0Title,
        string Scene0ProxyTitle,
        string Scene0ProxyCta,
        string Scene0MeshTitle,
        string Scene0MeshPrimaryCta,
        string Scene0MeshSecondaryCta,
        string Scene0BottomCaption,
        bool DegradedTunVisible,
        string DegradedTunMessage,
        string DegradedFallbackCta,
        string DegradedAuthorizeCta,
        string HeroTitle,
        string HeroSubtitle,
        IReadOnlyList<FlxHomeSummaryCell> SummaryCells
    );

    public sealed record FlxPairModalViewModel(
        string Title,
        IReadOnlyList<FlxPairTabSpec> Tabs,
        string TargetLanId,
        string TargetLanLabel,
        IReadOnlyList<FlxPairShareField> ShareFields,
        string NearbyTitle,
        IReadOnlyList<FlxNearbyDeviceRecord> NearbyDevices,
        string SasLabel,
        string SasCode,
        string SasState,
        string HelpTitle,
        IReadOnlyList<FlxHelpCategorySpec> HelpCategories
    );

    public sealed record FlxQrScannerViewModel(
        string Title,
        IReadOnlyList<FlxQrModeSpec> Modes,
        string SwitchCameraLabel,
        string ChooseImageLabel,
        bool DualAutoRecognize
    );

    public sealed record FlxSettingsViewModel(
        string BackLabel,
        string ActiveTab,
        IReadOnlyList<(string Id, string Label, bool Selected)> Tabs,
        FlxGeneralDesktopPrefs GeneralPrefs,
        IReadOnlyList<FlxLanguageOptionSpec> LanguageOptions,
        bool ShowLanguageSpinner,
        bool IsRtl,
        FlxOpenAccessDesktopState OpenAccess,
        IReadOnlyList<FlxWindowsPermissionItem> Permissions,
        int AuditCount,
        FlxAdvancedDesktopPrefs AdvancedPrefs,
        string AboutPrivacyStatement
    );

    /// <summary>
    /// Declarative localized view-model builders for ALL V1 Windows screens & modals
    /// (Home Scene 0/1/2/5, Proxy/Rules/RuleDB, Mesh/DeviceEdit, mgo Pair, Desktop QR, Settings, Feedback).
    /// </summary>
    public static class FlxWindowsV1Views
    {
        private static readonly Dictionary<string, string> NativeLangLabels = new(StringComparer.Ordinal)
        {
            ["zh-CN"] = "简体中文", ["zh-TW"] = "繁體中文", ["en"] = "English", ["ja"] = "日本語",
            ["ko"] = "한국어", ["fr"] = "Français", ["de"] = "Deutsch", ["es"] = "Español",
            ["pt"] = "Português", ["it"] = "Italiano", ["nl"] = "Nederlands", ["ru"] = "Русский",
            ["uk"] = "Українська", ["pl"] = "Polski", ["tr"] = "Türkçe", ["ar"] = "العربية",
            ["fa"] = "فارسی", ["he"] = "עברית", ["hi"] = "हिन्दी", ["th"] = "ไทย",
            ["vi"] = "Tiếng Việt", ["id"] = "Bahasa Indonesia", ["ms"] = "Bahasa Melayu",
            ["sv"] = "Svenska", ["da"] = "Dansk", ["nb"] = "Norsk", ["fi"] = "Suomi",
            ["cs"] = "Čeština", ["el"] = "Ελληνικά"
        };

        private static string FormatSpeed(long bps)
        {
            if (bps >= 1024 * 1024) return $"{bps / (1024.0 * 1024.0):F1} MB/s";
            if (bps >= 1024) return $"{bps / 1024} KB/s";
            return $"{bps} B/s";
        }

        public static FlxHomeViewModel BuildHomeViewModel(FlxV1DesktopState state)
        {
            OutboundNodeRecord? activeNode = state.Nodes.FirstOrDefault(n => n.Name == state.SelectedOutbound) ?? state.Nodes.FirstOrDefault();
            var cells = FlxWindowsV1SummaryBuilder.BuildFourColumnSummary(
                state.ProxyEnabled,
                state.RoutingMode,
                state.SelectedOutbound,
                activeNode,
                state.Nodes.Count,
                state.ActiveRuleGroup().Rules.Count,
                state.NodeStrategy,
                state.ActiveLocale
            );
            string heroSub = state.ProxyEnabled
                ? $"↓ {FormatSpeed(state.DownBps)} · ↑ {FormatSpeed(state.UpBps)}"
                : state.T("当前不经过 flx 代理，全部流量直接连接", "Direct connection without flx proxy");

            return new FlxHomeViewModel(
                SceneMode: state.SceneMode,
                HomeView: state.HomeView,
                Scene0Title: state.T("开始使用 flx", "Get started with flx"),
                Scene0ProxyTitle: state.T("代理上网", "Proxy Internet"),
                Scene0ProxyCta: state.T("添加订阅或节点", "Add Subscription or Node"),
                Scene0MeshTitle: state.T("设备组网", "Device Mesh"),
                Scene0MeshPrimaryCta: state.T("添加设备", "Add Device"),
                Scene0MeshSecondaryCta: state.T("分享链接", "Share Link"),
                Scene0BottomCaption: state.T("完成任意一项配置后，首页将自动切换为实时网络总览", "Once configured, Home automatically switches to live network overview"),
                DegradedTunVisible: state.DegradedTun,
                DegradedTunMessage: state.T("虚拟网卡需要 Wintun 驱动与防火墙权限", "Virtual NIC requires Wintun driver & Windows Firewall permission"),
                DegradedFallbackCta: state.T("暂用系统代理", "Use System Proxy"),
                DegradedAuthorizeCta: state.T("一键授权", "Authorize"),
                HeroTitle: state.ProxyEnabled ? state.T("代理已开启", "Proxy Enabled") : state.T("代理已关闭", "Proxy Off"),
                HeroSubtitle: heroSub,
                SummaryCells: cells
            );
        }

        public static FlxPairModalViewModel BuildPairModalModel(FlxV1DesktopState state)
        {
            var lan = state.GetEffectiveTargetLan();
            var ps = state.PairSession;
            return new FlxPairModalViewModel(
                Title: state.T("添加设备", "Add Device"),
                Tabs: new[]
                {
                    new FlxPairTabSpec("connect", state.T("添加设备", "Add Device"), HasIcon: false, Selected: ps.ActiveTab == "connect"),
                    new FlxPairTabSpec("share", state.T("分享链接", "Share Link"), HasIcon: false, Selected: ps.ActiveTab == "share")
                },
                TargetLanId: lan.Id,
                TargetLanLabel: $"{lan.Name} {lan.Cidr}",
                ShareFields: new[]
                {
                    new FlxPairShareField("pair_link", 1, state.T("配对链接", "Pairing Link"), ps.PairLink, InlineCopy: true),
                    new FlxPairShareField("short_code", 2, state.T("配对短码", "Short Code"), ps.ShortCode, InlineCopy: true)
                },
                NearbyTitle: state.T("附近的设备", "Nearby Devices"),
                NearbyDevices: state.NearbyDevices,
                SasLabel: state.T("6 位安全核对码", "6-Digit Security Code"),
                SasCode: ps.SasCode,
                SasState: ps.SasState,
                HelpTitle: state.T("连接帮助", "Connection Help"),
                HelpCategories: new[]
                {
                    new FlxHelpCategorySpec("desktop", state.T("电脑与笔记本", "Desktop & Laptop"), state.T("打开 flx 粘贴配对链接或输入配对短码", "Paste pairing link or short code in flx")),
                    new FlxHelpCategorySpec("mobile", state.T("手机与平板", "Phone & Tablet"), state.T("使用 flx 扫一扫直接连接", "Use flx QR scanner to connect")),
                    new FlxHelpCategorySpec("server", state.T("无界面 Linux 服务器", "Headless Linux Server"), $"flxctl mesh join {ps.ShortCode}"),
                    new FlxHelpCategorySpec("router", state.T("路由器 / OpenWrt", "Router / OpenWrt"), state.T("OpenWrt · 可开启子网路由免装直访内网", "OpenWrt · Subnet routing for agentless LAN access")),
                    new FlxHelpCategorySpec(
                        "subnet",
                        state.T("无客户端内网设备（NAS / 打印机）", "Agentless LAN Devices (NAS / Printer)"),
                        state.T("在同局域网的一台设备上开启共享所在物理内网即可免装直访", "Enable Share Local Subnet on any peer in that LAN"),
                        CtaLabel: state.T("去开启本机共享", "Enable Local Sharing"),
                        CtaAction: "open_self_subnet_edit"
                    )
                }
            );
        }

        public static FlxQrScannerViewModel BuildQrScannerModel(FlxV1DesktopState state, string activeMode = "camera") => new(
            Title: state.T("扫一扫", "Scan QR Code"),
            Modes: new[]
            {
                new FlxQrModeSpec("camera", state.T("摄像头扫码", "Camera Scan"), activeMode == "camera"),
                new FlxQrModeSpec("screen", state.T("框选屏幕二维码", "Scan Screen Region"), activeMode == "screen")
            },
            SwitchCameraLabel: state.T("切换镜头", "Switch Camera"),
            ChooseImageLabel: state.T("选择图片", "Choose Image"),
            DualAutoRecognize: true
        );

        public static FlxSettingsViewModel BuildSettingsViewModel(FlxV1DesktopState state)
        {
            var tabs = new (string Id, string Label, bool Selected)[]
            {
                ("general", state.T("通用", "General"), state.SettingsTab == "general"),
                ("open_access", state.T("开放接入", "Open Access"), state.SettingsTab == "open_access"),
                ("permissions", state.T("系统权限", "Permissions"), state.SettingsTab == "permissions"),
                ("logs", state.T("操作日志", "Activity Log"), state.SettingsTab == "logs"),
                ("advanced", state.T("高级", "Advanced"), state.SettingsTab == "advanced"),
                ("about", state.T("关于", "About"), state.SettingsTab == "about")
            };
            var langOpts = new List<FlxLanguageOptionSpec>(FlxDynamicI18n.StandardCodes.Count);
            foreach (string code in FlxDynamicI18n.StandardCodes)
            {
                string label = code == "system"
                    ? state.T("系统", "System")
                    : (NativeLangLabels.TryGetValue(code, out string? native) ? native : code);
                bool rtl = code is "ar" or "fa" or "he";
                langOpts.Add(new FlxLanguageOptionSpec(code, label, code == state.LocalePreference, rtl));
            }
            return new FlxSettingsViewModel(
                BackLabel: state.T("返回", "Back"),
                ActiveTab: state.SettingsTab,
                Tabs: tabs,
                GeneralPrefs: state.GeneralPrefs,
                LanguageOptions: langOpts,
                ShowLanguageSpinner: FlxDynamicI18n.IsLoadingLanguagePack,
                IsRtl: state.IsRtl,
                OpenAccess: state.OpenAccess,
                Permissions: FlxWindowsPermissionItem.Defaults,
                AuditCount: state.AuditLog.Count,
                AdvancedPrefs: state.AdvancedPrefs,
                AboutPrivacyStatement: state.T(
                    "订阅地址、节点凭据、组网私钥与 AI API Key 均加密保存在本机系统钥匙串，不经过任何云端账号同步。",
                    "Subscriptions, credentials, mesh private keys, and AI API keys stay encrypted locally with zero cloud sync."
                )
            );
        }
    }
}
