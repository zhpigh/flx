// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;

namespace Flx.Windows.Shell
{
    public sealed record FlxTrayMenuItem(string ActionId, string Label, bool IsChecked, bool IsSeparator = false);

    public sealed record FlxTrayCtaSpec(string Label, string ActionId, bool IsPrimary, bool OpensInMainWindow);

    public sealed record FlxTrayDeviceRow(string Id, string Name, string Ip, bool IsSelf, bool Enabled);

    public sealed record FlxTrayPopoverModel(
        string SceneMode,
        bool ProxyEmpty,
        string ProxyTitle,
        string ProxyEmptySubtitle,
        FlxTrayCtaSpec ProxyEmptyCta,
        bool ProxyEnabled,
        string RoutingMode,
        string ActiveRuleGroupName,
        IReadOnlyList<string> ExitDimensions,
        string SelectedOutbound,
        string TakeoverMode,
        bool MeshEmpty,
        string MeshTitle,
        string MeshEmptySubtitle,
        FlxTrayCtaSpec MeshEmptyCta,
        string ActiveLanLabel,
        IReadOnlyList<FlxTrayDeviceRow> Devices,
        string OpenMainWindowLabel,
        string QuitLabel,
        string ActiveThemeId
    );

    /// <summary>
    /// Windows System Tray (`Shell_NotifyIconW`) helper & full V1 Scene 0 / Active popover builder.
    /// Scene 0 unifies BOTH Proxy & Mesh CTAs to identical primary `+ 添加` opening full unclipped
    /// modals in the main window, with Mesh subtitle `尚未连接其他设备`.
    /// </summary>
    public sealed class FlxTrayIconHelper : IDisposable
    {
        public const uint WmTrayCallback = 0x0400 + 42;
        public const uint NimAdd = 0x00000000;
        public const uint NimModify = 0x00000001;
        public const uint NimDelete = 0x00000002;
        public const uint NifMessage = 0x00000001;
        public const uint NifTip = 0x00000004;

        private bool _registered;
        private IntPtr _windowHandle;

        public bool IsRegistered => _registered;

        public FlxTrayPopoverModel BuildPopoverModel(FlxV1DesktopState state)
        {
            var lan = state.GetEffectiveTargetLan();
            var devices = new List<FlxTrayDeviceRow>
            {
                new(
                    "self",
                    state.SelfDevice.DeviceName,
                    state.SelfDevice.LanIps.TryGetValue(lan.Id, out string? selfIp) ? selfIp : "100.64.1.1",
                    IsSelf: true,
                    Enabled: !state.SelfDevice.ShieldsUp
                )
            };
            foreach (MeshPeerDevice peer in state.Peers)
            {
                devices.Add(new FlxTrayDeviceRow(peer.PeerId, peer.DisplayName, peer.VirtualIp, IsSelf: false, Enabled: peer.LifecycleState == MeshDeviceLifecycleState.Connected));
            }

            return new FlxTrayPopoverModel(
                SceneMode: state.SceneMode,
                ProxyEmpty: !state.HasNodes,
                ProxyTitle: state.T("代理", "Proxy"),
                ProxyEmptySubtitle: state.T("尚未添加订阅或节点", "No subscriptions or nodes yet"),
                ProxyEmptyCta: new FlxTrayCtaSpec(state.T("添加", "Add"), "open_add_universal_modal", IsPrimary: true, OpensInMainWindow: true),
                ProxyEnabled: state.ProxyEnabled,
                RoutingMode: state.RoutingMode,
                ActiveRuleGroupName: state.ActiveRuleGroup().Name,
                ExitDimensions: new[] { state.T("节点", "Nodes"), state.T("订阅", "Subscriptions"), state.T("地区", "Region"), state.T("协议", "Protocol") },
                SelectedOutbound: state.SelectedOutbound,
                TakeoverMode: state.TakeoverMode,
                MeshEmpty: !state.HasPeers,
                MeshTitle: state.T("组网", "Mesh"),
                MeshEmptySubtitle: state.T("尚未连接其他设备", "No other devices connected"),
                MeshEmptyCta: new FlxTrayCtaSpec(state.T("添加", "Add"), "open_pair_device_connect", IsPrimary: true, OpensInMainWindow: true),
                ActiveLanLabel: $"{lan.Name} {lan.Cidr}",
                Devices: devices,
                OpenMainWindowLabel: state.T("打开主窗口", "Open Main Window"),
                QuitLabel: state.T("退出 flx", "Quit flx"),
                ActiveThemeId: state.ThemePreference
            );
        }

