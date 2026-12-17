// SPDX-License-Identifier: Apache-2.0

using System;
using System.Text;

namespace Flx.Windows.Shell
{
    /// <summary>Wave 35 parity Auth-header, KV-secret/node-host, and case-insensitive user-path helpers.</summary>
    public static partial class FlxFeedbackSanitizer
    {
        internal static readonly string[] SensitiveKvKeys =
        {
            "encryption_key", "preshared_key", "shared_secret", "client_secret", "session_token",
            "refresh_token", "presharedkey", "access_token", "signing_key", "private_key",
            "credentials", "authorization", "privatekey", "secret_key", "access_key",
            "credential", "auth_token", "set-cookie", "x-api-key", "id_token",
            "password", "api_key", "apikey", "passwd", "secret",
            "cookie", "token", "uuid", "pass", "auth", "pwd", "psk", "jwt", "key"
        };

        internal static readonly string[] NodeHostKvKeys =
        {
            "destination", "proxy_host", "server_name", "peer_host", "hostname",
            "endpoint", "upstream", "address", "server", "remote",
            "target", "dest", "host", "peer", "addr", "sni", "dst"
        };

        private static string RedactAuthHeaders(string input, ref int secrets)
        {
            var sb = new StringBuilder(input.Length);
            int i = 0;
            while (i < input.Length)
            {
                if (!PrevIsIdent(input, i) && TryMatchAuthPrefix(input, i, out int valStart))
                {
                    int end = ScanValueEnd(input, valStart);
                    string val = input[valStart..end];
                    if (val.Length > 0 && !IsStrictPlaceholder(val))
                    {
                        sb.Append("[REDACTED_AUTH]");
                        secrets++;
                        i = end;
                        continue;
                    }
                }
                sb.Append(input[i]);
                i++;
            }
            return sb.ToString();
        }

        private static bool HasUnredactedAuthHeader(string input)
        {
            for (int i = 0; i < input.Length; i++)
            {
                if (!PrevIsIdent(input, i) && TryMatchAuthPrefix(input, i, out int valStart))
                {
                    int end = ScanValueEnd(input, valStart);
                    string val = input[valStart..end];
                    if (val.Length > 0 && !IsStrictPlaceholder(val)) return true;
                }
            }
            return false;
        }

        private static string RedactSensitiveKv(string input, string[] keys, string tag, ref int counter)
        {
            var sb = new StringBuilder(input.Length);
            int i = 0;
            while (i < input.Length)
            {
                if (!PrevIsIdent(input, i) && TryMatchKvPrefix(input, i, keys, out int klen, out int sepEnd))
                {
                    int valEnd = ScanKvValueEnd(input, sepEnd);
                    string raw = input[sepEnd..valEnd].Trim().Trim('"', '\'');
                    if (raw.Length > 0 && !IsStrictPlaceholder(raw))
                    {
                        sb.Append(input, i, klen).Append('=').Append(tag);
                        counter++;
                        i = valEnd;
                        continue;
                    }
                }
                sb.Append(input[i]);
                i++;
            }
            return sb.ToString();
        }

        private static bool HasUnredactedSensitiveKv(string input)
        {
            foreach (string[] keySet in new[] { SensitiveKvKeys, NodeHostKvKeys })
            {
                for (int i = 0; i < input.Length; i++)
                {
                    if (!PrevIsIdent(input, i) && TryMatchKvPrefix(input, i, keySet, out _, out int sepEnd))
                    {
                        int valEnd = ScanKvValueEnd(input, sepEnd);
                        string raw = input[sepEnd..valEnd].Trim().Trim('"', '\'');
                        if (raw.Length > 0 && !IsStrictPlaceholder(raw)) return true;
                    }
                }
            }
            return false;
        }

