// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Text;

namespace Flx.Windows.Shell
{
    /// <summary>Wave 35 parity token/IPv4/IPv6/host/key/JWT/UUID redactors and fail-closed surface verifier.</summary>
    public static partial class FlxFeedbackSanitizer
    {
        internal static readonly string[] SecretTokenPrefixes =
        {
            "ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "sk-", "xoxb-", "xoxp-", "AKIA"
        };

        private static readonly HashSet<string> CommonTlds = new(StringComparer.OrdinalIgnoreCase)
        {
            "com", "net", "org", "io", "co", "edu", "gov", "mil", "int", "info", "biz", "name",
            "pro", "xyz", "top", "vip", "icu", "club", "site", "online", "store", "tech", "app",
            "dev", "cloud", "network", "systems", "services", "link", "click", "one", "me", "tv",
            "cc", "gg", "ai", "ws", "pw", "to", "in", "cn", "hk", "tw", "jp", "kr", "sg", "us",
            "uk", "de", "fr", "nl", "ca", "au", "ru", "eu", "ch", "se", "it", "es", "pl", "br",
            "tr", "id", "vn", "th", "my", "ph", "nz", "ie", "at", "be", "dk", "fi", "no", "cz",
            "pt", "mx", "ar", "cl", "za", "il", "ae", "sa", "example", "local", "localhost",
            "internal", "lan", "home", "corp", "intranet", "private", "arpa", "onion", "test",
            "invalid", "mesh"
        };

        private static readonly HashSet<string> SafeFileExts = new(StringComparer.OrdinalIgnoreCase)
        {
            "rs", "json", "jsonl", "toml", "yaml", "yml", "txt", "md", "log", "sock", "token", "bak",
            "tmp", "lock", "py", "js", "ts", "swift", "cpp", "java", "css", "html", "xml", "csv",
            "ini", "cfg", "conf", "exe", "dmg", "pkg", "deb", "rpm", "zip", "tar", "gz", "png",
            "jpg", "svg", "pdf", "so", "dylib", "dll"
        };

        private static string RedactTokensIpsAndHosts(string input, ref int secrets, ref int ips)
        {
            var sb = new StringBuilder(input.Length);
            int start = 0;
            bool inTok = false;
            for (int i = 0; i < input.Length; i++)
            {
                char ch = input[i];
                bool sep = char.IsWhiteSpace(ch) || ch >= 128 || "\"',;&(){}<>".IndexOf(ch) >= 0;
                if (sep)
                {
                    if (inTok) { sb.Append(TransformToken(input[start..i], ref secrets, ref ips)); inTok = false; }
                    sb.Append(ch);
                }
                else if (!inTok) { start = i; inTok = true; }
            }
            if (inTok) sb.Append(TransformToken(input[start..], ref secrets, ref ips));
            return sb.ToString();
        }

        private static string TransformToken(string tok, ref int secrets, ref int ips)
        {
            var sb = new StringBuilder(tok.Length);
            string rest = tok;
            while (true)
            {
                string dotTrim = rest.TrimEnd('.');
                if (IsStrictPlaceholder(dotTrim) || IsWgBase64Key(dotTrim))
                {
                    sb.Append(TransformAtomic(rest, ref secrets, ref ips));
                    break;
                }
                int eq = rest.IndexOf('=');
                if (eq >= 0)
                {
                    sb.Append(TransformAtomic(rest[..eq], ref secrets, ref ips)).Append('=');
                    rest = rest[(eq + 1)..];
                }
                else
                {
                    sb.Append(TransformAtomic(rest, ref secrets, ref ips));
                    break;
                }
            }
            return sb.ToString();
        }

        private static string TransformAtomic(string tok, ref int secrets, ref int ips)
        {
            string clean = tok.TrimEnd('.');
            if (IsStrictPlaceholder(clean)) return tok;
            if (HasSecretTokenPrefix(clean) || IsJwtToken(clean)) { secrets++; return "[REDACTED_TOKEN]"; }
            if (IsWgBase64Key(clean)) { secrets++; return "[REDACTED_WG_KEY]"; }
            if (IsUuidToken(clean)) { secrets++; return "[REDACTED_UUID]"; }
            if (IsNonLoopbackIpv4(tok)) { ips++; return "[REDACTED_IP]"; }
            if (IsNonLoopbackIpv6(tok)) { ips++; return "[REDACTED_IPV6]"; }
            if (IsNonLoopbackHostPort(tok)) { ips++; return "[REDACTED_HOST_PORT]"; }
            if (IsBareNonLoopbackHostname(tok)) { ips++; return "[REDACTED_HOST]"; }
            return tok;
        }

