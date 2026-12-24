// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;

namespace Flx.Windows.Shell
{
    public enum VpnShareMode
    {
        Disabled,
        ExitOnly,
        FullSubSync
    }

    public enum OutboundGroupStrategy
    {
        Fastest,
        Failover,
        LoadBalance
    }

    public enum OutagePolicy
    {
        StrictHold,
        FallbackDefault
    }

    public enum FeedbackKind
    {
        Bug,
        Feature,
        Friction,
        Crash
    }

    public enum FeedbackChannel
    {
        AnonymousRelay,
        GithubUrl,
        Mailto,
        LocalBundle,
        DryRun
    }

    public sealed record CircleRecord(
        string CircleId,
        string DisplayName,
        bool Enabled,
        int SubnetSlot,
        string SubnetCidr,
        string GatewayIp,
        string DnsSuffix,
        string IsolationPolicy,
        VpnShareMode VpnShareMode,
        string? VpnShareTargetGroupId = null,
        int PeerCount = 0
    )
    {
        public bool IsPersonal => string.Equals(CircleId, "personal", StringComparison.Ordinal);
        public bool IsVpnShareEnabled => VpnShareMode != VpnShareMode.Disabled;
        public bool ExposesSubscriptionSecrets => VpnShareMode == VpnShareMode.FullSubSync;

        public static CircleRecord CreateDefaultPersonal() => new(
            "personal", "Personal", true, 1, "100.64.1.0/24", "100.64.1.1",
            "personal.flx", "hard_isolated", VpnShareMode.Disabled, null, 0
        );

        public static CircleRecord CreateIsolated(string circleId, string displayName, int slot)
        {
            int s = Math.Clamp(slot, 2, 250);
            return new CircleRecord(
                circleId, displayName, true, s, $"100.64.{s}.0/24", $"100.64.{s}.1",
                $"{circleId}.flx", "hard_isolated", VpnShareMode.Disabled, null, 0
            );
        }
    }

    public sealed record OutboundGroupRecord(
        string GroupId,
        string Name,
        string Kind,
        bool Enabled,
        IReadOnlyList<string> NodeIds,
        OutboundGroupStrategy Strategy,
        OutagePolicy OutagePolicy,
        IReadOnlyList<string> Bindings
    )
    {
        public const string StrictHoldRejectOutbound = "reject:strict_hold";
        public bool IsStrictHold => OutagePolicy == OutagePolicy.StrictHold;

        public string ResolveExit(IReadOnlyList<OutboundNodeRecord> allNodes, string defaultOutbound)
        {
            if (!Enabled) return defaultOutbound;
            var pool = allNodes.Where(n =>
                NodeIds.Contains(n.Name, StringComparer.Ordinal)
                && n.LastRttMs.HasValue
                && n.LastRttMs.Value > 0
                && !n.IsInfoPlaceholder
            ).ToList();
            if (pool.Count == 0)
            {
                return IsStrictHold ? StrictHoldRejectOutbound : defaultOutbound;
            }
            if (Strategy == OutboundGroupStrategy.Fastest)
            {
                return pool.OrderBy(n => n.LastRttMs!.Value).First().Name;
            }
            return pool[0].Name;
        }
    }

    public sealed record ActiveExitSummary(
        int ActiveGroupCount,
        int BorrowedCircleCount,
        bool EphemeralPoolActive,
        bool CapsuleVisible
    )
    {
        public static ActiveExitSummary Compute(
            IReadOnlyList<OutboundGroupRecord> groups,
            IReadOnlyList<CircleRecord> circles
        )
        {
            int activeG = groups.Count(g => g.Enabled && g.NodeIds.Count > 0);
            bool ephemeral = groups.Any(g => g.Enabled && g.Kind == "ephemeral_pool" && g.NodeIds.Count > 0);
            int sharedC = circles.Count(c => c.Enabled && c.IsVpnShareEnabled);
            return new ActiveExitSummary(activeG, sharedC, ephemeral, activeG > 0 || sharedC > 0 || ephemeral);
        }
    }

    public sealed record FeedbackRedactionSummary(
        int UrlsStripped,
        int SecretsStripped,
        int PathsStripped,
        int IpsStripped,
        bool Verified
    )
    {
        public int TotalRedactions => UrlsStripped + SecretsStripped + PathsStripped + IpsStripped;
    }

    public sealed record FeedbackPreviewRecord(
        string Id,
        string SchemaVersion,
        FeedbackKind Kind,
        string SanitizedSummary,
        string JsonPlaintext,
        string MarkdownBundle,
        FeedbackRedactionSummary Redaction,
        string RelayEndpoint,
        int RelayBytes,
        bool RelayWithinLimit,
        string GithubIssueUrl,
        string MailtoUrl
    );

    public static class FlxWave3031Wire
    {
        public const string FeedbackSchemaVersion = "sovereign.feedback.v1";
        public const string DefaultGithubRepo = "flx-network/flx";
        public const string DefaultFeedbackEmail = "feedback@flx.network";
        public const string DefaultAnonymousRelayUrl = "https://feedback.flx.network/v1/submit";
        public const int MaxAnonymousPayloadBytes = 16384;
        public const int MaxSummaryChars = 500;
        public const int MaxGithubUrlLen = 2000;
        public const int MaxMailtoUrlLen = 1800;

