// SPDX-License-Identifier: Apache-2.0

using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// V1 JSON-RPC 2.0 methods for Windows Shell:
    /// `ruleset.*`, `rules.geosite_update`, `sub.{fetch,refresh}` (`fetch_via` + `user_agent`),
    /// `mesh.{device_update,subnet_*,relay_*}`, `backup.{export,import}`, `config.reset`,
    /// `open_access.{status,set,acl_set}`, and desktop takeover (`sysproxy` | `tun`).
    /// </summary>
    public sealed partial class FlxWindowsRpcClient
    {
        private static Dictionary<string, object?> V1Human(Dictionary<string, object?>? extra = null)
        {
            var dict = new Dictionary<string, object?>
            {
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            };
            if (extra != null)
            {
                foreach (var kv in extra) dict[kv.Key] = kv.Value;
            }
            return dict;
        }

        public Task<string> ListRuleSetsAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("ruleset.list", V1Human(), locale, ct);

        public Task<string> UpsertRuleSetAsync(FlxRemoteRuleSetRecord rs, string? locale = null, CancellationToken ct = default) =>
            CallAsync("ruleset.upsert", V1Human(new Dictionary<string, object?>
            {
                ["id"] = rs.Id,
                ["name"] = rs.Name,
                ["url"] = rs.Url,
                ["format"] = rs.Format
            }), locale, ct);

        public Task<string> RemoveRuleSetAsync(string id, string? locale = null, CancellationToken ct = default) =>
            CallAsync("ruleset.remove", V1Human(new Dictionary<string, object?> { ["id"] = id }), locale, ct);

        public Task<string> RefreshRuleSetAsync(string? id = null, string? locale = null, CancellationToken ct = default) =>
            CallAsync("ruleset.refresh", V1Human(id == null ? null : new Dictionary<string, object?> { ["id"] = id }), locale, ct);

        public Task<string> UpdateGeoSiteAsync(string sourceUrl, string? locale = null, CancellationToken ct = default) =>
            CallAsync("rules.geosite_update", V1Human(new Dictionary<string, object?> { ["url"] = sourceUrl }), locale, ct);

        public Task<string> FetchSubscriptionAsync(
            string url,
            string name,
            FlxSubFetchOptions options,
            string? locale = null,
            CancellationToken ct = default
        ) => CallAsync("sub.fetch", V1Human(new Dictionary<string, object?>
        {
            ["url"] = url,
            ["group"] = name,
            ["fetch_via"] = options.FetchVia,
            ["user_agent"] = options.UserAgent
        }), locale, ct);

        public Task<string> RefreshSubscriptionAsync(
            string subId,
            FlxSubFetchOptions options,
            string? locale = null,
            CancellationToken ct = default
        ) => CallAsync("sub.refresh", V1Human(new Dictionary<string, object?>
        {
            ["group"] = subId,
            ["fetch_via"] = options.FetchVia,
            ["user_agent"] = options.UserAgent
        }), locale, ct);

        public Task<string> UpdateMeshSelfDeviceAsync(FlxMeshSelfDeviceState state, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.device_update", V1Human(new Dictionary<string, object?>
            {
                ["id"] = "self",
                ["name"] = state.DeviceName,
                ["shields_up"] = state.ShieldsUp,
                ["allow_exit_node"] = state.AllowExitNode,
                ["share_local_subnet"] = state.SubnetSharingEnabled,
                ["subnet_cidrs"] = state.SubnetSharingEnabled ? state.SubnetRoutes : new string[0],
                ["circles"] = state.CircleIds,
                ["lan_ips"] = state.LanIps
            }), locale, ct);

        public Task<string> ListMeshSubnetsAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.subnet_list", V1Human(), locale, ct);

        public Task<string> SetMeshSubnetsAsync(IReadOnlyList<string> routes, bool enabled, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.subnet_set", V1Human(new Dictionary<string, object?>
            {
                ["cidrs"] = routes,
                ["share_local_subnet"] = enabled
            }), locale, ct);

        public Task<string> ListMeshRelaysAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.relay_list", V1Human(), locale, ct);

        public Task<string> SetMeshRelayAsync(string relayUrl, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.relay_set", V1Human(string.IsNullOrWhiteSpace(relayUrl)
                ? new Dictionary<string, object?> { ["clear"] = true }
                : new Dictionary<string, object?> { ["url"] = relayUrl.Trim() }), locale, ct);

        public Task<string> DiscoverNearbyDevicesAsync(int timeoutMs = 400, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.nearby_discover", V1Human(new Dictionary<string, object?> { ["timeout_ms"] = timeoutMs }), locale, ct);

        public Task<string> GetSasCodeAsync(string peerPubkeyHex, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.sas_code", V1Human(new Dictionary<string, object?> { ["peer_pubkey_hex"] = peerPubkeyHex }), locale, ct);

        public Task<string> ExportBackupAsync(string passphrase, string outputPath, string? locale = null, CancellationToken ct = default) =>
            CallAsync("backup.export", V1Human(new Dictionary<string, object?>
            {
                ["passphrase"] = passphrase,
                ["path"] = outputPath
            }), locale, ct);

        public Task<string> ImportBackupAsync(string passphrase, string inputPath, string? locale = null, CancellationToken ct = default) =>
            CallAsync("backup.import", V1Human(new Dictionary<string, object?>
            {
                ["passphrase"] = passphrase,
                ["path"] = inputPath
            }), locale, ct);

        public Task<string> ResetConfigPreferencesAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("config.reset", V1Human(), locale, ct);

        public Task<string> GetOpenAccessStatusAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("open_access.status", V1Human(), locale, ct);

        public Task<string> SetOpenAccessAsync(FlxOpenAccessDesktopState cfg, string? locale = null, CancellationToken ct = default) =>
            CallAsync("open_access.set", V1Human(new Dictionary<string, object?>
            {
                ["stdio_enabled"] = cfg.StdioEnabled,
                ["http_enabled"] = cfg.HttpEnabled,
                ["http_port"] = cfg.HttpPort,
                ["timeout_sec"] = cfg.TimeoutSec,
                ["http_lan_circles"] = cfg.HttpLanCircles
            }), locale, ct);

        public Task<string> AddNodeAsync(string rawUri, string? name = null, string? locale = null, CancellationToken ct = default) =>
            CallAsync("node.add", V1Human(new Dictionary<string, object?>
            {
                ["uri"] = rawUri,
                ["name"] = name ?? string.Empty
            }), locale, ct);

        public Task<string> RemoveNodeAsync(string nodeName, string? locale = null, CancellationToken ct = default) =>
            CallAsync("node.remove", V1Human(new Dictionary<string, object?> { ["name"] = nodeName }), locale, ct);

        public Task<string> PingNodesAsync(string? targetNode = null, string? locale = null, CancellationToken ct = default) =>
            CallAsync("node.ping", V1Human(targetNode == null ? null : new Dictionary<string, object?> { ["name"] = targetNode }), locale, ct);

        public Task<string> SetTakeoverModeAsync(string takeoverMode, string? locale = null, CancellationToken ct = default) =>
            CallAsync("takeover.set", V1Human(new Dictionary<string, object?> { ["mode"] = takeoverMode == "tun" ? "tun" : "sysproxy" }), locale, ct);

        public Task<string> ListNearbyDevicesAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.nearby_discover", V1Human(), locale, ct);

        public Task<string> RequestSasPairAsync(string targetRef, string lanId, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.pair.request", V1Human(new Dictionary<string, object?>
            {
                ["target"] = targetRef,
                ["circle_id"] = lanId
            }), locale, ct);

        public Task<string> ResolveSasPairAsync(string sasCode, string decision, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.pair.resolve", V1Human(new Dictionary<string, object?>
            {
                ["sas_code"] = sasCode,
                ["decision"] = decision
            }), locale, ct);

        public Task<string> UpdatePeerDeviceAsync(
            string peerId,
            string displayName,
            bool allowExitNode,
            bool shareSubnet,
            IReadOnlyList<string> subnetCidrs,
            string? locale = null,
            CancellationToken ct = default
        ) => CallAsync("mesh.device_update", V1Human(new Dictionary<string, object?>
        {
            ["id"] = peerId,
            ["name"] = displayName,
            ["allow_exit_node"] = allowExitNode,
            ["share_local_subnet"] = shareSubnet,
            ["subnet_cidrs"] = shareSubnet ? subnetCidrs : new string[0]
        }), locale, ct);

        public Task<string> DeletePeerDeviceAsync(string peerId, string? locale = null, CancellationToken ct = default) =>
            CallAsync("mesh.peer.delete", V1Human(new Dictionary<string, object?> { ["peer_id"] = peerId }), locale, ct);

        public Task<string> UpsertRuleGroupAsync(string groupId, string name, string? locale = null, CancellationToken ct = default) =>
            CallAsync("rules.group_upsert", V1Human(new Dictionary<string, object?>
            {
                ["id"] = groupId,
                ["name"] = name
            }), locale, ct);

        public Task<string> SetFallbackRuleAsync(string action, string exitTarget, string strategy, string? locale = null, CancellationToken ct = default) =>
            CallAsync("rules.fallback_set", V1Human(new Dictionary<string, object?>
            {
                ["action"] = action,
                ["exit_target"] = exitTarget,
                ["strategy"] = strategy
            }), locale, ct);

        public Task<string> ListAuditLogAsync(string? actorFilter = null, string? locale = null, CancellationToken ct = default) =>
            CallAsync("audit.list", V1Human(actorFilter == null ? null : new Dictionary<string, object?> { ["actor"] = actorFilter }), locale, ct);

        public Task<string> UndoAuditAsync(string entryId, string? locale = null, CancellationToken ct = default) =>
            CallAsync("audit.undo", V1Human(new Dictionary<string, object?> { ["entry_id"] = entryId }), locale, ct);
    }
}
