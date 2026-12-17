// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Pipes;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// JSON-RPC 2.0 client for Windows (`\\.\pipe\flx-daemon` primary + AF_UNIX UDS fallback)
    /// strictly aligned with `contracts/rpc-contract-vectors.json` and Wave 16-18 methods.
    /// </summary>
    public sealed partial class FlxWindowsRpcClient
    {
        public const string DefaultPipeName = "flx-daemon";
        private readonly string _pipeName;
        private readonly string? _udsFallbackPath;
        private long _nextId;

        public FlxWindowsRpcClient(string pipeName = DefaultPipeName, string? udsFallbackPath = null)
        {
            _pipeName = pipeName;
            _udsFallbackPath = udsFallbackPath;
        }

        public string BuildRequestJson(string method, object? parameters = null, string? locale = null)
        {
            long id = Interlocked.Increment(ref _nextId);
            var payload = new Dictionary<string, object?>
            {
                ["jsonrpc"] = "2.0",
                ["id"] = id,
                ["method"] = method,
                ["params"] = parameters ?? new Dictionary<string, object?>()
            };
            if (!string.IsNullOrWhiteSpace(locale))
            {
                payload["locale"] = locale;
            }
            return JsonSerializer.Serialize(payload);
        }

        public Task<string> GetStatusAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("status", null, locale, ct);

        public Task<string> SetRoutingModeAsync(string mode, string? locale = null, CancellationToken ct = default)
        {
            string normalized = FlxRoutingModes.NormalizeForegroundMode(mode);
            return CallAsync("mode.set", new Dictionary<string, object?>
            {
                ["mode"] = normalized,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);
        }

        public Task<string> SelectAutoFastestAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("node.select", new Dictionary<string, object?>
            {
                ["outbound"] = FlxRoutingModes.AutoFastestOutbound,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);

        public Task<string> ListRulesAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("rules.list", null, locale, ct);

        public Task<string> UpsertRuleAsync(string id, RuleConditionSpec condition, string outbound, string? locale = null, CancellationToken ct = default) =>
            CallAsync("rules.set", new Dictionary<string, object?>
            {
                ["action"] = "upsert",
                ["id"] = id,
                ["condition"] = SerializeCondition(condition),
                ["outbound"] = outbound,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);

        public Task<string> SetNodePolicyAsync(NodePolicyRecord policy, string? locale = null, CancellationToken ct = default)
        {
            var allowOnly = new List<Dictionary<string, object?>>();
            foreach (var c in policy.AllowOnly) allowOnly.Add(SerializeCondition(c));
            var directBypass = new List<Dictionary<string, object?>>();
            foreach (var c in policy.DirectBypass) directBypass.Add(SerializeCondition(c));
            return CallAsync("rules.set", new Dictionary<string, object?>
            {
                ["action"] = "set_node_policy",
                ["node_name"] = policy.NodeName,
                ["node_policy"] = new Dictionary<string, object?>
                {
                    ["mode_override"] = policy.ModeOverride,
                    ["allow_only"] = allowOnly,
                    ["direct_bypass"] = directBypass
                },
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);
        }

        public Task<string> TestRuleAsync(string target, string? appProcess = null, string? locale = null, CancellationToken ct = default) =>
            CallAsync("rules.test", new Dictionary<string, object?>
            {
                ["target"] = target,
                ["app"] = appProcess
            }, locale, ct);

        public Task<string> CreatePermanentPairCodeAsync(string? customRelayUrl = null, string? locale = null, CancellationToken ct = default)
        {
            var p = new Dictionary<string, object?>
            {
                ["ttl_secs"] = 0,
                ["permanent"] = true,
                ["require_first_approval"] = true,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            };
            if (!string.IsNullOrWhiteSpace(customRelayUrl)) p["relay_url"] = customRelayUrl.Trim();
            return CallAsync("pair.create", p, locale, ct);
        }

        public Task<string> RegeneratePairCodeAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("pair.regenerate", new Dictionary<string, object?>
            {
                ["ttl_secs"] = 0,
                ["permanent"] = true,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);

        public Task<string> InspectPairUriAsync(string uri, string? locale = null, CancellationToken ct = default) =>
            CallAsync("pair.inspect", new Dictionary<string, object?> { ["uri"] = uri }, locale, ct);

        public Task<string> ApproveFirstTimePeerAsync(string peerId, bool approve, string? locale = null, CancellationToken ct = default) =>
            CallAsync("pair.approve", new Dictionary<string, object?>
            {
                ["peer_id"] = peerId,
                ["approve"] = approve,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);

        public Task<string> DisconnectPeerKeepRecordAsync(string peerId, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.disconnect", new Dictionary<string, object?>
            {
                ["peer_id"] = peerId,
                ["keep_record"] = true,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);

        public Task<string> ReconnectPeerAsync(string peerId, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.reconnect", new Dictionary<string, object?>
            {
                ["peer_id"] = peerId,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);

        public Task<string> ForgetPeerAsync(string peerId, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.forget", new Dictionary<string, object?>
            {
                ["peer_id"] = peerId,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);

        public Task<string> DecideSubscriptionShareAsync(string requestId, SubscriptionShareDecision decision, string? locale = null, CancellationToken ct = default)
        {
            string wire = decision switch
            {
                SubscriptionShareDecision.NodesOnly => "nodes_only",
                SubscriptionShareDecision.Full => "full",
                _ => "reject"
            };
            return CallAsync("sub.share.decide", new Dictionary<string, object?>
            {
                ["request_id"] = requestId,
                ["decision"] = wire,
                ["summary_only_default"] = true,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            }, locale, ct);
        }

        public Task<string> RunFirewallRetestAsync(string target = "127.0.0.1:443", string? locale = null, CancellationToken ct = default) =>
            CallAsync("heal.run", new Dictionary<string, object?>
            {
                ["target"] = target,
                ["timeout_ms"] = 1200,
                ["min_throughput_kbps"] = 1,
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["client_plane"] = "user",
                ["trust"] = "trusted_user"
            }, locale, ct);

        public async Task<string> CallAsync(string method, object? parameters = null, string? locale = null, CancellationToken ct = default)
        {
            string requestJson = BuildRequestJson(method, parameters, locale);
            if (!string.IsNullOrWhiteSpace(_udsFallbackPath) && File.Exists(_udsFallbackPath))
            {
                return await SendOverUdsAsync(_udsFallbackPath, requestJson, ct).ConfigureAwait(false);
            }
            return await SendOverNamedPipeAsync(requestJson, ct).ConfigureAwait(false);
        }

        private async Task<string> SendOverNamedPipeAsync(string requestJson, CancellationToken ct)
        {
            using var client = new NamedPipeClientStream(".", _pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
            await client.ConnectAsync(2000, ct).ConfigureAwait(false);
            using var writer = new StreamWriter(client, new UTF8Encoding(false), 8192, leaveOpen: true) { AutoFlush = true };
            using var reader = new StreamReader(client, Encoding.UTF8, false, 8192, leaveOpen: true);
            await writer.WriteLineAsync(requestJson).ConfigureAwait(false);
            return await reader.ReadLineAsync(ct).ConfigureAwait(false) ?? "{}";
        }

        private static async Task<string> SendOverUdsAsync(string socketPath, string requestJson, CancellationToken ct)
        {
            using var sock = new Socket(AddressFamily.Unix, SocketType.Stream, ProtocolType.Unspecified);
            await sock.ConnectAsync(new UnixDomainSocketEndPoint(socketPath), ct).ConfigureAwait(false);
            using var stream = new NetworkStream(sock, ownsSocket: false);
            using var writer = new StreamWriter(stream, new UTF8Encoding(false), 8192, leaveOpen: true) { AutoFlush = true };
            using var reader = new StreamReader(stream, Encoding.UTF8, false, 8192, leaveOpen: true);
            await writer.WriteLineAsync(requestJson).ConfigureAwait(false);
            return await reader.ReadLineAsync(ct).ConfigureAwait(false) ?? "{}";
        }

        private static Dictionary<string, object?> SerializeCondition(RuleConditionSpec c)
        {
            var dict = new Dictionary<string, object?> { ["type"] = c.Type };
            switch (c.Type)
            {
                case "service_pack": dict["id"] = c.Value; break;
                case "app_process":
                    dict["name_or_bundle"] = c.Value;
                    dict["include_children"] = c.IncludeChildren ?? true;
                    break;
                case "ip_cidr": dict["cidr"] = c.Value; break;
                case "api_endpoint":
                    dict["host"] = c.Host ?? c.Value;
                    if (c.Port.HasValue) dict["port"] = c.Port.Value;
                    if (!string.IsNullOrWhiteSpace(c.PathPrefix)) dict["path_prefix"] = c.PathPrefix;
                    break;
                case "process_and_target":
                    dict["process"] = c.Process ?? c.Value;
                    dict["target_host"] = c.TargetHost ?? string.Empty;
                    break;
                default: dict["domain"] = c.Value; break;
            }
            return dict;
        }
    }
}
