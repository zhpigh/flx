// SPDX-License-Identifier: Apache-2.0

/**
 * HarmonyOS NEXT Wave 35 parity Auth-header, KV-secret/node-host, and user-path helpers.
 */

import type { RedactionCounters } from './FlxFeedbackSanitizerCore';
import { isAsciiAlpha, isAsciiAlnum } from './FlxFeedbackSanitizerCore';

export const SENSITIVE_KV_KEYS: ReadonlyArray<string> = [
  'encryption_key', 'preshared_key', 'shared_secret', 'client_secret', 'session_token',
  'refresh_token', 'presharedkey', 'access_token', 'signing_key', 'private_key',
  'credentials', 'authorization', 'privatekey', 'secret_key', 'access_key',
  'credential', 'auth_token', 'set-cookie', 'x-api-key', 'id_token',
  'password', 'api_key', 'apikey', 'passwd', 'secret',
  'cookie', 'token', 'uuid', 'pass', 'auth', 'pwd', 'psk', 'jwt', 'key'
];

export const NODE_HOST_KV_KEYS: ReadonlyArray<string> = [
  'destination', 'proxy_host', 'server_name', 'peer_host', 'hostname',
  'endpoint', 'upstream', 'address', 'server', 'remote',
  'target', 'dest', 'host', 'peer', 'addr', 'sni', 'dst'
];

export function isStrictPlaceholder(s: string): boolean {
  if (!s.startsWith('[REDACTED_') || !s.endsWith(']') || s.length <= 11) return false;
  const inner = s.slice(10, -1);
  let hasUpper = false;
  for (let i = 0; i < inner.length; i++) {
    const c = inner.charCodeAt(i);
    if (c >= 65 && c <= 90) hasUpper = true;
    else if (!((c >= 48 && c <= 57) || c === 95)) return false;
  }
  return hasUpper;
}

function prevIsIdent(s: string, i: number): boolean {
  return i > 0 && (isAsciiAlnum(s.charAt(i - 1)) || s.charAt(i - 1) === '_');
}

function scanValueEnd(s: string, start: number): number {
  let i = start;
  let depth = 0;
  while (i < s.length) {
    const ch = s.charAt(i);
    if (ch === '[') depth += 1;
    else if (ch === ']') { if (depth === 0) break; depth -= 1; }
    else if (/\s/.test(ch) || `,;&"')}`.indexOf(ch) >= 0) break;
    i += 1;
  }
  return i;
}

function scanKvValueEnd(s: string, start: number): number {
  if (start < s.length && (s.charAt(start) === '"' || s.charAt(start) === '\'')) {
    const close = s.indexOf(s.charAt(start), start + 1);
    return close >= 0 ? close + 1 : s.length;
  }
  return scanValueEnd(s, start);
}

function matchAuthPrefix(low: string, i: number): number {
  let base = 0;
  if (low.startsWith('bearer', i)) base = 6;
  else if (low.startsWith('basic', i)) base = 5;
  else return -1;
  let p = i + base;
  while (p < low.length && (low.charAt(p) === ' ' || low.charAt(p) === '\t')) p += 1;
  return p > i + base ? p : -1;
}

function matchKvPrefix(low: string, i: number, keys: ReadonlyArray<string>): [number, number] | null {
  for (let k = 0; k < keys.length; k++) {
    const key = keys[k];
    if (low.startsWith(key, i)) {
      let p = i + key.length;
      if (p < low.length && (low.charAt(p) === '"' || low.charAt(p) === '\'')) p += 1;
      while (p < low.length && (low.charAt(p) === ' ' || low.charAt(p) === '\t')) p += 1;
      if (p < low.length && (low.charAt(p) === '=' || low.charAt(p) === ':')) {
        p += 1;
        while (p < low.length && (low.charAt(p) === ' ' || low.charAt(p) === '\t')) p += 1;
        return [key.length, p];
      }
    }
  }
  return null;
}

export function redactAuthHeaders(input: string, counters: RedactionCounters): string {
  const low = input.toLowerCase();
  let out = '';
  let i = 0;
  while (i < input.length) {
    if (!prevIsIdent(input, i)) {
      const vs = matchAuthPrefix(low, i);
      if (vs >= 0) {
        const end = scanValueEnd(input, vs);
        const val = input.slice(vs, end);
        if (val.length > 0 && !isStrictPlaceholder(val)) {
          out += '[REDACTED_AUTH]';
          counters.secrets += 1;
          i = end;
          continue;
        }
      }
    }
    out += input.charAt(i);
    i += 1;
  }
  return out;
}

