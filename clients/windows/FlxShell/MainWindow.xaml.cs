// SPDX-License-Identifier: Apache-2.0

using System;
using System.Drawing;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// WinUI 3 / WebView2 zero-FOUC desktop host controller.
    /// - Sets `DefaultBackgroundColor` synchronously to the resolved canvas token prior to first paint.
    /// - Communicates with the zero-UAC `FlxDaemon` Windows Service strictly over `\\.\pipe\flx-daemon`.
    /// - Preserves persisted `"system"` theme preference without overwriting it on OS dark/light change.
    /// </summary>
    public sealed class MainWindowController
    {
        public const string PipeName = "flx-daemon";
        private string _persistedThemePreference = "system";
        private string _activeLocale = "system";

        public string ThemePreference => _persistedThemePreference;
        public string ActiveLocale => _activeLocale;

        /// <summary>
        /// Computes initial `ICoreWebView2Controller2.DefaultBackgroundColor` synchronously
        /// during WebView2 initialization to prevent any white flash in Dark/Midnight/High-Contrast modes.
        /// </summary>
        public Color PrepareZeroFoucBackground(bool systemIsDark)
        {
            return FlxThemeTokens.ResolveWebViewDefaultBackground(_persistedThemePreference, systemIsDark);
        }

        public void SelectTheme(string themeId)
        {
            foreach (string allowed in FlxThemeTokens.ThemeIds)
            {
                if (string.Equals(allowed, themeId, StringComparison.Ordinal))
                {
                    _persistedThemePreference = allowed;
                    return;
                }
            }
        }

        public void SelectLocale(string bcp47)
        {
            if (!string.IsNullOrWhiteSpace(bcp47))
            {
                _activeLocale = bcp47.Trim();
            }
        }

        /// <summary>
        /// Sends a single JSON-RPC 2.0 request to `\\.\pipe\flx-daemon` and returns the
        /// Dual-Layer `ResponseEnvelope` verbatim so backend localized strings are never overwritten.
        /// </summary>
        public async Task<string> CallDaemonRpcAsync(string rpcRequestJson, CancellationToken ct = default)
        {
            using var client = new NamedPipeClientStream(
                serverName: ".",
                pipeName: PipeName,
                direction: PipeDirection.InOut,
                options: PipeOptions.Asynchronous
            );
            await client.ConnectAsync(timeout: 2000, cancellationToken: ct).ConfigureAwait(false);

            using var writer = new StreamWriter(client, new UTF8Encoding(false), bufferSize: 8192, leaveOpen: true) { AutoFlush = true };
            using var reader = new StreamReader(client, Encoding.UTF8, detectEncodingFromByteOrderMarks: false, bufferSize: 8192, leaveOpen: true);

            await writer.WriteLineAsync(rpcRequestJson).ConfigureAwait(false);
            string? response = await reader.ReadLineAsync(ct).ConfigureAwait(false);
            return response ?? "{}";
        }
    }
}