        public static bool ShouldShowCircleSwitcher(IReadOnlyList<CircleRecord> circles) =>
            circles != null && circles.Count > 1;

        public static string ToWire(VpnShareMode mode) => mode switch
        {
            VpnShareMode.ExitOnly => "exit_only",
            VpnShareMode.FullSubSync => "full_sub_sync",
            _ => "disabled"
        };

        public static string ToWire(OutboundGroupStrategy strategy) => strategy switch
        {
            OutboundGroupStrategy.Failover => "failover",
            OutboundGroupStrategy.LoadBalance => "load_balance",
            _ => "fastest"
        };

        public static string ToWire(OutagePolicy policy) => policy switch
        {
            OutagePolicy.FallbackDefault => "fallback_default",
            _ => "strict_hold"
        };

        public static string ToWire(FeedbackKind kind) => kind switch
        {
            FeedbackKind.Feature => "feature",
            FeedbackKind.Friction => "friction",
            FeedbackKind.Crash => "crash",
            _ => "bug"
        };

        public static string ToWire(FeedbackChannel channel) => channel switch
        {
            FeedbackChannel.AnonymousRelay => "anonymous-relay",
            FeedbackChannel.GithubUrl => "github-url",
            FeedbackChannel.Mailto => "mailto",
            FeedbackChannel.LocalBundle => "local-bundle",
            _ => "dry-run"
        };

        public static FeedbackPreviewRecord? BuildFeedbackPreview(
            FeedbackKind kind,
            string rawSummary,
            IReadOnlyList<string>? knownHosts = null
        )
        {
            string trimmed = (rawSummary ?? string.Empty).Trim();
            if (trimmed.Length == 0) return null;

            (string text, FeedbackRedactionSummary sumReport) = FlxFeedbackSanitizer.SanitizeText(
                trimmed, knownHosts, MaxSummaryChars
            );
            if (string.IsNullOrWhiteSpace(text)) return null;

            string kindWire = ToWire(kind);
            string id = $"fb_{ComputeFnv64(kindWire + ":" + text):x16}";
            var unverifiedObj = new Dictionary<string, object?>
            {
                ["schema"] = FeedbackSchemaVersion,
                ["id"] = id,
                ["source"] = "in_app",
                ["product"] = "flx",
                ["kind"] = kindWire,
                ["summary"] = text,
                ["redaction_verified"] = false
            };
            string verifyJson = JsonSerializer.Serialize(unverifiedObj);
            bool verified = FlxFeedbackSanitizer.VerifyClean(verifyJson, knownHosts) is null;

            var report = new FeedbackRedactionSummary(
                sumReport.UrlsStripped, sumReport.SecretsStripped, sumReport.PathsStripped, sumReport.IpsStripped, verified
            );
            unverifiedObj["redaction_verified"] = verified;
            string json = JsonSerializer.Serialize(unverifiedObj);
            string md = $"## [flx][{kindWire}] {text}\n\n- Schema: `{FeedbackSchemaVersion}`\n- ID: `{id}`\n- Redaction Verified: `{(verified ? "true" : "false")}`\n";
            int bytes = Encoding.UTF8.GetByteCount(json);
            string titleSnippet = FlxFeedbackSanitizer.TruncateRunes(text, 80);
            string ghUrl = FlxFeedbackSanitizer.TrimTrailingIncompletePercent(
                $"https://github.com/{DefaultGithubRepo}/issues/new?labels={kindWire}&title={Uri.EscapeDataString($"[flx][{kindWire}] {titleSnippet}")}&body={Uri.EscapeDataString(md)}",
                MaxGithubUrlLen
            );
            string mailUrl = FlxFeedbackSanitizer.TrimTrailingIncompletePercent(
                $"mailto:{DefaultFeedbackEmail}?subject={Uri.EscapeDataString($"[flx][{kindWire}][{id}]")}&body={Uri.EscapeDataString(md)}",
                MaxMailtoUrlLen
            );

            return new FeedbackPreviewRecord(
                id, FeedbackSchemaVersion, kind, text, json, md, report,
                DefaultAnonymousRelayUrl, bytes, bytes <= MaxAnonymousPayloadBytes, ghUrl, mailUrl
            );
        }

        public static bool CanSubmitFeedback(bool userConsented, FeedbackChannel channel, FeedbackPreviewRecord? preview) =>
            userConsented
            && preview != null
            && preview.Redaction.Verified
            && FlxFeedbackSanitizer.VerifyClean(preview.JsonPlaintext) is null
            && (channel != FeedbackChannel.AnonymousRelay || preview.RelayWithinLimit);

        private static ulong ComputeFnv64(string text)
        {
            ulong h = 0xcbf29ce484222325UL;
            foreach (byte b in Encoding.UTF8.GetBytes(text))
            {
                h ^= b;
                h *= 0x100000001b3UL;
            }
            return h;
        }
    }
}
