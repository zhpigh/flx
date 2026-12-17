// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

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

            int urls = 0, secrets = 0, paths = 0, ips = 0;
            string text = trimmed;
            text = ReplaceCount(text, @"-----BEGIN [A-Za-z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Za-z0-9 ]*PRIVATE KEY-----", "[REDACTED_PRIVATE_KEY]", RegexOptions.IgnoreCase, ref secrets);
            text = ReplaceCount(text, @"\b(?:vless|vmess|trojan|ss|ssr|hysteria2|hy2|tuic|anytls|flx|socks5h?|ssh|tls)://\S+", "[REDACTED_PROXY_URI]", RegexOptions.IgnoreCase, ref urls);
            text = ReplaceCount(text, @"https?://\S+", "[REDACTED_SUB_URL]", RegexOptions.IgnoreCase, ref urls);
            text = ReplaceCount(text, @"\bBearer\s+[A-Za-z0-9._~+/=-]{8,}", "[REDACTED_AUTH]", RegexOptions.IgnoreCase, ref secrets);
            text = ReplaceCount(text, @"(\b(?:password|passwd|secret|api_key|apikey)\s*=\s*)\S+", "$1[REDACTED_SECRET]", RegexOptions.IgnoreCase, ref secrets);
            text = ReplaceCount(text, @"\b(?:ghp_[A-Za-z0-9]{12,}|sk-[A-Za-z0-9]{16,})\b", "[REDACTED_TOKEN]", RegexOptions.None, ref secrets);
            text = ReplaceCount(text, @"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b", "[REDACTED_UUID]", RegexOptions.None, ref secrets);
            text = ReplaceCount(text, @"(/(?:Users|home)/)[^/\s""']+", "$1[REDACTED_USER]", RegexOptions.None, ref paths);
            text = ReplaceCount(text, @"([A-Za-z]:\\Users\\)[^\\\s""']+", "$1[REDACTED_USER]", RegexOptions.None, ref paths);
            text = ReplaceCount(text, @"\b(?:(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\.){3}(?:25[0-5]|2[0-4]\d|[01]?\d\d?)(?::\d{1,5})?\b", "[REDACTED_IP]", RegexOptions.None, ref ips);

            if (knownHosts != null)
            {
                foreach (string host in knownHosts)
                {
                    if (!string.IsNullOrEmpty(host) && host.Length >= 4 && text.Contains(host, StringComparison.Ordinal))
                    {
                        text = text.Replace(host, "[REDACTED_NODE_HOST]", StringComparison.Ordinal);
                        ips++;
                    }
                }
            }
            if (text.Length > MaxSummaryChars) text = text[..MaxSummaryChars];

            string kindWire = ToWire(kind);
            string id = $"fb_{ComputeFnv64(kindWire + ":" + text):x16}";
            var report = new FeedbackRedactionSummary(urls, secrets, paths, ips, true);
            string escaped = text.Replace("\\", "\\\\").Replace("\"", "\\\"");
            string json = $"{{\"schema\":\"{FeedbackSchemaVersion}\",\"id\":\"{id}\",\"source\":\"in_app\",\"product\":\"flx\",\"kind\":\"{kindWire}\",\"summary\":\"{escaped}\",\"redaction_verified\":true}}";
            string md = $"## [flx][{kindWire}] {text}\n\n- Schema: `{FeedbackSchemaVersion}`\n- ID: `{id}`\n- Redaction Verified: `true`\n";
            int bytes = Encoding.UTF8.GetByteCount(json);
            string ghUrl = $"https://github.com/{DefaultGithubRepo}/issues/new?labels={kindWire}&title={Uri.EscapeDataString($"[flx][{kindWire}] {text[..Math.Min(text.Length, 80)]}")}&body={Uri.EscapeDataString(md)}";
            if (ghUrl.Length > MaxGithubUrlLen) ghUrl = ghUrl[..MaxGithubUrlLen];
            string mailUrl = $"mailto:{DefaultFeedbackEmail}?subject={Uri.EscapeDataString($"[flx][{kindWire}][{id}]")}&body={Uri.EscapeDataString(md)}";
            if (mailUrl.Length > MaxMailtoUrlLen) mailUrl = mailUrl[..MaxMailtoUrlLen];

            return new FeedbackPreviewRecord(
                id, FeedbackSchemaVersion, kind, text, json, md, report,
                DefaultAnonymousRelayUrl, bytes, bytes <= MaxAnonymousPayloadBytes, ghUrl, mailUrl
            );
        }

        public static bool CanSubmitFeedback(bool userConsented, FeedbackChannel channel, FeedbackPreviewRecord? preview) =>
            userConsented && preview != null && preview.Redaction.Verified
            && (channel != FeedbackChannel.AnonymousRelay || preview.RelayWithinLimit);

        private static string ReplaceCount(string input, string pattern, string replacement, RegexOptions opts, ref int count)
        {
            var matches = Regex.Matches(input, pattern, opts);
            if (matches.Count == 0) return input;
            count += matches.Count;
            return Regex.Replace(input, pattern, replacement, opts);
        }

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
