// SPDX-License-Identifier: Apache-2.0

/**
 * HarmonyOS NEXT Wave 35 parity token/IPv4/IPv6/host/key/JWT/UUID redactors,
 * fail-closed `verifyClean`, true UTF-8 byte counter, content FNV-64 hash, and URL safe cap.
 */

import type { RedactionCounters } from './FlxFeedbackSanitizerCore';
import {
  isAsciiAlpha,
  isAsciiAlnum,
  percentDecodeBounded,
  unescapeJsonStrings
} from './FlxFeedbackSanitizerCore';
import {
  hasUnredactedAuthHeader,
  hasUnredactedSensitiveKv,
  hasUnredactedUserPath,
  isStrictPlaceholder
} from './FlxFeedbackSanitizerKv';

const SECRET_TOKEN_PREFIXES: ReadonlyArray<string> = [
  'ghp_', 'gho_', 'ghu_', 'ghs_', 'github_pat_', 'sk-', 'xoxb-', 'xoxp-', 'AKIA'
];

const COMMON_TLDS: ReadonlySet<string> = new Set([
  'com', 'net', 'org', 'io', 'co', 'edu', 'gov', 'mil', 'int', 'info', 'biz', 'name',
  'pro', 'xyz', 'top', 'vip', 'icu', 'club', 'site', 'online', 'store', 'tech', 'app',
  'dev', 'cloud', 'network', 'systems', 'services', 'link', 'click', 'one', 'me', 'tv',
  'cc', 'gg', 'ai', 'ws', 'pw', 'to', 'in', 'cn', 'hk', 'tw', 'jp', 'kr', 'sg', 'us',
  'uk', 'de', 'fr', 'nl', 'ca', 'au', 'ru', 'eu', 'ch', 'se', 'it', 'es', 'pl', 'br',
  'tr', 'id', 'vn', 'th', 'my', 'ph', 'nz', 'ie', 'at', 'be', 'dk', 'fi', 'no', 'cz',
  'pt', 'mx', 'ar', 'cl', 'za', 'il', 'ae', 'sa', 'example', 'local', 'localhost',
  'internal', 'lan', 'home', 'corp', 'intranet', 'private', 'arpa', 'onion', 'test',
  'invalid', 'mesh'
]);

const SAFE_FILE_EXTS: ReadonlySet<string> = new Set([
  'rs', 'json', 'jsonl', 'toml', 'yaml', 'yml', 'txt', 'md', 'log', 'sock', 'token', 'bak',
  'tmp', 'lock', 'py', 'js', 'ts', 'swift', 'cpp', 'java', 'css', 'html', 'xml', 'csv',
  'ini', 'cfg', 'conf', 'exe', 'dmg', 'pkg', 'deb', 'rpm', 'zip', 'tar', 'gz', 'png',
  'jpg', 'svg', 'pdf', 'so', 'dylib', 'dll'
]);

export { isStrictPlaceholder } from './FlxFeedbackSanitizerKv';

export function utf8ByteLength(s: string): number {
  let bytes = 0;
  for (let i = 0; i < s.length; i++) {
    const code = s.charCodeAt(i);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xD800 && code <= 0xDBFF && i + 1 < s.length) {
      const next = s.charCodeAt(i + 1);
      if (next >= 0xDC00 && next <= 0xDFFF) { bytes += 4; i += 1; }
      else bytes += 3;
    } else bytes += 3;
  }
  return bytes;
}

export function computeFnv64Hex(seed: string): string {
  let h: bigint = 0xcbf29ce484222325n;
  const prime: bigint = 0x100000001b3n;
  const mask: bigint = 0xffffffffffffffffn;
  for (let i = 0; i < seed.length; ) {
    const cp = seed.codePointAt(i) ?? 0;
    i += cp > 0xFFFF ? 2 : 1;
    const bytes: number[] = cp < 0x80 ? [cp]
      : cp < 0x800 ? [0xC0 | (cp >> 6), 0x80 | (cp & 0x3F)]
        : cp < 0x10000 ? [0xE0 | (cp >> 12), 0x80 | ((cp >> 6) & 0x3F), 0x80 | (cp & 0x3F)]
          : [0xF0 | (cp >> 18), 0x80 | ((cp >> 12) & 0x3F), 0x80 | ((cp >> 6) & 0x3F), 0x80 | (cp & 0x3F)];
    for (let k = 0; k < bytes.length; k++) {
      h = ((h ^ BigInt(bytes[k])) * prime) & mask;
    }
  }
  return h.toString(16).padStart(16, '0');
}

