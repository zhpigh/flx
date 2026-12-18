// SPDX-License-Identifier: Apache-2.0
/**
 * Shared zero-dependency verification utilities for flx web clients
 * (clients/router-webui and clients/browser-extension):
 *   - Authoritative contracts/rpc-contract-vectors.json validator (anti-mock drift)
 *   - Pure-Node PNG decoder & pixel-diff engine
 *   - Headless Chrome CDP launcher & lifecycle cleanup
 *   - ES2017 comment/string stripper & directory walker
 */

import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import os from 'node:os';
import net from 'node:net';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
export const REPO_ROOT = path.resolve(__dirname, '../..');
export const CONTRACT_VECTORS_PATH = path.join(REPO_ROOT, 'contracts/rpc-contract-vectors.json');
export const CONTRACT_VECTORS = JSON.parse(fs.readFileSync(CONTRACT_VECTORS_PATH, 'utf8'));

export function assertMatchesContractVector(methodName, env) {
  const spec = CONTRACT_VECTORS.rpc_methods && CONTRACT_VECTORS.rpc_methods[methodName];
  assert.ok(spec, `Missing contract vector for RPC method: ${methodName}`);
  for (const field of CONTRACT_VECTORS.envelope_required_fields) {
    assert.ok(Object.prototype.hasOwnProperty.call(env, field), `${methodName} envelope missing required field: ${field}`);
  }
  assert.equal(env.code, spec.expected_code, `${methodName} expected code ${spec.expected_code}, got ${env.code}`);
  for (const key of (spec.required_fact_keys || [])) {
    assert.ok(
      Object.prototype.hasOwnProperty.call(env.facts, key),
      `${methodName} facts missing contract key: ${key}`
    );
  }
  const nestedSpec = spec.required_nested_keys || {};
  for (const [nestedKey, childKeys] of Object.entries(nestedSpec)) {
    const obj = env.facts[nestedKey];
    assert.ok(obj && typeof obj === 'object', `${methodName} facts.${nestedKey} must be an object`);
    for (const ck of childKeys) {
      assert.ok(
        Object.prototype.hasOwnProperty.call(obj, ck),
        `${methodName} facts.${nestedKey} missing contract key: ${ck}`
      );
    }
  }
  if (methodName === 'liquid.status' || methodName === 'liquid.policy') {
    const liq = env.facts.liquid;
    assert.ok(CONTRACT_VECTORS.enums.ShareEgressPolicy.canonical_wire.includes(liq.share_egress));
    assert.ok(CONTRACT_VECTORS.enums.EgressTruth.canonical_wire.includes(liq.end_state_truth));
  }
  if (methodName === 'liquid.route') {
    const dec = env.facts.decision;
    assert.ok(CONTRACT_VECTORS.enums.LiquidRouteKind.canonical_wire.includes(dec.selected_kind));
    assert.ok(CONTRACT_VECTORS.enums.EgressTruth.canonical_wire.includes(dec.end_state_truth));
    assert.ok(CONTRACT_VECTORS.enums.QosClass.canonical_wire.includes(dec.qos_class));
  }
  if (methodName === 'heal.run' && env.facts.report && env.facts.report.winning_tier) {
    assert.ok(CONTRACT_VECTORS.enums.EscalationTier.canonical_wire.includes(env.facts.report.winning_tier));
  }
  if (methodName === 'rules.list') {
    assert.ok(Array.isArray(env.facts.rules), 'rules.list facts.rules must be an array');
    assert.ok(env.facts.node_policies && typeof env.facts.node_policies === 'object', 'rules.list facts.node_policies must be an object');
    assert.ok(Array.isArray(env.facts.service_packs), 'rules.list facts.service_packs must be an array');
    assert.ok(Array.isArray(env.facts.region_groups), 'rules.list facts.region_groups must be an array');
  }
  if (methodName === 'rules.set') {
    assert.ok(Array.isArray(env.facts.rules), 'rules.set facts.rules must be an array');
    assert.ok(env.facts.node_policies && typeof env.facts.node_policies === 'object', 'rules.set facts.node_policies must be an object');
    assert.equal(typeof env.facts.persisted, 'boolean', 'rules.set facts.persisted must be boolean');
  }
  if (methodName === 'rules.test') {
    assert.equal(typeof env.facts.canonical_host, 'string', 'rules.test facts.canonical_host must be string');
    assert.ok(
      CONTRACT_VECTORS.enums.MatchedLayer.canonical_wire.includes(env.facts.matched_layer),
      `rules.test facts.matched_layer invalid: ${env.facts.matched_layer}`
    );
    assert.equal(typeof env.facts.fail_closed, 'boolean', 'rules.test facts.fail_closed must be boolean');
    assert.ok(Array.isArray(env.facts.fallback_candidates), 'rules.test facts.fallback_candidates must be array');
  }
  if (methodName === 'network.recover') {
    assert.equal(typeof env.facts.reason, 'string', 'network.recover facts.reason must be string');
    assert.equal(typeof env.facts.cleared_sessions, 'number', 'network.recover facts.cleared_sessions must be number');
    assert.equal(typeof env.facts.cleared_dns_entries, 'number', 'network.recover facts.cleared_dns_entries must be number');
    assert.equal(typeof env.facts.reset_circuits, 'number', 'network.recover facts.reset_circuits must be number');
    assert.equal(typeof env.facts.cleared_failed_nodes, 'number', 'network.recover facts.cleared_failed_nodes must be number');
    assert.equal(typeof env.facts.tracked_nodes, 'number', 'network.recover facts.tracked_nodes must be number');
    assert.ok(Array.isArray(env.facts.node_health), 'network.recover facts.node_health must be array');
  }
}