export function hasUnredactedAuthHeader(input: string): boolean {
  const low = input.toLowerCase();
  for (let i = 0; i < input.length; i++) {
    if (!prevIsIdent(input, i)) {
      const vs = matchAuthPrefix(low, i);
      if (vs >= 0) {
        const val = input.slice(vs, scanValueEnd(input, vs));
        if (val.length > 0 && !isStrictPlaceholder(val)) return true;
      }
    }
  }
  return false;
}

export function redactSensitiveKv(
  input: string, keys: ReadonlyArray<string>, tag: string, isSecret: boolean, counters: RedactionCounters
): string {
  const low = input.toLowerCase();
  let out = '';
  let i = 0;
  while (i < input.length) {
    if (!prevIsIdent(input, i)) {
      const m = matchKvPrefix(low, i, keys);
      if (m !== null) {
        const valEnd = scanKvValueEnd(input, m[1]);
        const raw = input.slice(m[1], valEnd).trim().replace(/^["']+|["']+$/g, '');
        if (raw.length > 0 && !isStrictPlaceholder(raw)) {
          out += input.slice(i, i + m[0]) + '=' + tag;
          if (isSecret) counters.secrets += 1; else counters.ips += 1;
          i = valEnd;
          continue;
        }
      }
    }
    out += input.charAt(i);
    i += 1;
  }
  return out;
}

export function hasUnredactedSensitiveKv(input: string): boolean {
  const low = input.toLowerCase();
  const sets: ReadonlyArray<ReadonlyArray<string>> = [SENSITIVE_KV_KEYS, NODE_HOST_KV_KEYS];
  for (let s = 0; s < sets.length; s++) {
    for (let i = 0; i < input.length; i++) {
      if (!prevIsIdent(input, i)) {
        const m = matchKvPrefix(low, i, sets[s]);
        if (m !== null) {
          const valEnd = scanKvValueEnd(input, m[1]);
          const raw = input.slice(m[1], valEnd).trim().replace(/^["']+|["']+$/g, '');
          if (raw.length > 0 && !isStrictPlaceholder(raw)) return true;
        }
      }
    }
  }
  return false;
}

function matchUserDirPrefixLen(low: string, i: number): number {
  if (low.startsWith('/users/', i)) return 7;
  if (low.startsWith('/home/', i)) return 6;
  if (i + 11 <= low.length && isAsciiAlpha(low.charAt(i)) && low.charAt(i + 1) === ':' && low.startsWith('\\\\users\\\\', i + 2)) return 11;
  if (i + 9 <= low.length && isAsciiAlpha(low.charAt(i)) && low.charAt(i + 1) === ':' && (low.startsWith('\\users\\', i + 2) || low.startsWith('/users/', i + 2))) return 9;
  return 0;
}

export function redactPaths(input: string, counters: RedactionCounters): string {
  const low = input.toLowerCase();
  let out = '';
  let i = 0;
  while (i < input.length) {
    const plen = matchUserDirPrefixLen(low, i);
    if (plen > 0) {
      const prefix = input.slice(i, i + plen);
      const after = i + plen;
      if (input.startsWith('[REDACTED_USER]', after)) {
        out += prefix + '[REDACTED_USER]';
        i = after + 15;
        continue;
      }
      let uEnd = after;
      while (uEnd < input.length && !/\s/.test(input.charAt(uEnd)) && `/\\"',;)]}`.indexOf(input.charAt(uEnd)) < 0) uEnd += 1;
      out += prefix;
      if (uEnd > after) { out += '[REDACTED_USER]'; counters.paths += 1; i = uEnd; }
      else i = after;
      continue;
    }
    out += input.charAt(i);
    i += 1;
  }
  return out;
}

export function hasUnredactedUserPath(input: string): boolean {
  const low = input.toLowerCase();
  let i = 0;
  while (i < input.length) {
    const plen = matchUserDirPrefixLen(low, i);
    if (plen > 0) {
      const after = i + plen;
      if (input.startsWith('[REDACTED_USER]', after)) { i = after + 15; continue; }
      return true;
    }
    i += 1;
  }
  return false;
}