export function truncateCodePoints(s: string, maxCp: number): string {
  if (maxCp <= 0 || s.length === 0) return '';
  let out = '';
  let count = 0;
  for (let i = 0; i < s.length && count < maxCp; ) {
    const cp = s.codePointAt(i) ?? 0;
    const step = cp > 0xFFFF ? 2 : 1;
    out += s.slice(i, i + step);
    i += step;
    count += 1;
  }
  return out;
}

export function trimTrailingIncompletePercent(url: string, maxLen: number): string {
  if (url.length <= maxLen) return url;
  let clipped = url.slice(0, maxLen);
  while (clipped.endsWith('%') || (clipped.length >= 2 && clipped.charAt(clipped.length - 2) === '%')) {
    clipped = clipped.slice(0, -1);
  }
  return clipped;
}

function hasSecretTokenPrefix(tok: string): boolean {
  for (let i = 0; i < SECRET_TOKEN_PREFIXES.length; i++) {
    const p = SECRET_TOKEN_PREFIXES[i];
    if (tok.startsWith(p) && tok.length >= p.length + 6) return true;
  }
  return false;
}

function isB64UrlChar(c: number): boolean {
  return (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || (c >= 48 && c <= 57)
    || c === 43 || c === 47 || c === 45 || c === 95;
}

export function isWgBase64Key(tok: string): boolean {
  if (tok.length === 44 && tok.charAt(43) === '=') {
    for (let i = 0; i < 43; i++) if (!isB64UrlChar(tok.charCodeAt(i))) return false;
    return true;
  }
  if (tok.length === 43) {
    let hasDashUnder = false;
    let hasUp = false;
    let hasLo = false;
    for (let i = 0; i < 43; i++) {
      const c = tok.charCodeAt(i);
      if (!isB64UrlChar(c)) return false;
      if (c === 45 || c === 95) hasDashUnder = true;
      if (c >= 65 && c <= 90) hasUp = true;
      if (c >= 97 && c <= 122) hasLo = true;
    }
    return !hasDashUnder || (hasUp && hasLo);
  }
  return false;
}

export function isJwtToken(tok: string): boolean {
  if (!tok.startsWith('eyJ') || tok.length < 30) return false;
  const parts = tok.split('.');
  return parts.length === 3 && parts[0].length >= 10 && parts[1].length >= 10 && parts[2].length >= 6;
}

export function isUuidToken(tok: string): boolean {
  return /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/.test(tok);
}

function parseIpv4(host: string): number[] | null {
  const parts = host.split('.');
  if (parts.length !== 4) return null;
  const out: number[] = [];
  for (let i = 0; i < 4; i++) {
    if (!/^[0-9]{1,3}$/.test(parts[i])) return null;
    const v = parseInt(parts[i], 10);
    if (v > 255) return null;
    out.push(v);
  }
  return out;
}

export function isNonLoopbackIpv4(tok: string): boolean {
  let base = tok;
  const slash = tok.indexOf('/');
  if (slash >= 0) {
    const mask = tok.slice(slash + 1).replace(/\.+$/, '');
    if (!/^[0-9]{1,2}$/.test(mask) || parseInt(mask, 10) > 32) return false;
    base = tok.slice(0, slash);
  } else {
    const colon = tok.indexOf(':');
    if (colon >= 0) base = tok.slice(0, colon);
  }
  const octs = parseIpv4(base.replace(/\.+$/, ''));
  if (!octs) return false;
  return octs[0] !== 127 && !(octs[0] === 0 && octs[1] === 0 && octs[2] === 0 && octs[3] === 0);
}

function isValidIpv6Groups(s: string): number[] | null {
  if (!s.includes(':') || s.length < 2 || s.length > 45) return null;
  const halves = s.split('::');
  if (halves.length > 2) return null;
  const parsePart = (p: string): number[] | null => {
    if (p.length === 0) return [];
    const segs = p.split(':');
    const out: number[] = [];
    for (let i = 0; i < segs.length; i++) {
      if (!/^[0-9a-fA-F]{1,4}$/.test(segs[i])) return null;
      out.push(parseInt(segs[i], 16));
    }
    return out;
  };
  const left = parsePart(halves[0]);
  if (!left) return null;
  if (halves.length === 1) return left.length === 8 ? left : null;
  const right = parsePart(halves[1]);
  if (!right || left.length + right.length >= 8) return null;
  const zeros = new Array<number>(8 - left.length - right.length).fill(0);
  return [...left, ...zeros, ...right];
}

export function isNonLoopbackIpv6(tok: string): boolean {
  let cand = tok;
  if (tok.startsWith('[')) {
    const close = tok.indexOf(']');
    if (close <= 1) return false;
    cand = tok.slice(1, close);
  } else if (tok.includes('/')) {
    const slash = tok.indexOf('/');
    const mask = tok.slice(slash + 1).replace(/\.+$/, '');
    if (!/^[0-9]{1,3}$/.test(mask) || parseInt(mask, 10) > 128) return false;
    cand = tok.slice(0, slash);
  }
  const zone = cand.indexOf('%');
  if (zone >= 0) cand = cand.slice(0, zone);
  cand = cand.replace(/\.+$/, '');
  const g = isValidIpv6Groups(cand);
  if (!g) return false;
  const allZero = g.every((v) => v === 0);
  const loopback = g.slice(0, 7).every((v) => v === 0) && g[7] === 1;
  return !allZero && !loopback;
}

function isValidHostnameLabels(host: string): boolean {
  if (!host.includes('.')) return false;
  let hasAlpha = false;
  for (let i = 0; i < host.length; i++) if (isAsciiAlpha(host.charAt(i))) { hasAlpha = true; break; }
  if (!hasAlpha) return false;
  const labels = host.split('.');
  if (labels.length < 2) return false;
  for (let i = 0; i < labels.length; i++) {
    const l = labels[i];
    if (l.length === 0 || l.length > 63 || !isAsciiAlnum(l.charAt(0)) || !isAsciiAlnum(l.charAt(l.length - 1))) return false;
    for (let j = 0; j < l.length; j++) if (!isAsciiAlnum(l.charAt(j)) && l.charAt(j) !== '-') return false;
  }
  const last = labels[labels.length - 1];
  if (last.length < 2) return false;
  for (let i = 0; i < last.length; i++) if (!isAsciiAlpha(last.charAt(i))) return false;
  return true;
}

export function isNonLoopbackHostPort(tok: string): boolean {
  const colon = tok.lastIndexOf(':');
  if (colon <= 0) return false;
  const pStr = tok.slice(colon + 1).replace(/\.+$/, '');
  if (!/^[0-9]{1,5}$/.test(pStr)) return false;
  const port = parseInt(pStr, 10);
  const host = tok.slice(0, colon).replace(/\.+$/, '');
  if (port <= 0 || port > 65535 || host.length === 0 || host.toLowerCase() === 'localhost' || host === '127.0.0.1') return false;
  const tld = host.slice(host.lastIndexOf('.') + 1).toLowerCase();
  if (SAFE_FILE_EXTS.has(tld)) return false;
  return isValidHostnameLabels(host);
}

export function isBareNonLoopbackHostname(tok: string): boolean {
  const host = tok.replace(/\.+$/, '');
  if (host.length < 4 || host.length > 253 || host.toLowerCase() === 'localhost') return false;
  if (!isValidHostnameLabels(host)) return false;
  const labels = host.split('.');
  const tld = labels[labels.length - 1].toLowerCase();
  if (SAFE_FILE_EXTS.has(tld)) return false;
  if (COMMON_TLDS.has(tld)) return true;
  return labels.length >= 3 && tld.length >= 2 && tld.length <= 12 && /^[a-z]+$/.test(tld);
}

function transformAtomic(tok: string, counters: RedactionCounters): string {
  const clean = tok.replace(/\.+$/, '');
  if (isStrictPlaceholder(clean)) return tok;
  if (hasSecretTokenPrefix(clean) || isJwtToken(clean)) { counters.secrets += 1; return '[REDACTED_TOKEN]'; }
  if (isWgBase64Key(clean)) { counters.secrets += 1; return '[REDACTED_WG_KEY]'; }
  if (isUuidToken(clean)) { counters.secrets += 1; return '[REDACTED_UUID]'; }
  if (isNonLoopbackIpv4(tok)) { counters.ips += 1; return '[REDACTED_IP]'; }
  if (isNonLoopbackIpv6(tok)) { counters.ips += 1; return '[REDACTED_IPV6]'; }
  if (isNonLoopbackHostPort(tok)) { counters.ips += 1; return '[REDACTED_HOST_PORT]'; }
  if (isBareNonLoopbackHostname(tok)) { counters.ips += 1; return '[REDACTED_HOST]'; }
  return tok;
}

function transformToken(tok: string, counters: RedactionCounters): string {
  let out = '';
  let rest = tok;
  while (true) {
    const dotTrim = rest.replace(/\.+$/, '');
    if (isStrictPlaceholder(dotTrim) || isWgBase64Key(dotTrim)) {
      out += transformAtomic(rest, counters);
      break;
    }
    const eq = rest.indexOf('=');
    if (eq >= 0) {
      out += transformAtomic(rest.slice(0, eq), counters) + '=';
      rest = rest.slice(eq + 1);
    } else {
      out += transformAtomic(rest, counters);
      break;
    }
  }
  return out;
}

export function redactTokensIpsAndHosts(input: string, counters: RedactionCounters): string {
  let out = '';
  let buf = '';
  for (let i = 0; i < input.length; i++) {
    const ch = input.charAt(i);
    if (/\s/.test(ch) || ch.charCodeAt(0) >= 128 || `"',;&(){}<>`.indexOf(ch) >= 0) {
      if (buf.length > 0) { out += transformToken(buf, counters); buf = ''; }
      out += ch;
    } else buf += ch;
  }
  if (buf.length > 0) out += transformToken(buf, counters);
  return out;
}

function verifyAtomic(rawSeg: string): string | null {
  let seg = rawSeg.replace(/^["',;(){}<>]+|["',;(){}<>]+$/g, '');
  if (seg.length === 0 || isStrictPlaceholder(seg.replace(/\.+$/, ''))) return null;
  if (seg.startsWith('[REDACTED_')) {
    const close = seg.indexOf(']');
    if (close > 0 && isStrictPlaceholder(seg.slice(0, close + 1))) seg = seg.slice(close + 1);
  }
  if (seg.length === 0) return null;
  if (isNonLoopbackIpv6(seg)) return 'unredacted IPv6 detected';
  const tok = seg.replace(/^\[+|\]+$/g, '');
  if (tok.length === 0) return null;
  const clean = tok.replace(/\.+$/, '');
  if (isNonLoopbackIpv4(tok) || isNonLoopbackIpv6(tok)) return 'unredacted IP or CIDR detected';
  if (isNonLoopbackHostPort(tok) || isBareNonLoopbackHostname(tok)) return 'unredacted hostname detected';
  if (hasSecretTokenPrefix(clean) || isWgBase64Key(clean) || isJwtToken(clean) || isUuidToken(clean)) {
    return 'unredacted key, UUID, or secret token detected';
  }
  return null;
}

function verifyTokenChain(rawTok: string): string | null {
  let rest = rawTok.replace(/^["',;(){}<>]+|["',;(){}<>]+$/g, '');
  while (rest.length > 0) {
    const dotTrim = rest.replace(/\.+$/, '');
    if (isStrictPlaceholder(dotTrim)) return null;
    if (isWgBase64Key(dotTrim)) return 'unredacted WireGuard key detected';
    const eq = rest.indexOf('=');
    if (eq >= 0) {
      const err = verifyAtomic(rest.slice(0, eq));
      if (err !== null) return err;
      rest = rest.slice(eq + 1);
    } else return verifyAtomic(rest);
  }
  return null;
}

function verifySurface(surface: string, knownHosts: ReadonlyArray<string>): string | null {
  const low = surface.toLowerCase();
  if (low.includes('://')) return 'unredacted URI scheme detected';
  if (low.includes('?token=') || low.includes('&token=')) return 'unredacted query token parameter detected';
  if (low.includes('-----begin ')) return 'unredacted PEM key block detected';
  if (hasUnredactedAuthHeader(surface)) return 'unredacted Bearer/Basic auth detected';
  if (hasUnredactedSensitiveKv(surface)) return 'unredacted sensitive key-value detected';
  if (hasUnredactedUserPath(surface)) return 'unredacted local user home path detected';
  for (let i = 0; i < knownHosts.length; i++) {
    const t = knownHosts[i].trim();
    if (t.length >= 4 && low.includes(t.toLowerCase())) return 'known sensitive term remained in payload';
  }
  let buf = '';
  for (let i = 0; i <= surface.length; i++) {
    const sep = i === surface.length || /\s/.test(surface.charAt(i)) || surface.charCodeAt(i) >= 128 || `"',;&`.indexOf(surface.charAt(i)) >= 0;
    if (sep) {
      if (buf.length > 0) { const err = verifyTokenChain(buf); if (err !== null) return err; buf = ''; }
    } else buf += surface.charAt(i);
  }
  return null;
}

export function verifyClean(serialized: string, knownHosts: ReadonlyArray<string> = []): string | null {
  const unescaped = unescapeJsonStrings(serialized);
  const decoded = percentDecodeBounded(unescaped, 2);
  const err = verifySurface(unescaped, knownHosts);
  if (err !== null) return err;
  if (decoded !== unescaped) return verifySurface(decoded, knownHosts);
  return null;
}