/* ==========================================================================
   1:1 Rust rules_store.rs / host.rs Parity Helpers for Mock Daemon Fidelity
   ========================================================================== */

export function extractCanonicalHostStrict(raw) {
  const text = String(raw ?? '').trim();
  if (!text || /[\u0000-\u001F\u007F\s]/.test(text)) {
    return { ok: false, error: 'empty or malformed target host' };
  }
  const schemeIdx = text.indexOf('://');
  const afterScheme = schemeIdx !== -1 ? text.slice(schemeIdx + 3) : text;
  const authority = afterScheme.split(/[/?#]/)[0] || '';
  const atIdx = authority.lastIndexOf('@');
  const hostport = atIdx !== -1 ? authority.slice(atIdx + 1) : authority;
  if (!hostport) return { ok: false, error: 'missing host in target' };

  let host = hostport;
  if (hostport.startsWith('[')) {
    const closeIdx = hostport.indexOf(']');
    if (closeIdx === -1) return { ok: false, error: 'unclosed IPv6 bracket' };
    const after = hostport.slice(closeIdx + 1);
    if (after.startsWith(':')) {
      const portNum = Number(after.slice(1));
      if (!Number.isInteger(portNum) || portNum < 0 || portNum > 65535) {
        return { ok: false, error: 'invalid port after IPv6 bracket' };
      }
    } else if (after.length > 0) {
      return { ok: false, error: 'invalid suffix after IPv6 bracket' };
    }
    host = hostport.slice(1, closeIdx);
  } else if (net.isIP(hostport) !== 0) {
    host = hostport;
  } else {
    const colonIdx = hostport.lastIndexOf(':');
    if (colonIdx !== -1) {
      const h = hostport.slice(0, colonIdx);
      const portStr = hostport.slice(colonIdx + 1);
      const portNum = Number(portStr);
      if (h.includes(':') || !/^\d+$/.test(portStr) || portNum > 65535) {
        return { ok: false, error: 'invalid host:port or unbracketed IPv6 with port' };
      }
      host = h;
    }
  }
  while (host.endsWith('.')) host = host.slice(0, -1);
  if (!host) return { ok: false, error: 'empty canonical host' };
  return { ok: true, host: host.toLowerCase() };
}

function ipToBigInt(ipStr) {
  const family = net.isIP(ipStr);
  if (family === 4) {
    const parts = ipStr.split('.').map(Number);
    let val = 0n;
    for (const p of parts) val = (val << 8n) | BigInt(p);
    return { family: 4, value: val };
  }
  if (family === 6) {
    const [left, right] = ipStr.toLowerCase().split('::');
    const parseGroups = (seg) => {
      if (!seg) return [];
      const out = [];
      const items = seg.split(':');
      for (const item of items) {
        if (item.includes('.')) {
          const oct = item.split('.').map(Number);
          out.push((oct[0] << 8) | oct[1], (oct[2] << 8) | oct[3]);
        } else {
          out.push(parseInt(item, 16));
        }
      }
      return out;
    };
    const l = parseGroups(left);
    const r = right !== undefined ? parseGroups(right) : [];
    const fill = right !== undefined ? new Array(8 - l.length - r.length).fill(0) : [];
    const groups = [...l, ...fill, ...r];
    let val = 0n;
    for (const g of groups) val = (val << 16n) | BigInt(g);
    return { family: 6, value: val };
  }
  return null;
}

export function ipMatchesCidr(ipStr, cidrStr) {
  const slashIdx = String(cidrStr || '').indexOf('/');
  if (slashIdx === -1) return false;
  const netIp = cidrStr.slice(0, slashIdx);
  const prefix = Number(cidrStr.slice(slashIdx + 1));
  const a = ipToBigInt(ipStr);
  const b = ipToBigInt(netIp);
  if (!a || !b || a.family !== b.family) return false;
  const bits = a.family === 4 ? 32 : 128;
  if (!Number.isInteger(prefix) || prefix < 0 || prefix > bits) return false;
  if (prefix === 0) return true;
  const shift = BigInt(bits - prefix);
  return (a.value >> shift) === (b.value >> shift);
}

export function validateUntrustedRuleCondition(cond) {
  if (!cond || typeof cond !== 'object') {
    return { ok: false, field: 'condition', error: 'missing rule condition object' };
  }
  const kind = String(cond.type || '').trim().toLowerCase().replaceAll('-', '_');
  if (kind === 'service_pack' || kind === 'service') {
    const id = String(cond.id ?? cond.value ?? '').trim().toLowerCase();
    if (!id) return { ok: false, field: 'condition.id', error: 'unknown service pack' };
    return { ok: true, condition_type: 'service_pack', condition_value: id, include_children: null };
  }
  if (kind === 'app_process' || kind === 'app' || kind === 'process') {
    const name = String(cond.name_or_bundle ?? cond.value ?? '').trim();
    if (!name || name.length > 256 || /[\u0000-\u001F\u007F]/.test(name)) {
      return { ok: false, field: 'condition.name_or_bundle', error: 'app/process name must be a non-empty printable string' };
    }
    return {
      ok: true,
      condition_type: 'app_process',
      condition_value: name,
      include_children: cond.include_children !== false
    };
  }
  if (kind === 'domain_suffix' || kind === 'domain') {
    const raw = String(cond.domain ?? cond.value ?? '').trim();
    if (!raw) return { ok: false, field: 'condition.domain', error: 'domain cannot be empty' };
    let cleaned = raw;
    if (cleaned.startsWith('*.')) cleaned = cleaned.slice(2);
    while (cleaned.startsWith('.')) cleaned = cleaned.slice(1);
    const parsed = extractCanonicalHostStrict(cleaned);
    if (!parsed.ok) return { ok: false, field: 'condition.domain', error: parsed.error };
    if (net.isIP(parsed.host) !== 0) {
      return {
        ok: false,
        field: 'condition.domain',
        error: 'IP address given to domain_suffix; use ip_cidr condition instead'
      };
    }
    return { ok: true, condition_type: 'domain_suffix', condition_value: parsed.host, include_children: null };
  }
  if (kind === 'ip_cidr' || kind === 'cidr' || kind === 'ip') {
    const raw = String(cond.cidr ?? cond.value ?? '').trim();
    let ipPart = raw;
    let prefix;
    if (raw.includes('/')) {
      const idx = raw.indexOf('/');
      if (idx !== raw.lastIndexOf('/')) return { ok: false, field: 'condition.cidr', error: `invalid IP/CIDR '${raw}'` };
      ipPart = raw.slice(0, idx).trim();
      const prefixStr = raw.slice(idx + 1).trim();
      if (!/^\d+$/.test(prefixStr)) return { ok: false, field: 'condition.cidr', error: `invalid IP/CIDR '${raw}'` };
      prefix = Number(prefixStr);
    } else {
      const fam = net.isIP(raw);
      if (fam === 4) prefix = 32;
      else if (fam === 6) prefix = 128;
      else return { ok: false, field: 'condition.cidr', error: `invalid IP/CIDR '${raw}'` };
    }
    const family = net.isIP(ipPart);
    const maxPrefix = family === 4 ? 32 : (family === 6 ? 128 : -1);
    if (family === 0 || !Number.isInteger(prefix) || prefix < 0 || prefix > maxPrefix) {
      return { ok: false, field: 'condition.cidr', error: `invalid IP/CIDR '${raw}'` };
    }
    return {
      ok: true,
      condition_type: 'ip_cidr',
      condition_value: `${ipPart.toLowerCase()}/${prefix}`,
      include_children: null
    };
  }
  if (kind === 'api_endpoint' || kind === 'api' || kind === 'endpoint') {
    const rawHost = String(cond.host ?? cond.domain ?? cond.value ?? '').trim();
    if (!rawHost) return { ok: false, field: 'condition.host', error: 'api_endpoint host cannot be empty' };
    const ep = parseTargetEndpointStrict(rawHost);
    if (!ep.ok) return { ok: false, field: 'condition.host', error: ep.error };
    const port = cond.port !== undefined && cond.port !== null ? Number(cond.port) : ep.explicit_port;
    if (port !== null && (!Number.isInteger(port) || port < 1 || port > 65535)) {
      return { ok: false, field: 'condition.port', error: 'port must be in 1..=65535' };
    }
    const rawPath = cond.path_prefix ?? cond.path ?? ep.path ?? null;
    let pathPrefix = null;
    if (rawPath !== null && rawPath !== '') {
      const pNorm = normalizePathPrefixStrict(String(rawPath));
      if (!pNorm.ok) return { ok: false, field: 'condition.path_prefix', error: pNorm.error };
      pathPrefix = pNorm.path;
    }
    const hostDisplay = ep.host.includes(':') ? `[${ep.host}]` : ep.host;
    const summary = `${hostDisplay}${port ? `:${port}` : ''}${pathPrefix || ''}`;
    return {
      ok: true,
      condition_type: 'api_endpoint',
      condition_value: summary,
      host: ep.host,
      port: port || null,
      path_prefix: pathPrefix,
      include_children: null
    };
  }
  if (kind === 'process_and_target' || kind === 'process_target' || kind === 'app_target') {
    const proc = String(cond.process ?? cond.name_or_bundle ?? '').trim();
    const rawTarget = String(cond.target_host ?? cond.host ?? cond.domain ?? '').trim();
    if (!proc || proc.length > 256 || /[\u0000-\u001F\u007F]/.test(proc)) {
      return { ok: false, field: 'condition.process', error: 'process name must be a non-empty printable string' };
    }
    const parsedTarget = extractCanonicalHostStrict(rawTarget);
    if (!parsedTarget.ok) return { ok: false, field: 'condition.target_host', error: parsedTarget.error };
    return {
      ok: true,
      condition_type: 'process_and_target',
      condition_value: `${proc} -> ${parsedTarget.host}`,
      process: proc,
      target_host: parsedTarget.host,
      include_children: null
    };
  }
  return { ok: false, field: 'condition.type', error: `unsupported condition type '${kind}'` };
}

export function normalizePathPrefixStrict(raw) {
  const s = String(raw ?? '');
  if (!s) return { ok: true, path: null };
  if (/[\u0000-\u0020\u007F\\?#]/.test(s) || !s.startsWith('/') || s.includes('//') || s.length > 512) {
    return { ok: false, error: 'invalid path_prefix' };
  }
  const segs = s.split('/').filter(Boolean);
  if (segs.some((seg) => seg === '.' || seg === '..')) {
    return { ok: false, error: 'path traversal forbidden' };
  }
  return { ok: true, path: segs.length === 0 ? '/' : `/${segs.join('/')}` };
}

export function parseTargetEndpointStrict(raw) {
  const text = String(raw ?? '').trim();
  const base = extractCanonicalHostStrict(text);
  if (!base.ok) return base;
  let defaultSchemePort = null;
  let afterScheme = text;
  const schemeIdx = text.indexOf('://');
  if (schemeIdx !== -1) {
    const sch = text.slice(0, schemeIdx).toLowerCase();
    if (sch === 'https' || sch === 'wss') defaultSchemePort = 443;
    else if (sch === 'http' || sch === 'ws') defaultSchemePort = 80;
    afterScheme = text.slice(schemeIdx + 3);
  }
  const cutIdx = afterScheme.search(/[/?#]/);
  const authority = cutIdx !== -1 ? afterScheme.slice(0, cutIdx) : afterScheme;
  const remainder = cutIdx !== -1 ? afterScheme.slice(cutIdx) : '';
  const atIdx = authority.lastIndexOf('@');
  const hostport = atIdx !== -1 ? authority.slice(atIdx + 1) : authority;
  let explicitPort = null;
  if (hostport.startsWith('[')) {
    const closeIdx = hostport.indexOf(']');
    const after = closeIdx !== -1 ? hostport.slice(closeIdx + 1) : '';
    if (after.startsWith(':')) explicitPort = Number(after.slice(1)) || null;
  } else if (net.isIP(hostport) === 0) {
    const cIdx = hostport.lastIndexOf(':');
    if (cIdx !== -1) explicitPort = Number(hostport.slice(cIdx + 1)) || null;
  }
  let pathVal = null;
  if (remainder.startsWith('/')) {
    const pOnly = remainder.split(/[?#]/)[0];
    const pNorm = normalizePathPrefixStrict(pOnly);
    if (!pNorm.ok) return pNorm;
    pathVal = pNorm.path;
  }
  return {
    ok: true,
    host: base.host,
    explicit_port: explicitPort,
    effective_port: explicitPort || defaultSchemePort,
    path: pathVal
  };
}

export function validateUntrustedNodePolicy(raw) {
  const obj = raw && typeof raw === 'object' ? raw : {};
  const modeRaw = String(obj.mode_override || 'follow_global').trim().toLowerCase().replaceAll('-', '_');
  const validModes = ['follow_global', 'force_global', 'rule_only'];
  if (!validModes.includes(modeRaw)) {
    return { ok: false, field: 'node_policy.mode_override', error: `unsupported mode_override '${modeRaw}'` };
  }
  const allowOnly = [];
  for (const c of (Array.isArray(obj.allow_only) ? obj.allow_only : [])) {
    const v = validateUntrustedRuleCondition(c);
    if (!v.ok) return v;
    allowOnly.push({
      type: v.condition_type,
      value: v.condition_value,
      host: v.host,
      port: v.port,
      path_prefix: v.path_prefix,
      process: v.process,
      target_host: v.target_host,
      include_children: v.include_children
    });
  }
  const directBypass = [];
  for (const c of (Array.isArray(obj.direct_bypass) ? obj.direct_bypass : [])) {
    const v = validateUntrustedRuleCondition(c);
    if (!v.ok) return v;
    directBypass.push({
      type: v.condition_type,
      value: v.condition_value,
      host: v.host,
      port: v.port,
      path_prefix: v.path_prefix,
      process: v.process,
      target_host: v.target_host,
      include_children: v.include_children
    });
  }
  return { ok: true, mode_override: modeRaw, allow_only: allowOnly, direct_bypass: directBypass };
}

export function conditionMatchesTarget(cond, host, port, pathVal, appName) {
  const ctype = cond.condition_type || cond.type;
  const cval = cond.condition_value || cond.value || '';
  if (ctype === 'service_pack' && cval === 'gemini') {
    return host === 'gemini.google.com' || host.endsWith('.gemini.google.com') || host === 'generativelanguage.googleapis.com';
  }
  if (ctype === 'domain_suffix') {
    return host === cval || host.endsWith('.' + cval);
  }
  if (ctype === 'ip_cidr') {
    return ipMatchesCidr(host, cval);
  }
  if (ctype === 'app_process') {
    return Boolean(appName) && String(appName).toLowerCase() === cval.toLowerCase();
  }
  if (ctype === 'api_endpoint') {
    const chost = cond.host || cval;
    if (!(host === chost || host.endsWith('.' + chost))) return false;
    if (cond.port && Number(cond.port) !== Number(port)) return false;
    if (cond.path_prefix) {
      if (!pathVal) return false;
      if (pathVal !== cond.path_prefix && !pathVal.startsWith(cond.path_prefix + '/')) return false;
    }
    return true;
  }
  if (ctype === 'process_and_target') {
    const procOk = Boolean(appName) && String(appName).toLowerCase() === String(cond.process || '').toLowerCase();
    const thost = String(cond.target_host || '');
    const hostOk = host === thost || host.endsWith('.' + thost);
    return procOk && hostOk;
  }
  return false;
}

const CHROME_CANDIDATES = [
  process.env.CHROME_PATH,
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/Applications/ego lite.app/Contents/MacOS/ego lite',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser'
].filter(Boolean);

export function findChrome() {
  for (const p of CHROME_CANDIDATES) {
    if (fs.existsSync(p)) return p;
  }
  throw new Error('Headless Chrome/Chromium binary not found. Set CHROME_PATH.');
}

export function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function walkFiles(dir, exts) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith('.') || entry.name === 'evidence') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walkFiles(full, exts));
    else if (!exts || exts.includes(path.extname(entry.name).toLowerCase())) out.push(full);
  }
  return out;
}

export function stripJsCommentsAndStrings(src) {
  let out = '';
  let i = 0;
  const n = src.length;
  while (i < n) {
    const ch = src[i];
    const next = src[i + 1];
    if (ch === '/' && next === '/') {
      while (i < n && src[i] !== '\n') i += 1;
    } else if (ch === '/' && next === '*') {
      i += 2;
      while (i < n && !(src[i] === '*' && src[i + 1] === '/')) {
        if (src[i] === '\n') out += '\n';
        i += 1;
      }
      i += 2;
    } else if (ch === '\'' || ch === '"' || ch === '`') {
      const q = ch;
      out += ' ';
      i += 1;
      while (i < n && src[i] !== q) {
        if (src[i] === '\\') i += 2;
        else {
          if (src[i] === '\n') out += '\n';
          i += 1;
        }
      }
      i += 1;
    } else {
      out += ch;
      i += 1;
    }
  }
  return out;
}

function paethPredictor(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

export function decodePngToRgba(buf) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  if (!buf.subarray(0, 8).equals(sig)) throw new Error('Invalid PNG signature');
  let offset = 8;
  let width = 0;
  let height = 0;
  let colorType = 0;
  const idatChunks = [];
  while (offset < buf.length) {
    const length = buf.readUInt32BE(offset);
    const type = buf.subarray(offset + 4, offset + 8).toString('ascii');
    const data = buf.subarray(offset + 8, offset + 8 + length);
    offset += 12 + length;
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      colorType = data[9];
    } else if (type === 'IDAT') {
      idatChunks.push(data);
    } else if (type === 'IEND') {
      break;
    }
  }
  const bpp = colorType === 6 ? 4 : 3;
  const stride = width * bpp;
  const raw = zlib.inflateSync(Buffer.concat(idatChunks));
  const recon = Buffer.alloc(height * stride);
  let inPos = 0;
  for (let y = 0; y < height; y += 1) {
    const filter = raw[inPos++];
    const rowStart = y * stride;
    for (let x = 0; x < stride; x += 1) {
      const byte = raw[inPos++];
      const a = x >= bpp ? recon[rowStart + x - bpp] : 0;
      const b = y > 0 ? recon[rowStart - stride + x] : 0;
      const c = (x >= bpp && y > 0) ? recon[rowStart - stride + x - bpp] : 0;
      let val = byte;
      if (filter === 1) val = (byte + a) & 0xff;
      else if (filter === 2) val = (byte + b) & 0xff;
      else if (filter === 3) val = (byte + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) val = (byte + paethPredictor(a, b, c)) & 0xff;
      recon[rowStart + x] = val;
    }
  }
  return { width, height, bpp, data: recon };
}

export function diffPngBuffers(bufA, bufB) {
  const a = decodePngToRgba(bufA);
  const b = decodePngToRgba(bufB);
  if (a.width !== b.width || a.height !== b.height || a.bpp !== b.bpp) {
    return { totalPixels: a.width * a.height, diffPixels: a.width * a.height, diffRatio: 1 };
  }
  const totalPixels = a.width * a.height;
  let diffPixels = 0;
  for (let i = 0; i < a.data.length; i += a.bpp) {
    for (let k = 0; k < a.bpp; k += 1) {
      if (a.data[i + k] !== b.data[i + k]) {
        diffPixels += 1;
        break;
      }
    }
  }
  return { totalPixels, diffPixels, diffRatio: totalPixels > 0 ? diffPixels / totalPixels : 0 };
}

class CdpClient {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.nextId = 1;
    this.pending = new Map();
    this.eventWaiters = [];
  }
  connect() {
    return new Promise((resolve, reject) => {
      this.ws = new WebSocket(this.wsUrl);
      this.ws.addEventListener('open', () => resolve());
      this.ws.addEventListener('error', (err) => reject(err));
      this.ws.addEventListener('message', (ev) => {
        const msg = JSON.parse(String(ev.data));
        if (msg.id && this.pending.has(msg.id)) {
          const { resolve: res, reject: rej } = this.pending.get(msg.id);
          this.pending.delete(msg.id);
          if (msg.error) rej(new Error(`CDP error ${msg.error.code}: ${msg.error.message}`));
          else res(msg.result);
        } else if (msg.method) {
          for (let i = this.eventWaiters.length - 1; i >= 0; i -= 1) {
            const w = this.eventWaiters[i];
            if (w.method === msg.method && (!w.sessionId || w.sessionId === msg.sessionId)) {
              this.eventWaiters.splice(i, 1);
              w.resolve(msg.params);
            }
          }
        }
      });
    });
  }
  send(method, params = {}, sessionId = undefined) {
    const id = this.nextId++;
    const payload = { id, method, params };
    if (sessionId) payload.sessionId = sessionId;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify(payload));
    });
  }
  waitEvent(method, sessionId, timeoutMs = 10000) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error(`CDP timeout: ${method}`)), timeoutMs);
      this.eventWaiters.push({
        method,
        sessionId,
        resolve: (params) => { clearTimeout(timer); resolve(params); }
      });
    });
  }
  close() {
    if (this.ws) { try { this.ws.close(); } catch {} }
  }
}

