// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace Flx.Windows.Shell
{
    public sealed record FlxTrayMenuItem(string ActionId, string Label, bool IsChecked, bool IsSeparator = false);

    /// <summary>
    /// Windows System Tray (`Shell_NotifyIconW`) helper & V1 quick-control menu builder.
    /// Exposes proxy toggle, `Rule | Global` mode, `System Proxy | Virtual NIC` takeover,
    /// quick node switch, Open flx, and Exit — with zero V2 live-conns/AI clutter.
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

        public IReadOnlyList<FlxTrayMenuItem> BuildMenu(bool proxyEnabled, string routingMode, bool virtualNicEnabled, string activeExitLabel)
        {
            return new[]
            {
                new FlxTrayMenuItem("toggle_proxy", proxyEnabled ? "Disconnect Proxy" : "Enable Proxy", proxyEnabled),
                new FlxTrayMenuItem("sep_1", string.Empty, false, IsSeparator: true),
                new FlxTrayMenuItem("mode_rule", "Mode: Rule", routingMode == FlxRoutingModes.Rule),
                new FlxTrayMenuItem("mode_global", "Mode: Global", routingMode == FlxRoutingModes.Global),
                new FlxTrayMenuItem("sep_2", string.Empty, false, IsSeparator: true),
                new FlxTrayMenuItem("takeover_sysproxy", "Takeover: System Proxy", !virtualNicEnabled),
                new FlxTrayMenuItem("takeover_tun", "Takeover: Virtual NIC (Wintun)", virtualNicEnabled),
                new FlxTrayMenuItem("active_exit", $"Exit: {activeExitLabel}", false),
                new FlxTrayMenuItem("sep_3", string.Empty, false, IsSeparator: true),
                new FlxTrayMenuItem("open_window", "Open flx", false),
                new FlxTrayMenuItem("quit_app", "Quit flx", false)
            };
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
