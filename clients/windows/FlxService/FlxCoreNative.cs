// SPDX-License-Identifier: Apache-2.0

using System;
using System.Runtime.InteropServices;

namespace Flx.Windows.Service
{
    /// <summary>
    /// Native `flx_json_buffer_t` layout matching `packaging/ffi/flx_core.h`.
    /// </summary>
    [StructLayout(LayoutKind.Sequential)]
    public struct FlxJsonBuffer
    {
        public IntPtr Data;
        public UIntPtr Len;
        public int StatusCode;
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    public delegate int FlxTunnelProtectCallback(int socketFd, IntPtr userData);

    /// <summary>
    /// Direct C-ABI P/Invoke contract mirroring 100% of `packaging/ffi/flx_core.h`
    /// plus Wintun kernel-mode adapter lifecycle entry points (`wintun.dll`).
    /// </summary>
    public static class FlxCoreNative
    {
        private const string FlxCoreDll = "flx_core.dll";
        private const string WintunDll = "wintun.dll";

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern uint flx_abi_version();

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern IntPtr flx_engine_create(
            [MarshalAs(UnmanagedType.LPUTF8Str)] string configJson
        );

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern void flx_engine_destroy(IntPtr engine);

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern int flx_tunnel_set_protect_callback(
            IntPtr engine,
            FlxTunnelProtectCallback? cb,
            IntPtr userData
        );

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern int flx_tunnel_start_with_fd(
            IntPtr engine,
            IntPtr tunHandle,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string configJson
        );

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern int flx_tunnel_stop(IntPtr engine);

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern FlxJsonBuffer flx_engine_handle_rpc(
            IntPtr engine,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string rpcRequestJson
        );

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern IntPtr flx_ffi_l1_summary_json();

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern void flx_string_free(IntPtr ptr);

        [DllImport(FlxCoreDll, CallingConvention = CallingConvention.Cdecl)]
        public static extern void flx_json_buffer_free(FlxJsonBuffer buf);

        // Wintun driver API (installed once during MSIX/Inno setup; zero daily UAC).
        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall, CharSet = CharSet.Unicode)]
        public static extern IntPtr WintunCreateAdapter(string name, string tunnelType, ref Guid requestedGuid);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern IntPtr WintunStartSession(IntPtr adapter, uint capacity);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern void WintunEndSession(IntPtr session);

        [DllImport(WintunDll, CallingConvention = CallingConvention.StdCall)]
        public static extern void WintunCloseAdapter(IntPtr adapter);

        /// <summary>Executes a Dual-Layer JSON-RPC call and frees the returned C buffer safely.</summary>
        public static string InvokeRpc(IntPtr engine, string requestJson)
        {
            FlxJsonBuffer buf = flx_engine_handle_rpc(engine, requestJson);
            try
            {
                return buf.Data != IntPtr.Zero
                    ? (Marshal.PtrToStringUTF8(buf.Data) ?? "{}")
                    : "{}";
            }
            finally
            {
                flx_json_buffer_free(buf);
            }
        }
        /// <summary>Returns the read-only L1 transport capability JSON summary.</summary>
        public static string GetL1SummaryJson()
        {
            IntPtr ptr = flx_ffi_l1_summary_json();
            try
            {
                return ptr != IntPtr.Zero
                    ? (Marshal.PtrToStringUTF8(ptr) ?? "{}")
                    : "{}";
            }
            finally
            {
                flx_string_free(ptr);
            }
        }
    }
}
