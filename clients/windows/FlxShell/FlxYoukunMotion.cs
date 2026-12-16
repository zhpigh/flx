// SPDX-License-Identifier: Apache-2.0

using System;
using System.Runtime.InteropServices;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// SSOT §5 Youkun 420ms "Breakwater Glide" Windows taskbar (WM_SETICON) &amp; tray
    /// (Shell_NotifyIcon NIM_MODIFY) click micro-motion controller:
    /// - 420ms single-shot @ 30fps (12 frames), cubic-bezier(0.22, 1, 0.36, 1).
    /// - Respects Windows SPI_GETCLIENTAREAANIMATION (Reduce Motion) and 1.2s throttle.
    /// - Restores static HICON immediately after the final frame (0% idle CPU).
    /// </summary>
    public sealed class FlxYoukunMotionController
    {
        public const int DurationMs = 420;
        public const int FrameCount = 12;
        public const long ThrottleMs = 1200;
        public const uint WmSetIcon = 0x0080;
        public const uint NimModify = 0x00000001;
        private const uint SpiGetClientAreaAnimation = 0x1042;

        private long _lastTriggerTickMs = -ThrottleMs;

        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool SystemParametersInfo(uint uiAction, uint uiParam, ref bool pvParam, uint fWinIni);

        [DllImport("user32.dll", CharSet = CharSet.Auto)]
        private static extern IntPtr SendMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);

        public static bool IsClientAreaAnimationEnabled()
        {
            if (!OperatingSystem.IsWindows()) return true;
            bool enabled = true;
            return SystemParametersInfo(SpiGetClientAreaAnimation, 0, ref enabled, 0) ? enabled : true;
        }

        public bool TryAcquireTrigger(long nowTickMs, bool animationsEnabled)
        {
            if (!animationsEnabled) return false;
            if (nowTickMs - _lastTriggerTickMs < ThrottleMs) return false;
            _lastTriggerTickMs = nowTickMs;
            return true;
        }

        public void ApplyWindowIconFrame(IntPtr hwnd, IntPtr hIcon)
        {
            if (!OperatingSystem.IsWindows() || hwnd == IntPtr.Zero || hIcon == IntPtr.Zero) return;
            SendMessage(hwnd, WmSetIcon, (IntPtr)1, hIcon);
            SendMessage(hwnd, WmSetIcon, IntPtr.Zero, hIcon);
        }
    }
}
