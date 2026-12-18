// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// Wave 83-85 capability summary models mirroring `flx_ffi_l1_summary_json()` in `packaging/ffi/flx_core.h`.
    /// </summary>
    public sealed class FlxProtocolLadderSummary
    {
        [JsonPropertyName("tiers")]
        public List<string> Tiers { get; set; } = new();

        [JsonPropertyName("default_tier")]
        public string DefaultTier { get; set; } = string.Empty;

        [JsonPropertyName("strict_hold_supported")]
        public bool StrictHoldSupported { get; set; }
    }

    public sealed class FlxL1ObservabilitySummary
    {
        [JsonPropertyName("active_tunnels")]
        public bool ActiveTunnels { get; set; }

        [JsonPropertyName("split_dns")]
        public bool SplitDns { get; set; }

        [JsonPropertyName("zero_fake_0ms_probe")]
        public bool ZeroFake0msProbe { get; set; }
    }

    public sealed class FlxMultipathDtnSummary
    {
        [JsonPropertyName("enabled")]
        public bool Enabled { get; set; }

        [JsonPropertyName("roam_target_ms")]
        public int RoamTargetMs { get; set; }

        [JsonPropertyName("bounded_outage_queue")]
        public bool BoundedOutageQueue { get; set; }
    }

    public sealed class FlxCaptureHarSummary
    {
        [JsonPropertyName("fail_closed_privacy_bypass")]
        public bool FailClosedPrivacyBypass { get; set; }

        [JsonPropertyName("har_version")]
        public string HarVersion { get; set; } = string.Empty;
    }

    public sealed class FlxL1Summary
    {
        public const string ExpectedSchema = "flx.ffi.l1_summary.v1";
        public const int ExpectedMultipathRoamTargetMs = 300;
        public const string ExpectedHarVersion = "1.2";

        [JsonPropertyName("schema")]
        public string Schema { get; set; } = string.Empty;

        [JsonPropertyName("abi_version")]
        public uint AbiVersion { get; set; }

        [JsonPropertyName("protocol_ladder")]
        public FlxProtocolLadderSummary ProtocolLadder { get; set; } = new();

        [JsonPropertyName("l1_observability")]
        public FlxL1ObservabilitySummary L1Observability { get; set; } = new();

        [JsonPropertyName("multipath_dtn")]
        public FlxMultipathDtnSummary MultipathDtn { get; set; } = new();

        [JsonPropertyName("capture_har")]
        public FlxCaptureHarSummary CaptureHar { get; set; } = new();

        public static FlxL1Summary? Parse(string? rawJson)
        {
            if (string.IsNullOrWhiteSpace(rawJson))
            {
                return null;
            }
            try
            {
                return JsonSerializer.Deserialize<FlxL1Summary>(rawJson);
            }
            catch (JsonException)
            {
                return null;
            }
        }

        public bool IsWave86Compliant() =>
            string.Equals(Schema, ExpectedSchema, StringComparison.Ordinal)
            && ProtocolLadder.StrictHoldSupported
            && ProtocolLadder.Tiers.Count >= 4
            && L1Observability.ActiveTunnels
            && L1Observability.SplitDns
            && L1Observability.ZeroFake0msProbe
            && MultipathDtn.Enabled
            && MultipathDtn.RoamTargetMs == ExpectedMultipathRoamTargetMs
            && MultipathDtn.BoundedOutageQueue
            && CaptureHar.FailClosedPrivacyBypass
            && string.Equals(CaptureHar.HarVersion, ExpectedHarVersion, StringComparison.Ordinal);
    }

    /// <summary>
    /// Zero fake `0 ms` latency presentation contract: unmeasured (`null`) or non-positive (`<= 0`)
    /// probe values MUST render as `"—"` instead of `"0 ms"`.
    /// </summary>
    public static class FlxLatencyFormatter
    {
        public const string UnmeasuredPlaceholder = "—";

        public static string FormatMs(int? rttMs) =>
            rttMs.HasValue && rttMs.Value > 0 ? $"{rttMs.Value} ms" : UnmeasuredPlaceholder;
    }
}
