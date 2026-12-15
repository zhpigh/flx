// SPDX-License-Identifier: Apache-2.0

using System;
using System.IO;
using System.IO.Pipes;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace Flx.Windows.Service
{
    /// <summary>
    /// Privileged Windows Service (`FlxDaemon`) registered once during installation.
    /// Hosts Wintun and exposes a strictly ACL-protected Named Pipe (`\\.\pipe\flx-daemon`)
    /// accessible ONLY to `LocalSystem` and the authorized interactive desktop user SID,
    /// eliminating daily UAC prompts while preventing cross-user privilege escalation.
    /// </summary>
    public sealed class FlxWindowsService : IDisposable
    {
        public const string PipeName = "flx-daemon";
        public const string FullPipePath = @"\\.\pipe\flx-daemon";
        public const string DefaultUdsRelativePath = @"flx\flx.sock";
        public const string FakeIpGateway = "198.18.0.1";
        public const string FakeIpDns = "198.18.0.2";
        public const int DefaultMtu = 1400;
        private static readonly Guid WintunAdapterGuid = new("7C3B1F22-5A44-4E19-9D5B-8B7C2D9F1088");
        private const uint WintunRingCapacity = 0x400000; // 4 MiB ring buffer

        private readonly SecurityIdentifier _ownerUserSid;
        private readonly CancellationTokenSource _cts = new();
        private IntPtr _engineHandle = IntPtr.Zero;
        private IntPtr _wintunAdapter = IntPtr.Zero;
        private IntPtr _wintunSession = IntPtr.Zero;

        public FlxWindowsService(SecurityIdentifier ownerUserSid)
        {
            _ownerUserSid = ownerUserSid ?? throw new ArgumentNullException(nameof(ownerUserSid));
        }

        /// <summary>
        /// Builds a strict DACL granting FullControl ONLY to LocalSystem and the interactive user SID.
        /// Explicitly protects against inherited permissions (zero Everyone / Authenticated Users).
        /// </summary>
        public PipeSecurity CreateStrictPipeSecurity()
        {
            var security = new PipeSecurity();
            security.SetAccessRuleProtection(isProtected: true, preserveInheritance: false);

            var systemSid = new SecurityIdentifier(WellKnownSidType.LocalSystemSid, null);
            security.AddAccessRule(new PipeAccessRule(
                systemSid,
                PipeAccessRights.FullControl,
                AccessControlType.Allow
            ));
            security.AddAccessRule(new PipeAccessRule(
                _ownerUserSid,
                PipeAccessRights.ReadWrite,
                AccessControlType.Allow
            ));
            return security;
        }

        public void Start(string configJson)
        {
            _engineHandle = FlxCoreNative.flx_engine_create(configJson);
            if (_engineHandle == IntPtr.Zero)
            {
                throw new InvalidOperationException("flx_engine_create failed");
            }

            Guid guid = WintunAdapterGuid;
            _wintunAdapter = FlxCoreNative.WintunCreateAdapter("flx0", "flx", ref guid);
            if (_wintunAdapter != IntPtr.Zero)
            {
                _wintunSession = FlxCoreNative.WintunStartSession(_wintunAdapter, WintunRingCapacity);
                if (_wintunSession != IntPtr.Zero)
                {
                    // Pass full pointer-sized WINTUN_SESSION_HANDLE via flx_tun_handle_t (intptr_t) without truncation.
                    FlxCoreNative.flx_tunnel_start_with_fd(_engineHandle, _wintunSession, configJson);
                }
            }

            _ = Task.Run(() => AcceptLoopAsync(_cts.Token));
        }

        private async Task AcceptLoopAsync(CancellationToken ct)
        {
            PipeSecurity security = CreateStrictPipeSecurity();
            while (!ct.IsCancellationRequested)
            {
                using var server = NamedPipeServerStreamAcl.Create(
                    PipeName,
                    PipeDirection.InOut,
                    NamedPipeServerStream.MaxAllowedServerInstances,
                    PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous,
                    inBufferSize: 16384,
                    outBufferSize: 16384,
                    pipeSecurity: security
                );

                await server.WaitForConnectionAsync(ct).ConfigureAwait(false);
                using var reader = new StreamReader(server, Encoding.UTF8, detectEncodingFromByteOrderMarks: false, bufferSize: 8192, leaveOpen: true);
                using var writer = new StreamWriter(server, new UTF8Encoding(false), bufferSize: 8192, leaveOpen: true) { AutoFlush = true };

                string? line = await reader.ReadLineAsync(ct).ConfigureAwait(false);
                if (!string.IsNullOrWhiteSpace(line) && _engineHandle != IntPtr.Zero)
                {
                    string response = FlxCoreNative.InvokeRpc(_engineHandle, line);
                    await writer.WriteLineAsync(response).ConfigureAwait(false);
                }
            }
        }

        public void Stop()
        {
            _cts.Cancel();
            if (_engineHandle != IntPtr.Zero)
            {
                FlxCoreNative.flx_tunnel_stop(_engineHandle);
                FlxCoreNative.flx_engine_destroy(_engineHandle);
                _engineHandle = IntPtr.Zero;
            }
            if (_wintunSession != IntPtr.Zero)
            {
                FlxCoreNative.WintunEndSession(_wintunSession);
                _wintunSession = IntPtr.Zero;
            }
            if (_wintunAdapter != IntPtr.Zero)
            {
                FlxCoreNative.WintunCloseAdapter(_wintunAdapter);
                _wintunAdapter = IntPtr.Zero;
            }
        }

        public void Dispose()
        {
            Stop();
            _cts.Dispose();
        }
    }
}