        private static string? VerifySurface(string surface, IReadOnlyList<string>? knownTerms)
        {
            string lower = surface.ToLowerInvariant();
            if (lower.Contains("://", StringComparison.Ordinal)) return "unredacted URI scheme detected";
            if (lower.Contains("?token=", StringComparison.Ordinal) || lower.Contains("&token=", StringComparison.Ordinal))
                return "unredacted query token parameter detected";
            if (lower.Contains("-----begin ", StringComparison.Ordinal)) return "unredacted PEM key block detected";
            if (HasUnredactedAuthHeader(surface)) return "unredacted Bearer/Basic auth detected";
            if (HasUnredactedSensitiveKv(surface)) return "unredacted sensitive key-value detected";
            if (HasUnredactedUserPath(surface)) return "unredacted user home path detected";
            if (knownTerms != null)
            {
                foreach (string t in knownTerms)
                {
                    if (!string.IsNullOrWhiteSpace(t) && t.Trim().Length >= 4
                        && lower.Contains(t.Trim().ToLowerInvariant(), StringComparison.Ordinal))
                        return "known sensitive term remained in payload";
                }
            }
            int start = 0; bool inTok = false;
            for (int i = 0; i <= surface.Length; i++)
            {
                bool sep = i == surface.Length || char.IsWhiteSpace(surface[i]) || surface[i] >= 128 || "\"',;&".IndexOf(surface[i]) >= 0;
                if (sep)
                {
                    if (inTok)
                    {
                        string? err = VerifyTokenChain(surface[start..i]);
                        if (err != null) return err;
                        inTok = false;
                    }
                }
                else if (!inTok) { start = i; inTok = true; }
            }
            return null;
        }

        private static string? VerifyTokenChain(string rawTok)
        {
            string rest = rawTok.Trim('"', '\'', ',', ';', '(', ')', '{', '}', '<', '>');
            while (rest.Length > 0)
            {
                string dotTrim = rest.TrimEnd('.');
                if (IsStrictPlaceholder(dotTrim)) return null;
                if (IsWgBase64Key(dotTrim)) return "unredacted WireGuard key detected";
                int eq = rest.IndexOf('=');
                if (eq >= 0)
                {
                    string? err = VerifyAtomic(rest[..eq]);
                    if (err != null) return err;
                    rest = rest[(eq + 1)..];
                }
                else return VerifyAtomic(rest);
            }
            return null;
        }

        private static string? VerifyAtomic(string rawSeg)
        {
            string seg = rawSeg.Trim('"', '\'', ',', ';', '(', ')', '{', '}', '<', '>');
            if (seg.Length == 0 || IsStrictPlaceholder(seg.TrimEnd('.'))) return null;
            if (seg.StartsWith("[REDACTED_", StringComparison.Ordinal))
            {
                int close = seg.IndexOf(']');
                if (close > 0 && IsStrictPlaceholder(seg[..(close + 1)])) seg = seg[(close + 1)..];
            }
            if (seg.Length == 0) return null;
            if (IsNonLoopbackIpv6(seg)) return "unredacted IPv6 detected";
            string tok = seg.Trim('[', ']');
            if (tok.Length == 0) return null;
            string clean = tok.TrimEnd('.');
            if (IsNonLoopbackIpv4(tok) || IsNonLoopbackIpv6(tok)) return "unredacted IP or CIDR detected";
            if (IsNonLoopbackHostPort(tok) || IsBareNonLoopbackHostname(tok)) return "unredacted hostname detected";
            if (HasSecretTokenPrefix(clean) || IsWgBase64Key(clean) || IsJwtToken(clean) || IsUuidToken(clean))
                return "unredacted key, UUID, or secret token detected";
            return null;
        }

        internal static bool IsStrictPlaceholder(string s)
        {
            if (!s.StartsWith("[REDACTED_", StringComparison.Ordinal) || !s.EndsWith(']') || s.Length <= 11) return false;
            bool hasUpper = false;
            for (int i = 10; i < s.Length - 1; i++)
            {
                char c = s[i];
                if (c >= 'A' && c <= 'Z') hasUpper = true;
                else if (!((c >= '0' && c <= '9') || c == '_')) return false;
            }
            return hasUpper;
        }

        internal static bool HasSecretTokenPrefix(string tok) =>
            SecretTokenPrefixes.Any(p => tok.StartsWith(p, StringComparison.Ordinal) && tok.Length >= p.Length + 6);

        internal static bool IsWgBase64Key(string tok)
        {
            if (tok.Length == 44 && tok[43] == '=')
            {
                for (int i = 0; i < 43; i++) if (!IsB64UrlChar(tok[i])) return false;
                return true;
            }
            if (tok.Length == 43)
            {
                bool hasDashUnder = false, hasUpper = false, hasLower = false;
                for (int i = 0; i < 43; i++)
                {
                    char c = tok[i];
                    if (!IsB64UrlChar(c)) return false;
                    if (c == '-' || c == '_') hasDashUnder = true;
                    if (c >= 'A' && c <= 'Z') hasUpper = true;
                    if (c >= 'a' && c <= 'z') hasLower = true;
                }
                return !hasDashUnder || (hasUpper && hasLower);
            }
            return false;
        }