        private static string RedactPaths(string input, ref int paths)
        {
            var sb = new StringBuilder(input.Length);
            int i = 0;
            while (i < input.Length)
            {
                int plen = MatchUserDirPrefixLen(input, i);
                if (plen > 0)
                {
                    string prefix = input.Substring(i, plen);
                    int after = i + plen;
                    if (input.AsSpan(after).StartsWith("[REDACTED_USER]", StringComparison.Ordinal))
                    {
                        sb.Append(prefix).Append("[REDACTED_USER]");
                        i = after + 15;
                        continue;
                    }
                    int uEnd = after;
                    while (uEnd < input.Length && !char.IsWhiteSpace(input[uEnd]) && "/\\\"',;)]}".IndexOf(input[uEnd]) < 0)
                    {
                        uEnd++;
                    }
                    sb.Append(prefix);
                    if (uEnd > after) { sb.Append("[REDACTED_USER]"); paths++; i = uEnd; }
                    else { i = after; }
                    continue;
                }
                sb.Append(input[i]);
                i++;
            }
            return sb.ToString();
        }

        private static bool HasUnredactedUserPath(string input)
        {
            int i = 0;
            while (i < input.Length)
            {
                int plen = MatchUserDirPrefixLen(input, i);
                if (plen > 0)
                {
                    int after = i + plen;
                    if (input.AsSpan(after).StartsWith("[REDACTED_USER]", StringComparison.Ordinal)) { i = after + 15; continue; }
                    return true;
                }
                i++;
            }
            return false;
        }

        private static bool TryMatchAuthPrefix(string s, int i, out int valStart)
        {
            valStart = 0;
            int baseLen = s.AsSpan(i).StartsWith("bearer", StringComparison.OrdinalIgnoreCase) ? 6
                : (s.AsSpan(i).StartsWith("basic", StringComparison.OrdinalIgnoreCase) ? 5 : 0);
            if (baseLen == 0) return false;
            int p = i + baseLen;
            while (p < s.Length && (s[p] == ' ' || s[p] == '\t')) p++;
            if (p == i + baseLen) return false;
            valStart = p;
            return true;
        }

        private static bool TryMatchKvPrefix(string s, int i, string[] keys, out int klen, out int sepEnd)
        {
            klen = 0; sepEnd = 0;
            foreach (string key in keys)
            {
                if (s.AsSpan(i).StartsWith(key, StringComparison.OrdinalIgnoreCase))
                {
                    int p = i + key.Length;
                    if (p < s.Length && (s[p] == '"' || s[p] == '\'')) p++;
                    while (p < s.Length && (s[p] == ' ' || s[p] == '\t')) p++;
                    if (p < s.Length && (s[p] == '=' || s[p] == ':'))
                    {
                        p++;
                        while (p < s.Length && (s[p] == ' ' || s[p] == '\t')) p++;
                        klen = key.Length; sepEnd = p;
                        return true;
                    }
                }
            }
            return false;
        }

        private static int ScanKvValueEnd(string s, int start)
        {
            if (start < s.Length && (s[start] == '"' || s[start] == '\''))
            {
                int close = s.IndexOf(s[start], start + 1);
                return close >= 0 ? close + 1 : s.Length;
            }
            return ScanValueEnd(s, start);
        }

        private static int ScanValueEnd(string s, int start)
        {
            int i = start, depth = 0;
            while (i < s.Length)
            {
                char ch = s[i];
                if (ch == '[') depth++;
                else if (ch == ']') { if (depth == 0) break; depth--; }
                else if (char.IsWhiteSpace(ch) || ",;&\"')}".IndexOf(ch) >= 0) break;
                i++;
            }
            return i;
        }

        private static int MatchUserDirPrefixLen(string s, int i)
        {
            var span = s.AsSpan(i);
            if (span.StartsWith("/users/", StringComparison.OrdinalIgnoreCase)) return 7;
            if (span.StartsWith("/home/", StringComparison.OrdinalIgnoreCase)) return 6;
            if (span.Length >= 11 && IsAsciiAlpha(span[0]) && span[1] == ':' && span[2..11].Equals("\\\\users\\\\", StringComparison.OrdinalIgnoreCase)) return 11;
            if (span.Length >= 9 && IsAsciiAlpha(span[0]) && span[1] == ':' && (span[2..9].Equals("\\users\\", StringComparison.OrdinalIgnoreCase) || span[2..9].Equals("/users/", StringComparison.OrdinalIgnoreCase))) return 9;
            return 0;
        }
    }
}
