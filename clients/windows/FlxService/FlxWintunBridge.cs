// SPDX-License-Identifier: Apache-2.0

using System;
using System.Runtime.InteropServices;

namespace Flx.Windows.Service
{
    /// <summary>
    /// Complete WinTUN (`wintun.dll`) P/Invoke bridge for transparent L3 packet takeover
    /// on Windows 10/11 (x64 & ARM64). All handles remain lossless pointer-sized `IntPtr`.
    /// </summary>
    public static class FlxWintunBridge
    {
        private const string WintunDll = "wintun.dll";
        public const uint DefaultRingCapacityBytes = 0x400000; // 4 MiB
        public const string DefaultAdapterName = "flx0";
        public const string DefaultTunnelType = "flx";
        public const string FakeIpCidr = "198.18.0.0/15";
        public const string MeshCgnatCidr = "100.64.0.0/10";
        public const string MagicDnsServer = "100.100.100.100";

        public static readonly string[] AntiSelfLockoutCidrs =
        {
            "127.0.0.0/8",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "192.168.0.0/16",
            "169.254.0.0/16"
        };

        [StructLayout(LayoutKind.Sequential)]
        public struct NetLuid
        {
            public ulong Value;
        }

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall, CharSet = CharSet.Unicode)]
        public static extern IntPtr WintunOpenAdapter(string name);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern void WintunGetAdapterLUID(IntPtr adapter, out NetLuid luid);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern uint WintunGetRunningDriverVersion();

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern IntPtr WintunGetReadWaitEvent(IntPtr session);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern IntPtr WintunReceivePacket(IntPtr session, out uint packetSize);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern void WintunReleaseReceivePacket(IntPtr session, IntPtr packet);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern IntPtr WintunAllocateSendPacket(IntPtr session, uint packetSize);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern void WintunSendPacket(IntPtr session, IntPtr packet);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        [return: MarshalAs(UnmanagedType.Bool)]
        public static extern bool WintunDeleteDriver();

        /// <summary>
        /// Builds the transparent takeover JSON descriptor passed to `flx_tunnel_start_with_fd`.
        /// </summary>
        public static string BuildTakeoverConfigJson(string routingMode, int mtu = 1400)
        {
            string safeMode = string.Equals(routingMode, "global", StringComparison.OrdinalIgnoreCase)
                ? "global"
                : "rule";
            int safeMtu = mtu >= 1280 && mtu <= 9000 ? mtu : 1400;
            return "{\"adapter\":\"" + DefaultAdapterName
                + "\",\"driver\":\"wintun\",\"mode\":\"" + safeMode
                + "\",\"mtu\":" + safeMtu
                + ",\"fake_ip_cidr\":\"" + FakeIpCidr
                + "\",\"mesh_cidr\":\"" + MeshCgnatCidr
                + "\",\"magic_dns\":\"" + MagicDnsServer + "\"}";
        }
    }

    /// <summary>
    /// RAII wrapper managing an opened WinTUN adapter & session handle pair without handle truncation.
    /// </summary>
    public sealed class FlxWintunTakeoverSession : IDisposable
    {
        public IntPtr AdapterHandle { get; private set; }
        public IntPtr SessionHandle { get; private set; }
        public FlxWintunBridge.NetLuid AdapterLuid { get; private set; }

        public bool IsActive => AdapterHandle != IntPtr.Zero && SessionHandle != IntPtr.Zero;

        public bool Start(string adapterName, Guid adapterGuid, uint ringCapacity = FlxWintunBridge.DefaultRingCapacityBytes)
        {
            Stop();
            Guid guid = adapterGuid;
            IntPtr adapter = FlxWintunBridge.WintunOpenAdapter(adapterName);
            if (adapter == IntPtr.Zero)
            {
                adapter = FlxCoreNative.WintunCreateAdapter(adapterName, FlxWintunBridge.DefaultTunnelType, ref guid);
            }
            if (adapter == IntPtr.Zero)
            {
                return false;
            }
            IntPtr session = FlxCoreNative.WintunStartSession(adapter, ringCapacity);
            if (session == IntPtr.Zero)
            {
                FlxCoreNative.WintunCloseAdapter(adapter);
                return false;
            }
            FlxWintunBridge.WintunGetAdapterLUID(adapter, out FlxWintunBridge.NetLuid luid);
            AdapterHandle = adapter;
            SessionHandle = session;
            AdapterLuid = luid;
            return true;
        }

        public void Stop()
        {
            if (SessionHandle != IntPtr.Zero)
            {
                FlxCoreNative.WintunEndSession(SessionHandle);
                SessionHandle = IntPtr.Zero;
            }
            if (AdapterHandle != IntPtr.Zero)
            {
                FlxCoreNative.WintunCloseAdapter(AdapterHandle);
                AdapterHandle = IntPtr.Zero;
            }
        }

        public void Dispose()
        {
            Stop();
        }
    }
}
