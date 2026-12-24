// SPDX-License-Identifier: Apache-2.0

using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// Wave 30 (`feedback.*`) & Wave 31 (`circle.*`, `group.*`, `route.active_exits`) JSON-RPC 2.0
    /// contract methods for Windows Named Pipe / AF_UNIX UDS daemon communication.
    /// </summary>
    public sealed partial class FlxWindowsRpcClient
    {
        private static Dictionary<string, object?> HumanWave31Params(Dictionary<string, object?>? extra = null)
        {
            var d = new Dictionary<string, object?>
            {
                ["actor_kind"] = "human",
                ["actor_id"] = "windows-shell",
                ["trust"] = "trusted_user"
            };
            if (extra != null)
            {
                foreach (var kv in extra) d[kv.Key] = kv.Value;
            }
            return d;
        }

        // MARK: Wave 31 Multi-Circle Hard Isolation

        public Task<string> ListCirclesAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("circle.list", HumanWave31Params(), locale, ct);

        public Task<string> CreateCircleAsync(string circleId, string displayName, string? locale = null, CancellationToken ct = default) =>
            CallAsync("circle.create", HumanWave31Params(new()
            {
                ["circle_id"] = circleId,
                ["display_name"] = displayName
            }), locale, ct);

        public Task<string> ToggleCircleAsync(string circleId, bool enabled, string? locale = null, CancellationToken ct = default) =>
            CallAsync("circle.toggle", HumanWave31Params(new()
            {
                ["circle_id"] = circleId,
                ["enabled"] = enabled
            }), locale, ct);

        public Task<string> SetCircleVpnShareAsync(
            string circleId,
            VpnShareMode mode,
            string? targetGroupId = null,
            string? locale = null,
            CancellationToken ct = default
        )
        {
            var extra = new Dictionary<string, object?>
            {
                ["circle_id"] = circleId,
                ["mode"] = FlxWave3031Wire.ToWire(mode)
            };
            if (!string.IsNullOrWhiteSpace(targetGroupId))
            {
                extra["target_group_id"] = targetGroupId.Trim();
            }
            return CallAsync("circle.set_vpn_share", HumanWave31Params(extra), locale, ct);
        }

        public Task<string> AddCircleBridgeAsync(
            string srcCircle,
            string srcPeer,
            string dstCircle,
            string dstPeer,
            ushort dstPort,
            string? locale = null,
            CancellationToken ct = default
        ) => CallAsync("circle.add_bridge", HumanWave31Params(new()
        {
            ["src_circle"] = srcCircle,
            ["src_peer"] = srcPeer,
            ["dst_circle"] = dstCircle,
            ["dst_peer"] = dstPeer,
            ["dst_port"] = dstPort
        }), locale, ct);

        // MARK: Wave 31 Custom Outbound Groups & Concurrent Active Exits

        public Task<string> ListGroupsAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("group.list", HumanWave31Params(), locale, ct);

        public Task<string> UpsertGroupAsync(OutboundGroupRecord group, string? locale = null, CancellationToken ct = default) =>
            CallAsync("group.upsert", HumanWave31Params(new()
            {
                ["group_id"] = group.GroupId,
                ["name"] = group.Name,
                ["enabled"] = group.Enabled,
                ["node_ids"] = group.NodeIds,
                ["strategy"] = FlxWave3031Wire.ToWire(group.Strategy),
                ["outage_policy"] = FlxWave3031Wire.ToWire(group.OutagePolicy),
                ["bindings"] = group.Bindings
            }), locale, ct);

        public Task<string> ToggleGroupAsync(string groupId, bool enabled, string? locale = null, CancellationToken ct = default) =>
            CallAsync("group.toggle", HumanWave31Params(new()
            {
                ["group_id"] = groupId,
                ["enabled"] = enabled
            }), locale, ct);

        public Task<string> DeleteGroupAsync(string groupId, string? locale = null, CancellationToken ct = default) =>
            CallAsync("group.delete", HumanWave31Params(new() { ["group_id"] = groupId }), locale, ct);

        public Task<string> SelectPoolAsync(
            IReadOnlyList<string> nodeIds,
            OutboundGroupStrategy strategy = OutboundGroupStrategy.Fastest,
            OutagePolicy outagePolicy = OutagePolicy.StrictHold,
            bool enabled = true,
            string? locale = null,
            CancellationToken ct = default
        ) => CallAsync("group.select_pool", HumanWave31Params(new()
        {
            ["node_ids"] = nodeIds,
            ["strategy"] = FlxWave3031Wire.ToWire(strategy),
            ["outage_policy"] = FlxWave3031Wire.ToWire(outagePolicy),
            ["enabled"] = enabled
        }), locale, ct);

        public Task<string> GetActiveExitsAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("route.active_exits", HumanWave31Params(), locale, ct);

        // MARK: Wave 30 Sovereign Feedback (Zero Silent Reporting)

        public Task<string> PreviewFeedbackAsync(
            FeedbackKind kind,
            string summary,
            IReadOnlyList<string>? reproSteps = null,
            bool includeEnv = true,
            string? locale = null,
            CancellationToken ct = default
        )
        {
            var extra = new Dictionary<string, object?>
            {
                ["kind"] = FlxWave3031Wire.ToWire(kind),
                ["summary"] = summary,
                ["include_env"] = includeEnv
            };
            if (reproSteps != null && reproSteps.Count > 0) extra["repro_steps"] = reproSteps;
            return CallAsync("feedback.preview", HumanWave31Params(extra), locale, ct);
        }

        public Task<string> SubmitFeedbackAsync(
            FeedbackChannel channel,
            bool userConsented,
            FeedbackKind kind,
            string summary,
            bool fromPendingCrash = false,
            string? locale = null,
            CancellationToken ct = default
        ) => CallAsync("feedback.submit", HumanWave31Params(new()
        {
            ["channel"] = FlxWave3031Wire.ToWire(channel),
            ["user_consented"] = userConsented,
            ["from_pending_crash"] = fromPendingCrash,
            ["kind"] = FlxWave3031Wire.ToWire(kind),
            ["summary"] = summary
        }), locale, ct);

        public Task<string> GetPendingCrashNoticeAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("feedback.crash_pending", HumanWave31Params(), locale, ct);

        public Task<string> DismissPendingCrashNoticeAsync(string? locale = null, CancellationToken ct = default) =>
            CallAsync("feedback.crash_dismiss", HumanWave31Params(), locale, ct);

        public Task<string> ReportFrictionAsync(string summary, string? locale = null, CancellationToken ct = default) =>
            CallAsync("feedback.report_friction", HumanWave31Params(new() { ["summary"] = summary }), locale, ct);
    }
}