        private static bool IsB64UrlChar(char c) =>
            (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '+' || c == '/' || c == '-' || c == '_';

        internal static bool IsJwtToken(string tok)
        {
            if (!tok.StartsWith("eyJ", StringComparison.Ordinal) || tok.Length < 30) return false;
            string[] parts = tok.Split('.');
            return parts.Length == 3 && parts[0].Length >= 10 && parts[1].Length >= 10 && parts[2].Length >= 6;
        }

        internal static bool IsUuidToken(string tok)
        {
            if (tok.Length != 36 || tok[8] != '-' || tok[13] != '-' || tok[18] != '-' || tok[23] != '-') return false;
            for (int i = 0; i < 36; i++)
            {
                if (i == 8 || i == 13 || i == 18 || i == 23) continue;
                if (!Uri.IsHexDigit(tok[i])) return false;
            }
            return true;
        }

        internal static bool IsNonLoopbackIpv4(string tok)
        {
            string baseAddr;
            int slash = tok.IndexOf('/');
            if (slash >= 0)
            {
                if (!byte.TryParse(tok[(slash + 1)..].TrimEnd('.'), out byte pfx) || pfx > 32) return false;
                baseAddr = tok[..slash];
            }
            else
            {
                int colon = tok.IndexOf(':');
                baseAddr = colon >= 0 ? tok[..colon] : tok;
            }
            string host = baseAddr.TrimEnd('.');
            if (host.Count(c => c == '.') != 3 || !IPAddress.TryParse(host, out IPAddress? ip) || ip.AddressFamily != AddressFamily.InterNetwork)
                return false;
            byte[] b = ip.GetAddressBytes();
            return b[0] != 127 && !(b[0] == 0 && b[1] == 0 && b[2] == 0 && b[3] == 0);
        }

        internal static bool IsNonLoopbackIpv6(string tok)
        {
            string cand;
            if (tok.StartsWith('['))
            {
                int close = tok.IndexOf(']');
                if (close <= 1) return false;
                cand = tok[1..close];
            }
            else if (tok.Contains('/'))
            {
                int slash = tok.IndexOf('/');
                if (!byte.TryParse(tok[(slash + 1)..].TrimEnd('.'), out byte pfx) || pfx > 128) return false;
                cand = tok[..slash];
            }
            else cand = tok;
            int zone = cand.IndexOf('%');
            if (zone >= 0) cand = cand[..zone];
            cand = cand.TrimEnd('.');
            if (!cand.Contains(':') || !IPAddress.TryParse(cand, out IPAddress? ip) || ip.AddressFamily != AddressFamily.InterNetworkV6)
                return false;
            return !IPAddress.IsLoopback(ip) && !ip.Equals(IPAddress.IPv6None) && !ip.Equals(IPAddress.IPv6Any);
        }

        internal static bool IsNonLoopbackHostPort(string tok)
        {
            int colon = tok.LastIndexOf(':');
            if (colon <= 0) return false;
            if (!ushort.TryParse(tok[(colon + 1)..].TrimEnd('.'), out ushort port) || port == 0) return false;
            string host = tok[..colon].TrimEnd('.');
            if (host.Length == 0 || host.Equals("localhost", StringComparison.OrdinalIgnoreCase) || host == "127.0.0.1")
                return false;
            int dot = host.LastIndexOf('.');
            string tld = dot >= 0 ? host[(dot + 1)..] : string.Empty;
            if (SafeFileExts.Contains(tld)) return false;
            return IsValidHostnameLabels(host);
        }

        internal static bool IsBareNonLoopbackHostname(string tok)
        {
            string host = tok.TrimEnd('.');
            if (host.Length < 4 || host.Length > 253 || host.Equals("localhost", StringComparison.OrdinalIgnoreCase)) return false;
            if (!IsValidHostnameLabels(host)) return false;
            string[] labels = host.Split('.');
            string tld = labels[^1];
            if (SafeFileExts.Contains(tld)) return false;
            if (CommonTlds.Contains(tld)) return true;
            return labels.Length >= 3 && tld.Length is >= 2 and <= 12 && tld.All(IsAsciiAlpha);
        }

        private static bool IsValidHostnameLabels(string host)
        {
            if (!host.Contains('.') || !host.Any(IsAsciiAlpha)) return false;
            string[] labels = host.Split('.');
            if (labels.Length < 2) return false;
            foreach (string lbl in labels)
            {
                if (lbl.Length == 0 || lbl.Length > 63 || !IsAsciiAlnum(lbl[0]) || !IsAsciiAlnum(lbl[^1])) return false;
                if (!lbl.All(c => IsAsciiAlnum(c) || c == '-')) return false;
            }
            string last = labels[^1];
            return last.Length >= 2 && last.All(IsAsciiAlpha);
        }
    }
}
