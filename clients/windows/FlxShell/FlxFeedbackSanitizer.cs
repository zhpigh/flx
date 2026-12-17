// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// Wave 35 parity local feedback sanitizer entry point, URI/PEM/known-term redactors,
    /// JSON-unescape, bounded percent-decode, and rune/URL safety helpers.
    /// </summary>
    public static partial class FlxFeedbackSanitizer
    {
        private const int MaxSanitizeInputRunes = 8192;

        public static (string Text, FeedbackRedactionSummary Report) SanitizeText(
            string input,
            IReadOnlyList<string>? knownHosts = null,
            int maxRunes = FlxWave3031Wire.MaxSummaryChars
        )
        {
            int urls = 0, secrets = 0, paths = 0, ips = 0;
            int scanCap = Math.Clamp(maxRunes * 4, 512, MaxSanitizeInputRunes);
            string text = StripControlCharsBounded(input ?? string.Empty, scanCap);
            text = RedactPemBlocks(text, ref secrets);
            text = RedactUrlsAndProxyUris(text, ref urls);
            text = RedactKnownTerms(text, knownHosts, ref urls, ref ips);
            text = RedactAuthHeaders(text, ref secrets);
            text = RedactSensitiveKv(text, SensitiveKvKeys, "[REDACTED_SECRET]", ref secrets);
            text = RedactSensitiveKv(text, NodeHostKvKeys, "[REDACTED_NODE_HOST]", ref ips);
            text = RedactPaths(text, ref paths);
            text = RedactTokensIpsAndHosts(text, ref secrets, ref ips);
            text = TruncateRunes(text, maxRunes);
            bool verified = VerifyClean(text, knownHosts) is null;
            return (text, new FeedbackRedactionSummary(urls, secrets, paths, ips, verified));
        }

        /// <summary>Independent post-serialization fail-closed verifier. Returns null if clean.</summary>
        public static string? VerifyClean(string serialized, IReadOnlyList<string>? knownHosts = null)
        {
            if (serialized is null) return "null serialized payload";
            string unescaped = UnescapeJsonStrings(serialized);
            string decoded = PercentDecodeBounded(unescaped, 2);
            string? err = VerifySurface(unescaped, knownHosts);
            if (err != null) return err;
            if (!string.Equals(decoded, unescaped, StringComparison.Ordinal))
            {
                return VerifySurface(decoded, knownHosts);
            }
            return null;
        }

        public static string TruncateRunes(string input, int maxRunes)
        {
            if (string.IsNullOrEmpty(input) || maxRunes <= 0) return string.Empty;
            var sb = new StringBuilder(Math.Min(input.Length, maxRunes));
            int count = 0;
            foreach (Rune rune in input.EnumerateRunes())
            {
                if (count >= maxRunes) break;
                sb.Append(rune.ToString());
                count++;
            }
            return sb.ToString();
        }

        public static string TrimTrailingIncompletePercent(string url, int maxLen)
        {
            if (url.Length <= maxLen) return url;
            string clipped = url[..maxLen];
            while (clipped.EndsWith('%') || (clipped.Length >= 2 && clipped[^2] == '%'))
            {
                clipped = clipped[..^1];
            }
            return clipped;
        }

        private static string StripControlCharsBounded(string input, int maxRunes)
        {
            var sb = new StringBuilder(Math.Min(input.Length, maxRunes));
            int seen = 0, kept = 0, limit = maxRunes * 2;
            foreach (Rune r in input.EnumerateRunes())
            {
                if (seen >= limit || kept >= maxRunes) break;
                seen++;
                if (r.Value == '\n' || r.Value == '\t' || !Rune.IsControl(r))
                {
                    sb.Append(r.ToString());
                    kept++;
                }
            }
            return sb.ToString();
        }

        private static string RedactPemBlocks(string input, ref int secrets)
        {
            var sb = new StringBuilder(input.Length);
            int pos = 0;
            while (pos < input.Length)
            {
                int start = input.IndexOf("-----begin ", pos, StringComparison.OrdinalIgnoreCase);
                if (start < 0) { sb.Append(input, pos, input.Length - pos); break; }
                sb.Append(input, pos, start - pos);
                int endMarker = input.IndexOf("-----end ", start, StringComparison.OrdinalIgnoreCase);
                if (endMarker >= 0)
                {
                    int tailStart = endMarker + 9;
                    int nl = input.IndexOf("-----\n", tailStart, StringComparison.Ordinal);
                    int plain = input.IndexOf("-----", tailStart, StringComparison.Ordinal);
                    pos = nl >= 0 ? nl + 6 : (plain >= 0 ? plain + 5 : input.Length);
                }
                else pos = input.Length;
                sb.Append("[REDACTED_PRIVATE_KEY]");
                secrets++;
            }
            return sb.ToString();
        }

        private static string RedactUrlsAndProxyUris(string input, ref int urls)
        {
            var sb = new StringBuilder(input.Length);
            int i = 0;
            while (i < input.Length)
            {
                bool prevScheme = i > 0 && IsSchemeChar(input[i - 1]);
                if (!prevScheme && TryMatchUriScheme(input, i, out int slen, out int sepEnd))
                {
                    int end = ScanUriEnd(input, sepEnd);
                    string scheme = input.Substring(i, slen);
                    string decoded = PercentDecodeBounded(input[i..end], 2).ToLowerInvariant();
                    bool isHttp = scheme.Equals("http", StringComparison.OrdinalIgnoreCase)
                        || scheme.Equals("https", StringComparison.OrdinalIgnoreCase);
                    string tag = !isHttp
                        ? "[REDACTED_PROXY_URI]"
                        : (decoded.Contains("token=") || decoded.Contains("secret=")
                            || decoded.Contains("subscribe") || decoded.Contains("/sub") || decoded.Contains('@')
                            ? "[REDACTED_SUB_URL]"
                            : "[REDACTED_URL]");
                    sb.Append(tag);
                    urls++;
                    i = end;
                }
                else { sb.Append(input[i]); i++; }
            }
            return sb.ToString();
        }

        private static bool TryMatchUriScheme(string s, int start, out int slen, out int sepEnd)
        {
            slen = 0; sepEnd = 0;
            if (start >= s.Length || !IsAsciiAlpha(s[start])) return false;
            int k = 1;
            while (start + k < s.Length && k < 32 && IsSchemeChar(s[start + k])) k++;
            int pos = start + k;
            if (!TryMatchEncoded(s, ref pos, ":", "%3a", "%253a")) return false;
            if (!TryMatchEncoded(s, ref pos, "/", "%2f", "%252f")) return false;
            if (!TryMatchEncoded(s, ref pos, "/", "%2f", "%252f")) return false;
            slen = k; sepEnd = pos;
            return true;
        }

        private static bool TryMatchEncoded(string s, ref int pos, string a, string b, string c)
        {
            foreach (string pat in new[] { a, b, c })
            {
                if (pos + pat.Length <= s.Length && s.AsSpan(pos, pat.Length).Equals(pat, StringComparison.OrdinalIgnoreCase))
                {
                    pos += pat.Length;
                    return true;
                }
            }
            return false;
        }

        private static int ScanUriEnd(string s, int start)
        {
            int i = start;
            while (i < s.Length)
            {
                char ch = s[i];
                if (char.IsWhiteSpace(ch) || "\"'<>)]};".IndexOf(ch) >= 0) break;
                if (ch == ',')
                {
                    if (i + 1 >= s.Length) break;
                    char nxt = s[i + 1];
                    if (char.IsWhiteSpace(nxt) || "\"')]}".IndexOf(nxt) >= 0) break;
                }
                i++;
            }
            return i;
        }

        private static string RedactKnownTerms(string input, IReadOnlyList<string>? terms, ref int urls, ref int ips)
        {
            if (terms is null || terms.Count == 0) return input;
            var sorted = terms.Where(t => !string.IsNullOrWhiteSpace(t) && t.Trim().Length >= 3)
                .Select(t => t.Trim()).Distinct(StringComparer.Ordinal).OrderByDescending(t => t.Length);
            string cur = input;
            foreach (string term in sorted)
            {
                bool isUrl = term.Contains("://", StringComparison.Ordinal);
                string repl = isUrl ? "[REDACTED_SUB_URL]" : "[REDACTED_NODE_HOST]";
                int hits = 0;
                cur = ReplaceAsciiIgnoreCase(cur, term, repl, ref hits);
                if (hits > 0) { if (isUrl) urls += hits; else ips += hits; }
            }
            return cur;
        }

        private static string UnescapeJsonStrings(string input)
        {
            var sb = new StringBuilder(input.Length);
            for (int i = 0; i < input.Length; i++)
            {
                if (input[i] == '\\' && i + 1 < input.Length)
                {
                    char n = input[i + 1];
                    if (n is '\\' or '/' or '"') { sb.Append(n); i++; continue; }
                    if (n == 't') { sb.Append('\t'); i++; continue; }
                    if (n == 'n') { sb.Append('\n'); i++; continue; }
                    if (n == 'r') { sb.Append('\r'); i++; continue; }
                    if (n == 'u' && i + 5 < input.Length && int.TryParse(input.AsSpan(i + 2, 4), System.Globalization.NumberStyles.HexNumber, null, out int code))
                    {
                        sb.Append((char)code); i += 5; continue;
                    }
                }
                sb.Append(input[i]);
            }
            return sb.ToString();
        }

        private static string PercentDecodeBounded(string input, int rounds)
        {
            string cur = input;
            for (int r = 0; r < rounds; r++)
            {
                string nxt = PercentDecodeOnce(cur);
                if (nxt == cur) break;
                cur = nxt;
            }
            return cur;
        }

        private static string PercentDecodeOnce(string input)
        {
            byte[] bytes = Encoding.UTF8.GetBytes(input);
            var outBytes = new List<byte>(bytes.Length);
            for (int i = 0; i < bytes.Length;)
            {
                if (bytes[i] == (byte)'%' && i + 2 < bytes.Length)
                {
                    int hi = HexVal((char)bytes[i + 1]), lo = HexVal((char)bytes[i + 2]);
                    if (hi >= 0 && lo >= 0)
                    {
                        int v = (hi << 4) | lo;
                        if (v < 0x80 && (v >= 0x20 || v == '\t' || v == '\n'))
                        {
                            outBytes.Add((byte)v); i += 3; continue;
                        }
                    }
                }
                outBytes.Add(bytes[i++]);
            }
            return Encoding.UTF8.GetString(outBytes.ToArray());
        }

        private static string ReplaceAsciiIgnoreCase(string input, string needle, string repl, ref int hits)
        {
            var sb = new StringBuilder(input.Length);
            int pos = 0;
            while (pos < input.Length)
            {
                int idx = input.IndexOf(needle, pos, StringComparison.OrdinalIgnoreCase);
                if (idx < 0) { sb.Append(input, pos, input.Length - pos); break; }
                sb.Append(input, pos, idx - pos).Append(repl);
                hits++;
                pos = idx + needle.Length;
            }
            return sb.ToString();
        }

        private static bool PrevIsIdent(string s, int i) => i > 0 && (IsAsciiAlnum(s[i - 1]) || s[i - 1] == '_');
        private static bool IsSchemeChar(char c) => IsAsciiAlnum(c) || c is '+' or '-' or '.';
        private static bool IsAsciiAlpha(char c) => (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
        private static bool IsAsciiAlnum(char c) => IsAsciiAlpha(c) || (c >= '0' && c <= '9');
        private static int HexVal(char c) => c is >= '0' and <= '9' ? c - '0' : (c is >= 'a' and <= 'f' ? c - 'a' + 10 : (c is >= 'A' and <= 'F' ? c - 'A' + 10 : -1));
    }
}