        public IReadOnlyList<FlxTrayMenuItem> BuildMenu(
            bool proxyEnabled,
            string routingMode,
            bool virtualNicEnabled,
            string activeExitLabel,
            bool hasNodes = true,
            bool hasPeers = true,
            string locale = "en"
        )
        {
            string T(string zh, string en) => FlxDynamicI18n.Translate(zh, en, locale);
            var items = new List<FlxTrayMenuItem>();
            if (!hasNodes)
            {
                items.Add(new FlxTrayMenuItem("open_add_universal", $"+ {T("添加", "Add")} ({T("代理", "Proxy")})", false));
            }
            else
            {
                items.Add(new FlxTrayMenuItem("toggle_proxy", proxyEnabled ? T("关闭代理", "Disconnect Proxy") : T("开启代理", "Enable Proxy"), proxyEnabled));
                items.Add(new FlxTrayMenuItem("sep_1", string.Empty, false, IsSeparator: true));
                items.Add(new FlxTrayMenuItem("mode_rule", $"{T("模式", "Mode")}: {T("规则", "Rule")}", routingMode == FlxRoutingModes.Rule));
                items.Add(new FlxTrayMenuItem("mode_global", $"{T("模式", "Mode")}: {T("全局", "Global")}", routingMode == FlxRoutingModes.Global));
                items.Add(new FlxTrayMenuItem("mode_direct", $"{T("模式", "Mode")}: {T("直连", "Direct")}", routingMode == FlxRoutingModes.Direct));
                items.Add(new FlxTrayMenuItem("sep_2", string.Empty, false, IsSeparator: true));
                items.Add(new FlxTrayMenuItem("takeover_sysproxy", $"{T("接管", "Takeover")}: {T("系统代理", "System Proxy")}", !virtualNicEnabled));
                items.Add(new FlxTrayMenuItem("takeover_tun", $"{T("接管", "Takeover")}: {T("虚拟网卡", "Virtual NIC (Wintun)")}", virtualNicEnabled));
                items.Add(new FlxTrayMenuItem("active_exit", $"{T("出口", "Exit")}: {activeExitLabel}", false));
                items.Add(new FlxTrayMenuItem("speedtest", T("全部测速", "Test All"), false));
                items.Add(new FlxTrayMenuItem("refresh_subs", T("刷新订阅", "Refresh Subscriptions"), false));
            }
            if (!hasPeers)
            {
                items.Add(new FlxTrayMenuItem("open_pair_connect", $"+ {T("添加", "Add")} ({T("尚未连接其他设备", "No other devices connected")})", false));
            }
            items.Add(new FlxTrayMenuItem("sep_3", string.Empty, false, IsSeparator: true));
            items.Add(new FlxTrayMenuItem("theme_cycle", FlxThemeTokens.GetThemeTooltip("system", locale), false));
            items.Add(new FlxTrayMenuItem("open_window", T("打开主窗口", "Open Main Window"), false));
            items.Add(new FlxTrayMenuItem("quit_app", T("退出 flx", "Quit flx"), false));
            return items;
        }

        public bool Attach(IntPtr hwnd, string tooltip = "flx")
        {
            _windowHandle = hwnd;
            if (!OperatingSystem.IsWindows() || hwnd == IntPtr.Zero)
            {
                _registered = false;
                return false;
            }
            var data = CreateNotifyData(hwnd, tooltip);
            _registered = Shell_NotifyIconW(NimAdd, ref data);
            return _registered;
        }

        public void UpdateTooltip(string tooltip)
        {
            if (!_registered || !OperatingSystem.IsWindows() || _windowHandle == IntPtr.Zero) return;
            var data = CreateNotifyData(_windowHandle, tooltip);
            Shell_NotifyIconW(NimModify, ref data);
        }

        public void Dispose()
        {
            if (_registered && OperatingSystem.IsWindows() && _windowHandle != IntPtr.Zero)
            {
                var data = CreateNotifyData(_windowHandle, "flx");
                Shell_NotifyIconW(NimDelete, ref data);
            }
            _registered = false;
            _windowHandle = IntPtr.Zero;
        }

        private static NotifyIconDataW CreateNotifyData(IntPtr hwnd, string tip) => new()
        {
            cbSize = (uint)Marshal.SizeOf<NotifyIconDataW>(),
            hWnd = hwnd,
            uID = 1,
            uFlags = NifMessage | NifTip,
            uCallbackMessage = WmTrayCallback,
            szTip = tip.Length > 120 ? tip[..120] : tip
        };

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct NotifyIconDataW
        {
            public uint cbSize;
            public IntPtr hWnd;
            public uint uID;
            public uint uFlags;
            public uint uCallbackMessage;
            public IntPtr hIcon;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
            public string szTip;
        }

        [DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool Shell_NotifyIconW(uint dwMessage, ref NotifyIconDataW lpData);
    }
}