export async function launchChrome(tmpPrefix = 'flx-verify-') {
  const chromeBin = findChrome();
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), tmpPrefix));
  const proc = spawn(chromeBin, [
    '--headless=new',
    '--disable-gpu',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-extensions',
    '--disable-background-networking',
    '--disable-sync',
    '--hide-scrollbars',
    '--mute-audio',
    `--user-data-dir=${userDataDir}`,
    '--remote-debugging-port=0',
    'about:blank'
  ], { stdio: ['ignore', 'pipe', 'pipe'], detached: true });

  const wsUrl = await new Promise((resolve, reject) => {
    let stderr = '';
    const timer = setTimeout(() => { proc.kill('SIGKILL'); reject(new Error(`Chrome startup timeout: ${stderr}`)); }, 12000);
    proc.stderr.on('data', (chunk) => {
      stderr += chunk.toString();
      const m = stderr.match(/ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[^\s]+/);
      if (m) { clearTimeout(timer); resolve(m[0]); }
    });
    proc.on('exit', (code) => { clearTimeout(timer); reject(new Error(`Chrome exited prematurely (${code}): ${stderr}`)); });
  });

  const cdp = new CdpClient(wsUrl);
  await cdp.connect();
  const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
  await cdp.send('Page.enable', {}, sessionId);
  await cdp.send('Runtime.enable', {}, sessionId);

  return {
    async setViewport(width, height, deviceScaleFactor = 1) {
      await cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor, mobile: false }, sessionId);
    },
    async emulateColorScheme(scheme) {
      await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }] }, sessionId);
    },
    async navigate(url) {
      const done = cdp.waitEvent('Page.loadEventFired', sessionId, 12000);
      await cdp.send('Page.navigate', { url }, sessionId);
      await done;
      await sleep(240);
    },
    async evalJs(expression) {
      const res = await cdp.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId);
      if (res.exceptionDetails) {
        const msg = res.exceptionDetails.exception ? res.exceptionDetails.exception.description : res.exceptionDetails.text;
        throw new Error(`Page eval error: ${msg}`);
      }
      return res.result ? res.result.value : undefined;
    },
    async screenshotPng() {
      const res = await cdp.send('Page.captureScreenshot', { format: 'png', fromSurface: true }, sessionId);
      return Buffer.from(res.data, 'base64');
    },
    async close() {
      try { await Promise.race([cdp.send('Browser.close', {}), sleep(500)]); } catch {}
      cdp.close();
      try { process.kill(-proc.pid, 'SIGTERM'); } catch { try { proc.kill('SIGTERM'); } catch {} }
      await sleep(220);
      try { process.kill(-proc.pid, 'SIGKILL'); } catch { try { proc.kill('SIGKILL'); } catch {} }
      try { fs.rmSync(userDataDir, { recursive: true, force: true }); } catch {}
    }
  };
}
