// SPDX-License-Identifier: Apache-2.0

/**
 * HarmonyOS NEXT Wave 35 parity sanitizer core (URI/PEM/known-terms/unescape/percentDecode).
 */

export const MAX_SANITIZE_INPUT_CHARS = 8192;

export interface RedactionCounters {
  urls: number;
  secrets: number;
  paths: number;
  ips: number;
}

export function isAsciiAlpha(ch: string): boolean {
  const c = ch.charCodeAt(0);
  return (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
}

export function isAsciiAlnum(ch: string): boolean {
  const c = ch.charCodeAt(0);
  return isAsciiAlpha(ch) || (c >= 48 && c <= 57);
}

function isSchemeChar(ch: string): boolean {
  return isAsciiAlnum(ch) || ch === '+' || ch === '-' || ch === '.';
}

function hexVal(c: number): number {
  if (c >= 48 && c <= 57) return c - 48;
  if (c >= 97 && c <= 102) return c - 97 + 10;
  if (c >= 65 && c <= 70) return c - 65 + 10;
  return -1;
}

export function stripControlCharsBounded(input: string, maxChars: number): string {
  let out = '';
  const limit = maxChars * 2;
  let seen = 0;
  let kept = 0;
  for (let i = 0; i < input.length && seen < limit && kept < maxChars; ) {
    const cp = input.codePointAt(i) ?? 0;
    const step = cp > 0xFFFF ? 2 : 1;
    seen += 1;
    const isCtrl = cp < 0x20 || (cp >= 0x7F && cp <= 0x9F);
    if (cp === 0x0A || cp === 0x09 || !isCtrl) {
      out += input.slice(i, i + step);
      kept += 1;
    }
    i += step;
  }
  return out;
}

export function unescapeJsonStrings(input: string): string {
  let out = '';
  for (let i = 0; i < input.length; i++) {
    const ch = input.charAt(i);
    if (ch === '\\' && i + 1 < input.length) {
      const n = input.charAt(i + 1);
      if (n === '\\' || n === '/' || n === '"') { out += n; i += 1; continue; }
      if (n === 't') { out += '\t'; i += 1; continue; }
      if (n === 'n') { out += '\n'; i += 1; continue; }
      if (n === 'r') { out += '\r'; i += 1; continue; }
      if (n === 'u' && i + 5 < input.length) {
        const hx = input.slice(i + 2, i + 6);
        if (/^[0-9a-fA-F]{4}$/.test(hx)) {
          out += String.fromCharCode(parseInt(hx, 16));
          i += 5;
          continue;
        }
      }
    }
    out += ch;
  }
  return out;
}

function percentDecodeOnce(input: string): string {
  let out = '';
  for (let i = 0; i < input.length; ) {
    if (input.charAt(i) === '%' && i + 2 < input.length) {
      const hi = hexVal(input.charCodeAt(i + 1));
      const lo = hexVal(input.charCodeAt(i + 2));
      if (hi >= 0 && lo >= 0) {
        const v = (hi << 4) | lo;
        if (v < 0x80 && (v >= 0x20 || v === 0x09 || v === 0x0A)) {
          out += String.fromCharCode(v);
          i += 3;
          continue;
        }
      }
    }
    out += input.charAt(i);
    i += 1;
  }
  return out;
}

export function percentDecodeBounded(input: string, rounds: number = 2): string {
  let cur = input;
  for (let r = 0; r < rounds; r++) {
    const nxt = percentDecodeOnce(cur);
    if (nxt === cur) break;
    cur = nxt;
  }
  return cur;
}

export function redactPemBlocks(input: string, counters: RedactionCounters): string {
  const low = input.toLowerCase();
  let out = '';
  let pos = 0;
  while (pos < input.length) {
    const start = low.indexOf('-----begin ', pos);
    if (start < 0) { out += input.slice(pos); break; }
    out += input.slice(pos, start);
    const endM = low.indexOf('-----end ', start);
    if (endM >= 0) {
      const tail = endM + 9;
      const nl = input.indexOf('-----\n', tail);
      const plain = input.indexOf('-----', tail);
      pos = nl >= 0 ? nl + 6 : (plain >= 0 ? plain + 5 : input.length);
    } else {
      pos = input.length;
    }
    out += '[REDACTED_PRIVATE_KEY]';
    counters.secrets += 1;
  }
  return out;
}

function matchEncoded(low: string, pos: number, opts: ReadonlyArray<string>): number {
  for (let k = 0; k < opts.length; k++) {
    if (low.startsWith(opts[k], pos)) return opts[k].length;
  }
  return 0;
}

function matchUriScheme(s: string, low: string, start: number): [number, number] | null {
  if (start >= s.length || !isAsciiAlpha(s.charAt(start))) return null;
  let slen = 1;
  while (start + slen < s.length && slen < 32 && isSchemeChar(s.charAt(start + slen))) slen += 1;
  let pos = start + slen;
  const d1 = matchEncoded(low, pos, [':', '%3a', '%253a']);
  if (d1 === 0) return null;
  pos += d1;
  const d2 = matchEncoded(low, pos, ['/', '%2f', '%252f']);
  if (d2 === 0) return null;
  pos += d2;
  const d3 = matchEncoded(low, pos, ['/', '%2f', '%252f']);
  if (d3 === 0) return null;
  return [slen, pos + d3];
}

function scanUriEnd(s: string, start: number): number {
  let i = start;
  while (i < s.length) {
    const ch = s.charAt(i);
    if (/\s/.test(ch) || `"'<>)]};`.indexOf(ch) >= 0) break;
    if (ch === ',') {
      if (i + 1 >= s.length) break;
      const nxt = s.charAt(i + 1);
      if (/\s/.test(nxt) || `"')]}]`.indexOf(nxt) >= 0) break;
    }
    i += 1;
  }
  return i;
}

export function redactUrlsAndProxyUris(input: string, counters: RedactionCounters): string {
  const low = input.toLowerCase();
  let out = '';
  let i = 0;
  while (i < input.length) {
    const prevScheme = i > 0 && isSchemeChar(input.charAt(i - 1));
    const m = prevScheme ? null : matchUriScheme(input, low, i);
    if (m !== null) {
      const end = scanUriEnd(input, m[1]);
      const scheme = low.slice(i, i + m[0]);
      const dec = percentDecodeBounded(input.slice(i, end), 2).toLowerCase();
      const isHttp = scheme === 'http' || scheme === 'https';
      let tag = '[REDACTED_URL]';
      if (!isHttp) tag = '[REDACTED_PROXY_URI]';
      else if (dec.includes('token=') || dec.includes('secret=') || dec.includes('subscribe') || dec.includes('/sub') || dec.includes('@')) {
        tag = '[REDACTED_SUB_URL]';
      }
      out += tag;
      counters.urls += 1;
      i = end;
    } else {
      out += input.charAt(i);
      i += 1;
    }
  }
  return out;
}

function replaceAsciiIgnoreCase(input: string, needle: string, repl: string): [string, number] {
  const lowIn = input.toLowerCase();
  const lowN = needle.toLowerCase();
  if (lowIn.length !== input.length || lowN.length === 0) {
    const parts = input.split(needle);
    return parts.length > 1 ? [parts.join(repl), parts.length - 1] : [input, 0];
  }
  let out = '';
  let pos = 0;
  let hits = 0;
  while (pos < input.length) {
    const idx = lowIn.indexOf(lowN, pos);
    if (idx < 0) { out += input.slice(pos); break; }
    out += input.slice(pos, idx) + repl;
    hits += 1;
    pos = idx + lowN.length;
  }
  return [out, hits];
}

export function redactKnownTerms(input: string, terms: ReadonlyArray<string>, counters: RedactionCounters): string {
  const sorted = terms.map((t) => t.trim()).filter((t) => t.length >= 3).sort((a, b) => b.length - a.length);
  let cur = input;
  for (let i = 0; i < sorted.length; i++) {
    const term = sorted[i];
    const isUrl = term.includes('://');
    const res = replaceAsciiIgnoreCase(cur, term, isUrl ? '[REDACTED_SUB_URL]' : '[REDACTED_NODE_HOST]');
    cur = res[0];
    if (res[1] > 0) {
      if (isUrl) counters.urls += res[1];
      else counters.ips += res[1];
    }
  }
  return cur;
}
