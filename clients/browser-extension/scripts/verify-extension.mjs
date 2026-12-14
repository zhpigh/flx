#!/usr/bin/env node
/**
 * flx Browser Extension Automated Verification Suite
 * Zero external dependencies: Node built-ins + real local HTTP JSON-RPC 2.0 mock daemon + Headless Chrome CDP.
 *
 * Gates:
 *   1. Multi-Browser Manifests & Native Messaging / Safari Template Validation
 *   2. Static Gate: Zero Emoji, ES2017 (zero ?? / ?.), 100% Logical CSS, Zero infinite, Zero global * theme transition
 *   3. Unit Tests: Firefox Per-Tab/Container Router + Dual-Layer Envelope Adapter & Standalone Lite Fallback
 *   4. Headless Chrome 360x520 Popup Matrix (zh-Hans, en, de, ar RTL), RTL Tech Isolation, Tri-State Atomic Theme & Language Popover
 *   5. Behavioral Render-Level i18n Probe (en 0 CJK, zh-Hans verbatim backend envelope)
 *   6. Three-Layer Zero-Flicker Gate (MutationObserver === 0, 0 running animations, 3s idle pixel diff === 0.0000%)
 *   7. Screenshot Evidence (clients/browser-extension/evidence/, total < 500 KB)
 */

import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import zlib from 'node:zlib';
import os from 'node:os';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const EXT_DIR = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(EXT_DIR, '../..');
const EVIDENCE_DIR = path.join(EXT_DIR, 'evidence');
const CONTRACT_VECTORS_PATH = path.join(REPO_ROOT, 'contracts/rpc-contract-vectors.json');
const CONTRACT_VECTORS = JSON.parse(fs.readFileSync(CONTRACT_VECTORS_PATH, 'utf8'));

function assertMatchesContractVector(methodName, env) {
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
}

const CHROME_CANDIDATES = [
  process.env.CHROME_PATH,
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser'
].filter(Boolean);

function findChrome() {
  for (const p of CHROME_CANDIDATES) {
    if (fs.existsSync(p)) return p;
  }
  throw new Error('Headless Chrome/Chromium binary not found. Set CHROME_PATH.');
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function walkFiles(dir, exts) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith('.') || entry.name === 'evidence') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...walkFiles(full, exts));
    } else if (!exts || exts.includes(path.extname(entry.name).toLowerCase())) {
      out.push(full);
    }
  }
  return out;
}

/* ==========================================================================
   Pure Node PNG Decoder & Pixel Diff
   ========================================================================== */

function paethPredictor(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

function decodePngToRgba(buf) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  if (!buf.subarray(0, 8).equals(sig)) throw new Error('Invalid PNG signature');
  let offset = 8;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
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
      bitDepth = data[8];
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

function diffPngBuffers(bufA, bufB) {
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

/* ==========================================================================
   Real Local HTTP Static + Mock flx-daemon JSON-RPC 2.0 Server
   ========================================================================== */

const CAPABILITY_TOKEN = 'flx-test-cap-token-0123456789abcdef';

function startTestServer() {
  const daemonState = {
    state_version: 7,
    mode: 'rule',
    selected_outbound: 'jp-tokyo-01',
    theme: 'system',
    effective_theme: 'dark',
    locale: 'zh-Hans',
    active_locale: 'zh-Hans',
    fake_ip: true,
    sniffing: true,
    kill_switch: true,
    nodes: [
      { name: 'direct', protocol: 'direct', server: '', port: 0, transport_options: {} },
      { name: 'reject', protocol: 'reject', server: '', port: 0, transport_options: {} },
      { name: 'jp-tokyo-01', protocol: 'vless', server: 'jp.flx.example', port: 443, transport_options: { rtt_ms: '38' } },
      { name: 'us-sanjose-01', protocol: 'hysteria2', server: 'us.flx.example', port: 443, transport_options: { rtt_ms: '112' } },
      { name: 'sg-edge-01', protocol: 'vless', server: 'sg.flx.example', port: 443, transport_options: { rtt_ms: '49' } },
      { name: 'de-fra-01', protocol: 'wireguard', server: 'de.flx.example', port: 51820, transport_options: { rtt_ms: '146' } }
    ],
    leases: [
      {
        lease_id: 'lease-101',
        rule: { id: 'lease-101', expr: { type: 'domain_suffix', value: 'anthropic.com' }, outbound: 'jp-tokyo-01' },
        actor_id: 'ai:claude-code',
        reason: 'isolated api check',
        created_at_ms: Date.now() - 60000,
        expires_at_ms: Date.now() + 840000
      }
    ],
    proxies: [
      {
        proxy_id: 'px-10809',
        listen_addr: '127.0.0.1:10809',
        outbound: 'jp-tokyo-01',
        actor_id: 'ai:claude-code',
        reason: 'isolated agent task',
        expires_at_ms: Date.now() + 840000
      }
    ],
    mesh: {
      network_name: 'flx-home',
      magic_dns_suffix: 'flx-home.flx.mesh',
      local_node_id: 'flx://peer/9f4c8a21e7b03d5512a9c4e8f067b1d3',
      local_pubkey_fingerprint: 'sha256:9f4c8a21e7b03d55',
      local_virtual_ip: '100.64.12.5',
      overall_truth: 'direct_verified',
      active_interface: 'en0',
      suppressed_link_flickers: 1,
      peer_count: 2,
      exposed_ports: [],
      subnet_routes: [],
      exit_node: {
        peer_id: 'flx://peer/a1b2c3d4e5f60718',
        allow_lan_access: true,
        state: 'direct_verified'
      },
      companion_mode: {
        enabled: true,
        bind_loopback: '127.0.0.1:0',
        requires_vpn_permission: false,
        required_mobile_permissions: ['android.permission.INTERNET']
      }
    },
    mesh_peers: [
      {
        identity: {
          node_id: 'flx://peer/a1b2c3d4e5f60718',
          pubkey_hex: 'a1b2c3d4e5f60718a1b2c3d4e5f60718a1b2c3d4e5f60718a1b2c3d4e5f60718',
          pubkey_fingerprint: 'sha256:a1b2c3d4e5f60718',
          hostname: 'studio-nas',
          virtual_ip: '100.64.12.18'
        },
        endpoints: ['198.51.100.18:41641'],
        link_truth: 'direct_verified',
        last_rtt_ms: 14,
        advertised_subnets: ['192.168.1.0/24']
      },
      {
        identity: {
          node_id: 'flx://peer/b4e91f02c8d73a61',
          pubkey_hex: 'b4e91f02c8d73a61b4e91f02c8d73a61b4e91f02c8d73a61b4e91f02c8d73a61',
          pubkey_fingerprint: 'sha256:b4e91f02c8d73a61',
          hostname: 'tokyo-exit',
          virtual_ip: '100.64.12.24'
        },
        endpoints: ['203.0.113.24:443'],
        link_truth: 'relayed_verified',
        last_rtt_ms: 52,
        advertised_subnets: []
      }
    ],
    liquid: {
      local_node_id: 'flx://peer/9f4c8a21e7b03d55',
      share_egress: 'auto',
      paired_nodes_count: 2,
      verified_egress_count: 2,
      active_edges_count: 3,
      active_route_cache_count: 1,
      active_pins_count: 0,
      hysteresis_holds: 0,
      route_switches: 0,
      end_state_truth: 'verified'
    },
    pair_counter: 0
  };

  const MIME = {
    '.html': 'text/html; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.js': 'application/javascript; charset=utf-8',
    '.json': 'application/json; charset=utf-8',
    '.svg': 'image/svg+xml'
  };

  function makeEnv(locale, ok, code, stepId, facts, msgKey, msgParams, message, nextAction) {
    const loc = locale && locale !== 'system' ? locale : 'en';
    return {
      ok,
      code,
      step_id: stepId,
      retryable: false,
      facts,
      active_locale: loc,
      direction: loc === 'ar' ? 'rtl' : 'ltr',
      message_key: msgKey,
      params: msgParams || {},
      message,
      next_action: nextAction || null,
      diagnostic: null
    };
  }

  function localizedStatusText(loc, mode, outbound) {
    if (loc === 'zh-Hans') return `控制平面运行中，当前模式为 ${mode}，主出站为 ${outbound}。`;
    if (loc === 'de') return `Steuerebene aktiv im Modus ${mode} \u00fcber ${outbound}.`;
    if (loc === 'ar') return `\u0627\u0644\u062e\u062f\u0645\u0629 \u0646\u0634\u0637\u0629 \u0641\u064a \u0648\u0636\u0639 ${mode} \u0639\u0628\u0631 ${outbound}.`;
    if (loc === 'ja') return `\u5236\u5fa1\u30d7\u30ec\u30fc\u30f3\u7a3c\u50cd\u4e2d: ${mode} / ${outbound}`;
    return `Control plane is running in ${mode} mode via ${outbound}.`;
  }

  function handleRpc(reqObj) {
    const loc = reqObj.locale && reqObj.locale !== 'system' ? reqObj.locale : daemonState.active_locale;
    if (reqObj.token !== CAPABILITY_TOKEN) {
      return {
        jsonrpc: '2.0',
        id: reqObj.id,
        result: makeEnv(
          loc, false, 'UNAUTHORIZED', 'auth', {},
          'err.unauthorized', {},
          loc === 'zh-Hans' ? '访问被拒绝，能力令牌缺失或无效。' : 'Access denied because the capability token is missing or invalid.',
          loc === 'zh-Hans' ? '请检查能力令牌文件与权限后重试。' : 'Check your capability token file permissions and retry.'
        )
      };
    }

    const m = reqObj.method;
    const p = reqObj.params || {};
    let result;
    if (m === 'status') {
      result = makeEnv(
        loc, true, 'OK', 'status',
        {
          state_version: daemonState.state_version,
          mode: daemonState.mode,
          selected_outbound: daemonState.selected_outbound,
          theme: daemonState.theme,
          effective_theme: daemonState.effective_theme,
          locale: daemonState.locale,
          active_locale: loc,
          fake_ip: daemonState.fake_ip,
          sniffing: daemonState.sniffing,
          kill_switch: daemonState.kill_switch,
          node_count: daemonState.nodes.length,
          active_leases: daemonState.leases.length,
          active_isolated_proxies: daemonState.proxies.length
        },
        'status.running',
        { mode: daemonState.mode, outbound: daemonState.selected_outbound },
        localizedStatusText(loc, daemonState.mode, daemonState.selected_outbound)
      );
    } else if (m === 'nodes.list') {
      result = makeEnv(
        loc, true, 'OK', 'nodes.list',
        { state_version: daemonState.state_version, nodes: daemonState.nodes },
        'status.connected', { version: String(daemonState.state_version) },
        `v${daemonState.state_version}`
      );
    } else if (m === 'lease.list') {
      result = makeEnv(
        loc, true, 'OK', 'lease.list',
        { state_version: daemonState.state_version, leases: daemonState.leases },
        'status.connected', { version: String(daemonState.state_version) },
        `v${daemonState.state_version}`
      );
    } else if (m === 'isolated_proxy.list') {
      result = makeEnv(
        loc, true, 'OK', 'isolated_proxy.list',
        { state_version: daemonState.state_version, proxies: daemonState.proxies },
        'status.connected', { version: String(daemonState.state_version) },
        `v${daemonState.state_version}`
      );
    } else if (m === 'mode.set') {
      daemonState.mode = p.mode || 'rule';
      daemonState.state_version += 1;
      result = makeEnv(
        loc, true, 'OK', 'mode.set',
        { state_version: daemonState.state_version, committed: true, snapshot_id: 'snap-1', preempted_leases: 0 },
        'audit.mode_switch_confirmed', { tx_id: 'human_direct', mode: daemonState.mode },
        loc === 'zh-Hans'
          ? `已确认切换，当前路由模式为 ${daemonState.mode}。`
          : `Confirmed mode switch; routing mode is now ${daemonState.mode}.`
      );
    } else if (m === 'node.select') {
      daemonState.selected_outbound = p.outbound || 'jp-tokyo-01';
      daemonState.state_version += 1;
      result = makeEnv(
        loc, true, 'OK', 'node.select',
        { state_version: daemonState.state_version, committed: true, snapshot_id: 'snap-2', preempted_leases: 0 },
        'audit.node_selected', { outbound: daemonState.selected_outbound },
        loc === 'zh-Hans'
          ? `已将主出站节点切换为 ${daemonState.selected_outbound}。`
          : `Selected primary outbound ${daemonState.selected_outbound}.`
      );
    } else if (m === 'human.preempt') {
      const count = daemonState.leases.length + daemonState.proxies.length;
      daemonState.leases = [];
      daemonState.proxies = [];
      daemonState.state_version += 1;
      result = makeEnv(
        loc, true, 'OK', 'human.preempt',
        { state_version: daemonState.state_version, preempted: count },
        'audit.human_preemption', { count: String(count) },
        loc === 'zh-Hans'
          ? `人工操作已抢占并撤销 ${count} 条代理租约。`
          : `Human operator preempted ${count} active agent leases.`
      );
    } else if (m === 'lease.add') {
      daemonState.state_version += 1;
      const lease = {
        lease_id: `lease-${daemonState.state_version}`,
        rule: { id: `lease-${daemonState.state_version}`, expr: p.expr || { type: 'domain_suffix', value: 'github.com' }, outbound: p.outbound || 'jp-tokyo-01' },
        actor_id: p.actor_id || 'human:browser-ext',
        reason: p.reason || 'temp rule',
        created_at_ms: Date.now(),
        expires_at_ms: Date.now() + (Number(p.ttl_secs) || 900) * 1000
      };
      daemonState.leases.push(lease);
      result = makeEnv(
        loc, true, 'OK', 'lease.add',
        { state_version: daemonState.state_version, lease },
        'audit.temp_rule_added',
        { rule: lease.lease_id, ttl_secs: String(p.ttl_secs || 900) },
        loc === 'zh-Hans'
          ? `已为当前站点添加临时分流规则（${p.ttl_secs || 900} 秒）。`
          : `Added temporary split rule (${p.ttl_secs || 900}s).`
      );
    } else if (m === 'heal.run') {
      const target = String(p.target || '').trim();
      if (!target) {
        result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'heal.run', {}, 'err.invalid_argument', { field: 'target' }, 'Missing target');
      } else if (target.includes('pending')) {
        const report = {
          target,
          state: 'pending_verify',
          detected_causes: ['all_candidates_exhausted'],
          winning_candidate: null,
          winning_tier: null,
          winning_protocol: null,
          verified_rtt_ms: null,
          verified_throughput_kbps: null,
          verified_bidirectional_bytes: 0,
          effective_mtu: null,
          effective_mss: null,
          captive_portal_url: null,
          captive_portal_allowed_domain: null,
          kill_switch_kept_armed: true,
          attempts: []
        };
        result = makeEnv(
          loc, true, 'OK', 'heal.run',
          { state_version: daemonState.state_version, report },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? '尚未收到双向实测回执，状态保持待验证。' : 'Awaiting bidirectional echo; state remains PendingVerify.'
        );
      } else {
        const report = {
          target,
          state: 'healthy_verified',
          detected_causes: ['udp_blocked'],
          winning_candidate: 'jp-tokyo-01',
          winning_tier: 'tcp_tls',
          winning_protocol: 'vless',
          verified_rtt_ms: 41,
          verified_throughput_kbps: 16200,
          verified_bidirectional_bytes: 256,
          effective_mtu: 1280,
          effective_mss: 1240,
          captive_portal_url: null,
          captive_portal_allowed_domain: null,
          kill_switch_kept_armed: true,
          attempts: [
            { candidate: 'us-sanjose-01', tier: 'udp_quic', protocol_label: 'hysteria2', ok: false, root_cause: 'udp_blocked', rtt_ms: null, throughput_kbps: null, verified_bytes: 0, detail: 'UDP blocked' },
            { candidate: 'jp-tokyo-01', tier: 'tcp_tls', protocol_label: 'vless', ok: true, root_cause: 'none', rtt_ms: 41, throughput_kbps: 16200, verified_bytes: 256, detail: 'TCP+TLS verified' }
          ]
        };
        result = makeEnv(
          loc, true, 'OK', 'heal.run',
          { state_version: daemonState.state_version, report },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans'
            ? `已自动绕过 UDP 阻断，经由 jp-tokyo-01 双向实测连通 ${target}（41 ms）。`
            : (loc === 'de'
              ? `UDP-Sperre umgangen; bidirektionaler Pfad zu ${target} \u00fcber jp-tokyo-01 verifiziert (41 ms).`
              : `Bypassed UDP block; verified bidirectional route to ${target} via jp-tokyo-01 (41 ms).`)
        );
      }
    } else if (m === 'mesh.status') {
      result = makeEnv(
        loc, true, 'OK', 'mesh.status',
        { state_version: daemonState.state_version, mesh: daemonState.mesh },
        'status.connected',
        { version: String(daemonState.state_version) },
        loc === 'zh-Hans' ? '异地组网已就绪。' : 'Mesh status ready.'
      );
    } else if (m === 'mesh.peers') {
      result = makeEnv(
        loc, true, 'OK', 'mesh.peers',
        { state_version: daemonState.state_version, peers: daemonState.mesh_peers },
        'status.connected',
        { version: String(daemonState.state_version) },
        loc === 'zh-Hans' ? '已获取组网对等体。' : 'Mesh peers loaded.'
      );
    } else if (m === 'liquid.status') {
      result = makeEnv(
        loc, true, 'OK', 'liquid.status',
        {
          state_version: daemonState.state_version,
          liquid: Object.assign({}, daemonState.liquid)
        },
        'status.connected',
        { version: String(daemonState.state_version) },
        loc === 'zh-Hans' ? '自由畅联已就绪。' : 'Liquid mesh ready.'
      );
    } else if (m === 'liquid.route') {
      const target = String(p.target || 'github.com').trim();
      const rawQos = String(p.qos_class || 'ControlTunnel');
      const qosMap = CONTRACT_VECTORS.enums.QosClass.accepted_parse_aliases;
      const qosNorm = qosMap[rawQos] || (CONTRACT_VECTORS.enums.QosClass.canonical_wire.includes(rawQos) ? rawQos : 'control_tunnel');
      let decision;
      if (target === '127.0.0.1' || target === 'localhost') {
        decision = {
          target,
          qos_class: qosNorm,
          selected_kind: 'pinned_bypass',
          hops: ['local-node'],
          estimated_rtt_ms: 0,
          estimated_jitter_ms: 0,
          estimated_throughput_kbps: 1000000,
          end_state_truth: 'verified',
          reason_code: 'anti_self_lockout_pin',
          alternatives_considered: []
        };
      } else if (target.includes('degraded')) {
        decision = {
          target,
          qos_class: qosNorm,
          selected_kind: 'peer_multi_hop_cascade',
          hops: ['flx://peer/a1b2c3d4e5f60718', 'flx://peer/b4e91f02c8d73a61'],
          estimated_rtt_ms: 188,
          estimated_jitter_ms: 24,
          estimated_throughput_kbps: 1400,
          end_state_truth: 'degraded',
          reason_code: 'cascade_high_jitter',
          alternatives_considered: []
        };
      } else if (target.includes('unreachable')) {
        decision = {
          target,
          qos_class: qosNorm,
          selected_kind: 'unreachable',
          hops: [],
          estimated_rtt_ms: 0,
          estimated_jitter_ms: 0,
          estimated_throughput_kbps: 0,
          end_state_truth: 'unreachable',
          reason_code: 'no_verified_egress',
          alternatives_considered: []
        };
      } else {
        decision = {
          target,
          qos_class: qosNorm,
          selected_kind: 'peer_single_hop_egress',
          hops: ['flx://peer/a1b2c3d4e5f60718'],
          estimated_rtt_ms: 29,
          estimated_jitter_ms: 3,
          estimated_throughput_kbps: 84000,
          end_state_truth: 'verified',
          reason_code: 'lowest_rtt_verified_peer',
          alternatives_considered: []
        };
      }
      result = makeEnv(
        loc, true, 'OK', 'liquid.route',
        { state_version: daemonState.state_version, decision },
        'status.connected',
        { version: String(daemonState.state_version) },
        loc === 'zh-Hans'
          ? `自由畅联已为 ${target} 选择最优路径（${decision.selected_kind}）。`
          : `Liquid route resolved for ${target} (${decision.selected_kind}).`
      );
    } else if (m === 'liquid.policy') {
      if (p.trust === 'untrusted_external' || (p.share_egress && p.actor_kind === 'ai')) {
        result = makeEnv(
          loc, false, 'UNAUTHORIZED', 'liquid.policy',
          {},
          'err.unauthorized',
          {},
          loc === 'zh-Hans' ? '未受信任主体无权修改自由畅联策略。' : 'Untrusted actor cannot mutate liquid policy.'
        );
      } else {
        if (p.share_egress && CONTRACT_VECTORS.enums.ShareEgressPolicy.canonical_wire.includes(p.share_egress)) {
          daemonState.liquid.share_egress = p.share_egress;
        }
        daemonState.state_version += 1;
        result = makeEnv(
          loc, true, 'OK', 'liquid.policy',
          { state_version: daemonState.state_version, liquid: Object.assign({}, daemonState.liquid) },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? '自由畅联策略已更新。' : 'Liquid policy updated.'
        );
      }
    } else if (m === 'pair.create') {
      if (p.trust === 'untrusted_external') {
        result = makeEnv(
          loc, false, 'UNAUTHORIZED', 'pair.create',
          {},
          'err.unauthorized',
          {},
          loc === 'zh-Hans' ? '未受信任主体无法生成配对码。' : 'untrusted_external cannot mint pairing URIs.'
        );
      } else {
        const rawRelay = typeof p.relay_url === 'string'
          ? p.relay_url
          : (typeof p.relay === 'string' ? p.relay : '');
        if (!rawRelay || /\s/.test(rawRelay)) {
          result = makeEnv(
            loc, false, 'INVALID_ARGUMENT', 'pair.create',
            { field: 'relay_url' },
            'err.invalid_argument',
            { field: 'relay_url' },
            loc === 'zh-Hans' ? '缺少必填参数 relay_url。' : 'missing relay_url string'
          );
        } else {
          daemonState.pair_counter += 1;
          daemonState.state_version += 1;
          const ttl = typeof p.ttl_secs === 'number' ? p.ttl_secs : 300;
          const expiresAt = Math.floor(Date.now() / 1000) + ttl;
          const pubkeyHex = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
          const tokenHex = `deadbeef0000111122223333444455556666777788889999aaaabbbb${String(daemonState.pair_counter).padStart(8, '0')}`;
          const fpHex = `9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d${String(daemonState.pair_counter).padStart(8, '0')}`;
          const routingTag = `a1b2c3d4e5f6${String(daemonState.pair_counter).padStart(4, '0')}`;
          const uri = `flx://pair?relay=${encodeURIComponent(rawRelay)}&token=${tokenHex}&pub=${pubkeyHex}&exp=${expiresAt}`;
          result = makeEnv(
            loc, true, 'OK', 'pair.create',
            {
              state_version: daemonState.state_version,
              uri,
              relay_url: rawRelay,
              pubkey_hex: pubkeyHex,
              pubkey_fingerprint: 'fp:0123456789abcdef',
              token_fingerprint_sha256: fpHex,
              routing_tag: routingTag,
              expires_at: expiresAt,
              ttl_secs: ttl,
              zero_audit_plaintext: true,
              auth_domain_separated: true
            },
            'status.connected',
            { version: String(daemonState.state_version) },
            loc === 'zh-Hans' ? '已生成一次性配对码。' : 'Created one-time pairing URI.'
          );
        }
      }
    } else if (m === 'pair.inspect') {
      const uri = String(p.uri || '');
      let parsedOk = false;
      let parsedRelay = 'https://relay.flx.example';
      let parsedExp = Math.floor(Date.now() / 1000) + 300;
      if (uri.startsWith('flx://pair?')) {
        const qs = new URLSearchParams(uri.slice('flx://pair?'.length));
        if (qs.get('relay') && qs.get('token') && qs.get('pub') && qs.get('exp')) {
          parsedOk = true;
          parsedRelay = qs.get('relay');
          parsedExp = Number(qs.get('exp')) || parsedExp;
        }
      }
      const nowSecs = Math.floor(Date.now() / 1000);
      const fpHex = `9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d${String(Math.max(1, daemonState.pair_counter)).padStart(8, '0')}`;
      const routingTag = `a1b2c3d4e5f6${String(Math.max(1, daemonState.pair_counter)).padStart(4, '0')}`;
      result = makeEnv(
        loc, parsedOk, parsedOk ? 'OK' : 'INVALID_ARGUMENT', 'pair.inspect',
        parsedOk
          ? {
              state_version: daemonState.state_version,
              valid: true,
              relay_url: parsedRelay,
              pubkey_hex: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
              pubkey_fingerprint: 'fp:0123456789abcdef',
              token_fingerprint_sha256: fpHex,
              routing_tag: routingTag,
              expires_at: parsedExp,
              expires_in_secs: Math.max(0, parsedExp - nowSecs),
              auth_domain_separated: true
            }
          : {},
        parsedOk ? 'status.connected' : 'err.invalid_argument',
        {},
        parsedOk ? 'Pairing URI valid.' : 'Invalid pairing URI.'
      );
    } else if (m === 'preferences.set') {
      if (p.theme) daemonState.theme = p.theme;
      if (p.locale) daemonState.locale = p.locale;
      daemonState.state_version += 1;
      result = makeEnv(
        loc, true, 'OK', 'preferences.set',
        { state_version: daemonState.state_version, theme: daemonState.theme, locale: daemonState.locale, active_locale: loc },
        'audit.preferences_updated', { theme: daemonState.theme, locale: daemonState.locale },
        'Preferences updated.'
      );
    } else {
      result = makeEnv(loc, false, 'NOT_FOUND', 'rpc.dispatch', {}, 'err.not_found', { resource: m }, `Not found: ${m}`);
    }

    return { jsonrpc: '2.0', id: reqObj.id, result };
  }

  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      const urlPath = (req.url || '/').split('?')[0];
      if (req.method === 'POST' && urlPath === '/rpc') {
        let body = '';
        req.on('data', (c) => { body += c.toString(); });
        req.on('end', () => {
          try {
            const parsed = JSON.parse(body);
            const resp = handleRpc(parsed);
            res.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' });
            res.end(JSON.stringify(resp));
          } catch (e) {
            res.writeHead(400, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ error: e.message }));
          }
        });
        return;
      }

      const safeRel = path.normalize(urlPath).replace(/^(\.\.(\/|\\|$))+/, '');
      const fullPath = path.join(EXT_DIR, safeRel === '/' ? 'popup/popup.html' : safeRel);
      if (!fullPath.startsWith(EXT_DIR) || !fs.existsSync(fullPath) || fs.statSync(fullPath).isDirectory()) {
        res.writeHead(404);
        res.end('Not found');
        return;
      }
      const ext = path.extname(fullPath).toLowerCase();
      res.writeHead(200, { 'Content-Type': MIME[ext] || 'application/octet-stream' });
      fs.createReadStream(fullPath).pipe(res);
    });
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      resolve({
        server,
        daemonState,
        baseUrl: `http://127.0.0.1:${addr.port}`,
        rpcUrl: `http://127.0.0.1:${addr.port}/rpc`
      });
    });
  });
}

/* ==========================================================================
   Headless Chrome CDP Client
   ========================================================================== */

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

async function launchChrome() {
  const chromeBin = findChrome();
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'flx-ext-verify-'));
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
    const timer = setTimeout(() => {
      proc.kill('SIGKILL');
      reject(new Error(`Chrome startup timeout: ${stderr}`));
    }, 12000);
    proc.stderr.on('data', (chunk) => {
      stderr += chunk.toString();
      const m = stderr.match(/ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[^\s]+/);
      if (m) { clearTimeout(timer); resolve(m[0]); }
    });
    proc.on('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`Chrome exited prematurely (${code}): ${stderr}`));
    });
  });

  const cdp = new CdpClient(wsUrl);
  await cdp.connect();
  const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
  await cdp.send('Page.enable', {}, sessionId);
  await cdp.send('Runtime.enable', {}, sessionId);

  return {
    async setViewport(width, height) {
      await cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false }, sessionId);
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

/* ==========================================================================
   Gate 1 — Manifests & Templates Validation
   ========================================================================== */

function runGate1Manifests() {
  const chromeManifest = JSON.parse(fs.readFileSync(path.join(EXT_DIR, 'manifest.chrome.json'), 'utf8'));
  const firefoxManifest = JSON.parse(fs.readFileSync(path.join(EXT_DIR, 'manifest.firefox.json'), 'utf8'));
  const nativeHost = JSON.parse(fs.readFileSync(path.join(EXT_DIR, 'native-messaging/com.flx.daemon.json.template'), 'utf8'));
  const safariPlist = fs.readFileSync(path.join(EXT_DIR, 'safari/Info.plist.template'), 'utf8');

  assert.equal(chromeManifest.manifest_version, 3);
  for (const perm of ['proxy', 'contextMenus', 'storage', 'nativeMessaging', 'tabs']) {
    assert.ok(chromeManifest.permissions.includes(perm), `Chrome manifest missing permission: ${perm}`);
  }
  assert.equal(chromeManifest.action.default_popup, 'popup/popup.html');

  assert.equal(firefoxManifest.manifest_version, 3);
  for (const perm of ['proxy', 'contextMenus', 'storage', 'nativeMessaging', 'tabs', 'contextualIdentities']) {
    assert.ok(firefoxManifest.permissions.includes(perm), `Firefox manifest missing permission: ${perm}`);
  }
  assert.ok(firefoxManifest.browser_specific_settings && firefoxManifest.browser_specific_settings.gecko.id, 'Firefox gecko id missing');

  assert.equal(nativeHost.name, 'com.flx.daemon');
  assert.equal(nativeHost.type, 'stdio');
  assert.ok(safariPlist.includes('com.apple.Safari.web-extension'), 'Safari Info.plist missing web-extension point');
  assert.ok(safariPlist.includes('com.flx.daemon'), 'Safari Info.plist missing native messaging host');

  return { passed: true, manifestsValidated: 4 };
}

/* ==========================================================================
   Gate 2 — Static Gate (Zero Emoji, ES2017, 100% Logical CSS, Zero Infinite)
   ========================================================================== */

function stripJsCommentsAndStrings(src) {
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

function runGate2Static() {
  const allFiles = walkFiles(EXT_DIR, ['.html', '.css', '.js', '.json', '.svg', '.template']);
  const emojiRe = /[\p{Extended_Pictographic}\u{1F1E6}-\u{1F1FF}\u{FE0F}]/gu;
  const emojiViolations = [];
  for (const file of allFiles) {
    const lines = fs.readFileSync(file, 'utf8').split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      const m = lines[i].match(emojiRe);
      if (m) emojiViolations.push({ file: path.relative(EXT_DIR, file), line: i + 1, chars: m });
    }
  }

  const jsFiles = walkFiles(EXT_DIR, ['.js']);
  const htmlFiles = walkFiles(EXT_DIR, ['.html']);
  const jsViolations = [];
  for (const file of jsFiles) {
    const stripped = stripJsCommentsAndStrings(fs.readFileSync(file, 'utf8'));
    const lines = stripped.split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      if (lines[i].includes('??') || lines[i].includes('?.')) {
        jsViolations.push({ file: path.relative(EXT_DIR, file), line: i + 1, snippet: lines[i].trim() });
      }
      if (/\beval\s*\(|new\s+Function\s*\(/.test(lines[i])) {
        jsViolations.push({ file: path.relative(EXT_DIR, file), line: i + 1, snippet: `XSS/eval forbidden: ${lines[i].trim()}` });
      }
      if (/\.replace\s*\([^)]*\)\s*\.replace\s*\(/.test(lines[i])) {
        jsViolations.push({ file: path.relative(EXT_DIR, file), line: i + 1, snippet: `L-013 chained .replace() forbidden: ${lines[i].trim()}` });
      }
    }
    const collapsed = stripped.replace(/\s+/g, ' ');
    if (/\.replace\s*\([^)]*\)\s*\.replace\s*\(/.test(collapsed)) {
      jsViolations.push({ file: path.relative(EXT_DIR, file), line: 1, snippet: 'L-013 multiline chained .replace() forbidden' });
    }
  }
  const inlineScriptRe = /<script\b(?![^>]*\bsrc\s*=)[^>]*>([\s\S]*?)<\/script>/gi;
  for (const file of htmlFiles) {
    const html = fs.readFileSync(file, 'utf8');
    let match;
    while ((match = inlineScriptRe.exec(html)) !== null) {
      const prefixLines = html.slice(0, match.index).split('\n').length;
      const stripped = stripJsCommentsAndStrings(match[1]);
      const lines = stripped.split('\n');
      for (let i = 0; i < lines.length; i += 1) {
        if (lines[i].includes('??') || lines[i].includes('?.')) {
          jsViolations.push({ file: `${path.relative(EXT_DIR, file)} (inline <script>)`, line: prefixLines + i, snippet: lines[i].trim() });
        }
      }
    }
  }

  const cssFiles = walkFiles(EXT_DIR, ['.css']);
  const physicalRe = /(?:^|[;{\s])(margin-left|margin-right|padding-left|padding-right|border-left|border-right|left|right)\s*:/i;
  const infiniteRe = /\binfinite\b/i;
  const cssViolations = [];
  for (const file of cssFiles) {
    const src = fs.readFileSync(file, 'utf8');
    const lines = src.split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      const trimmed = lines[i].trim();
      if (trimmed.startsWith('/*') || trimmed.startsWith('*')) continue;
      if (physicalRe.test(lines[i])) {
        cssViolations.push({ type: 'physical-css', file: path.relative(EXT_DIR, file), line: i + 1, snippet: trimmed });
      }
      if (infiniteRe.test(lines[i])) {
        cssViolations.push({ type: 'infinite-animation', file: path.relative(EXT_DIR, file), line: i + 1, snippet: trimmed });
      }
    }
    if (/\*\s*\{[^}]*transition\s*:[^}]*(background|color)/i.test(src)) {
      cssViolations.push({ type: 'global-theme-transition', file: path.relative(EXT_DIR, file), line: 1 });
    }
  }

  return {
    passed: emojiViolations.length === 0 && jsViolations.length === 0 && cssViolations.length === 0,
    filesScanned: allFiles.length,
    jsFilesScanned: jsFiles.length,
    cssFilesScanned: cssFiles.length,
    emojiViolations,
    jsViolations,
    cssViolations
  };
}

/* ==========================================================================
   Gate 3 — Unit Tests: Firefox Tab/Container Router & Dual-Layer RPC Adapter
   ========================================================================== */

async function runGate3UnitTests(rpcUrl) {
  const { createTabRouter } = require(path.join(EXT_DIR, 'src/tab-router.js'));
  const { createRpcClient } = require(path.join(EXT_DIR, 'src/rpc-adapter.js'));
  const i18n = require(path.join(EXT_DIR, 'src/i18n.js'));

  const router = createTabRouter({
    enabled: true,
    globalMode: 'rule',
    globalExitId: 'sg-edge-01',
    exits: {
      'jp-tokyo-01': { id: 'jp-tokyo-01', type: 'socks', host: '127.0.0.1', port: 10811 },
      'us-sanjose-01': { id: 'us-sanjose-01', type: 'socks', host: '127.0.0.1', port: 10812 },
      'sg-edge-01': { id: 'sg-edge-01', type: 'socks', host: '127.0.0.1', port: 10813 },
      'de-fra-01': { id: 'de-fra-01', type: 'socks', host: '127.0.0.1', port: 10814 }
    }
  });

  /* Tab A -> JP, Tab B -> US, Container -> DE, Tab C -> global SG fallback */
  router.setTabExit(101, 'jp-tokyo-01');
  router.setTabExit(202, 'us-sanjose-01');
  router.setContainerExit('firefox-container-work', 'de-fra-01');

  const resTabA = router.resolveRequestWithMeta({ tabId: 101, url: 'https://ipinfo.io/json' });
  assert.equal(resTabA.source, 'tab_override');
  assert.equal(resTabA.exitId, 'jp-tokyo-01');
  assert.equal(resTabA.proxyInfo.port, 10811);
  assert.equal(resTabA.proxyInfo.proxyDNS, true);

  const resTabB = router.resolveRequestWithMeta({ tabId: 202, url: 'https://ipinfo.io/json' });
  assert.equal(resTabB.source, 'tab_override');
  assert.equal(resTabB.exitId, 'us-sanjose-01');
  assert.equal(resTabB.proxyInfo.port, 10812);

  const resContainer = router.resolveRequestWithMeta({ tabId: 303, cookieStoreId: 'firefox-container-work', url: 'https://example.org/' });
  assert.equal(resContainer.source, 'container_override');
  assert.equal(resContainer.exitId, 'de-fra-01');
  assert.equal(resContainer.proxyInfo.port, 10814);

  const resGlobal = router.resolveRequestWithMeta({ tabId: 404, url: 'https://github.com/' });
  assert.equal(resGlobal.source, 'mode_rule_default');
  assert.equal(resGlobal.exitId, 'sg-edge-01');
  assert.equal(resGlobal.proxyInfo.port, 10813);

  /* Anti-Self-Lockout Pin: localhost / 127.0.0.1 / ::1 MUST stay direct even on pinned tab */
  const resPin = router.resolveRequestWithMeta({ tabId: 101, url: 'http://127.0.0.1:9099/rpc' });
  assert.equal(resPin.source, 'anti_self_lockout_pin');
  assert.equal(resPin.proxyInfo.type, 'direct');

  /* Domain temporary split rule + TTL expiry */
  const t0 = 1700000000000;
  router.addTempDomainRule('openai.com', 'us-sanjose-01', 60000, t0);
  const resTempActive = router.resolveRequestWithMeta({ tabId: 404, url: 'https://api.openai.com/v1' }, t0 + 10000);
  assert.equal(resTempActive.source, 'domain_temp_rule');
  assert.equal(resTempActive.exitId, 'us-sanjose-01');
  const resTempExpired = router.resolveRequestWithMeta({ tabId: 404, url: 'https://api.openai.com/v1' }, t0 + 61000);
  assert.equal(resTempExpired.source, 'mode_rule_default');
  assert.equal(resTempExpired.exitId, 'sg-edge-01');

  /* RPC Adapter: Capability Token Auth + Dual-Layer Envelope + Standalone Lite Fallback */
  const goodClient = createRpcClient({ rpcUrl, token: CAPABILITY_TOKEN, locale: 'zh-Hans', transport: 'http' });
  const stEnv = await goodClient.getStatus('zh-Hans');
  assert.equal(stEnv.ok, true);
  assert.equal(stEnv.code, 'OK');
  assert.equal(stEnv.active_locale, 'zh-Hans');
  assert.equal(stEnv.facts.selected_outbound, 'jp-tokyo-01');
  assert.ok(i18n.renderEnvelopeMessage(stEnv, 'zh-Hans').includes('控制平面运行中'));

  const badClient = createRpcClient({ rpcUrl, token: 'wrong-token', locale: 'en', transport: 'http' });
  const unauthEnv = await badClient.getStatus('en');
  assert.equal(unauthEnv.ok, false);
  assert.equal(unauthEnv.code, 'UNAUTHORIZED');

  const offlineClient = createRpcClient({ rpcUrl: 'http://127.0.0.1:1/rpc', token: CAPABILITY_TOKEN, locale: 'en', transport: 'http', timeoutMs: 400 });
  const downEnv = await offlineClient.getStatus('en');
  assert.equal(downEnv.ok, false);
  assert.equal(downEnv.code, 'DAEMON_UNREACHABLE');
  assert.equal(offlineClient.getMode(), 'lite');

  /* Wave 5 RPC Contracts: heal.run, mesh.status, mesh.peers */
  const healOk = await goodClient.runHeal('github.com:443', {}, 'en');
  assert.equal(healOk.ok, true);
  assert.equal(healOk.facts.report.state, 'healthy_verified');
  assert.equal(healOk.facts.report.winning_candidate, 'jp-tokyo-01');
  assert.ok(healOk.facts.report.verified_bidirectional_bytes > 0);

  const healPending = await goodClient.runHeal('pending.example.com:443', {}, 'en');
  assert.equal(healPending.ok, true);
  assert.equal(healPending.facts.report.state, 'pending_verify');
  assert.equal(healPending.facts.report.verified_bidirectional_bytes, 0);

  const meshStatusEnv = await goodClient.getMeshStatus('en');
  assert.equal(meshStatusEnv.ok, true);
  assert.equal(meshStatusEnv.facts.mesh.overall_truth, 'direct_verified');
  assert.equal(meshStatusEnv.facts.mesh.magic_dns_suffix, 'flx-home.flx.mesh');

  const meshPeersEnv = await goodClient.listMeshPeers('en');
  assert.equal(meshPeersEnv.ok, true);
  assert.equal(meshPeersEnv.facts.peers.length, 2);

  /* Wave 8B RPC Contracts bound 1:1 against repo-root contracts/rpc-contract-vectors.json */
  const liqStatus = await goodClient.getLiquidStatus('en');
  assert.equal(liqStatus.ok, true);
  assertMatchesContractVector('liquid.status', liqStatus);
  assert.equal(liqStatus.facts.liquid.end_state_truth, 'verified');

  const liqRoute = await goodClient.probeLiquidRoute('github.com', 'ControlTunnel', 'en');
  assert.equal(liqRoute.ok, true);
  assertMatchesContractVector('liquid.route', liqRoute);
  assert.equal(liqRoute.facts.decision.selected_kind, 'peer_single_hop_egress');
  assert.equal(liqRoute.facts.decision.estimated_rtt_ms, 29);
  assert.equal(liqRoute.facts.decision.end_state_truth, 'verified');

  const liqPinned = await goodClient.probeLiquidRoute('127.0.0.1', 'ControlTunnel', 'en');
  assert.equal(liqPinned.ok, true);
  assertMatchesContractVector('liquid.route', liqPinned);
  assert.equal(liqPinned.facts.decision.selected_kind, 'pinned_bypass');

  const liqPolicy = await goodClient.setLiquidPolicy({ share_egress: 'always' }, 'en');
  assert.equal(liqPolicy.ok, true);
  assertMatchesContractVector('liquid.policy', liqPolicy);
  assert.equal(liqPolicy.facts.liquid.share_egress, 'always');

  const liqTainted = await goodClient.call('liquid.policy', CONTRACT_VECTORS.rpc_methods['liquid.policy'].taint_rejection_params, 'en');
  assert.equal(liqTainted.ok, false);
  assert.equal(liqTainted.code, CONTRACT_VECTORS.rpc_methods['liquid.policy'].taint_expected_code);

  /* Negative contract guard: raw pair.create missing relay_url MUST fail with INVALID_ARGUMENT (matching handlers_pair.rs) */
  const pairMissingRelay = await goodClient.call('pair.create', { ttl_secs: 300, actor_kind: 'human', actor_id: 'browser-ext', trust: 'trusted_user' }, 'en');
  assert.equal(pairMissingRelay.ok, false);
  assert.equal(pairMissingRelay.code, 'INVALID_ARGUMENT');

  const pairCreated = await goodClient.createPairUri('', 300, 'en');
  assert.equal(pairCreated.ok, true);
  assertMatchesContractVector('pair.create', pairCreated);
  assert.ok(String(pairCreated.facts.uri).startsWith('flx://pair?'));
  assert.equal(pairCreated.facts.relay_url, 'https://relay.flx.example');
  assert.ok(String(pairCreated.facts.token_fingerprint_sha256).length >= 16);
  assert.ok(String(pairCreated.facts.routing_tag).length >= 8);
  assert.equal(pairCreated.facts.auth_domain_separated, true);
  assert.equal(pairCreated.facts.zero_audit_plaintext, true);
  assert.ok(typeof pairCreated.facts.expires_at === 'number' && pairCreated.facts.expires_at > 1700000000 && pairCreated.facts.expires_at < 100000000000, 'expires_at must be Unix seconds');
  assert.equal(Object.prototype.hasOwnProperty.call(pairCreated.facts, 'domain_tag'), false);
  assert.equal(Object.prototype.hasOwnProperty.call(pairCreated.facts, 'expires_at_unix_ms'), false);

  const pairInspected = await goodClient.inspectPairUri(pairCreated.facts.uri, 'en');
  assert.equal(pairInspected.ok, true);
  assertMatchesContractVector('pair.inspect', pairInspected);
  assert.equal(pairInspected.facts.valid, true);
  assert.equal(pairInspected.facts.auth_domain_separated, true);

  return { passed: true, assertionsPassed: 56, contractVectorSchema: CONTRACT_VECTORS.$schema_version };
}

/* ==========================================================================
   Main Runner
   ========================================================================== */

async function main() {
  fs.mkdirSync(EVIDENCE_DIR, { recursive: true });
  const srv = await startTestServer();
  let browser;
  try {
    const g1 = runGate1Manifests();
    const g2 = runGate2Static();
    const g3 = await runGate3UnitTests(srv.rpcUrl);

    browser = await launchChrome();
    await browser.setViewport(360, 520);

    const encRpc = encodeURIComponent(srv.rpcUrl);
    const encTok = encodeURIComponent(CAPABILITY_TOKEN);

    /* Gate 4 — Multi-Locale 360x520 Overflow, RTL Tech Isolation, Tri-State Atomic Theme & Anti-Lost Popover */
    const locales = ['zh-Hans', 'en', 'de', 'ar'];
    const layoutFailures = [];
    for (const loc of locales) {
      await browser.emulateColorScheme('dark');
      const url = `${srv.baseUrl}/popup/popup.html?lang=${loc}&theme=dark&rpc=${encRpc}&token=${encTok}`;
      await browser.navigate(url);
      const metrics = await browser.evalJs(`(() => {
        const doc = document.documentElement;
        const body = document.body;
        const selects = document.querySelectorAll('select').length;
        const techEls = Array.from(document.querySelectorAll('[data-tech-field="1"]'));
        const badTech = [];
        for (const el of techEls) {
          const st = getComputedStyle(el);
          if (st.display === 'none' || el.offsetParent === null) continue;
          if (el.getAttribute('dir') !== 'ltr' || st.unicodeBidi !== 'isolate') {
            badTech.push({ text: el.textContent, dir: el.getAttribute('dir'), bidi: st.unicodeBidi });
          }
        }
        return {
          scrollWidth: doc.scrollWidth,
          clientWidth: doc.clientWidth,
          scrollHeight: doc.scrollHeight,
          clientHeight: doc.clientHeight,
          bodyScrollWidth: body.scrollWidth,
          dir: doc.dir,
          selects,
          badTech
        };
      })()`);
      if (metrics.scrollWidth !== metrics.clientWidth || metrics.bodyScrollWidth > metrics.clientWidth || metrics.scrollHeight > metrics.clientHeight) {
        layoutFailures.push(`Overflow in ${loc}: ${JSON.stringify(metrics)}`);
      }
      const expectedDir = loc === 'ar' ? 'rtl' : 'ltr';
      if (metrics.dir !== expectedDir) layoutFailures.push(`Dir mismatch in ${loc}: ${metrics.dir}`);
      if (metrics.selects !== 0) layoutFailures.push(`Native select found in ${loc}`);
      if (loc === 'ar' && metrics.badTech.length > 0) {
        layoutFailures.push(`RTL tech isolation failed: ${JSON.stringify(metrics.badTech)}`);
      }
    }

    /* Six-Theme Engine + Atomic Focus, Scroll, DOM Identity & 0-Animation Preservation */
    await browser.emulateColorScheme('dark');
    await browser.navigate(`${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=system&rpc=${encRpc}&token=${encTok}`);
    const sysDark = await browser.evalJs(`({
      mode: document.documentElement.getAttribute('data-theme-mode'),
      theme: document.documentElement.getAttribute('data-theme'),
      scheme: document.documentElement.style.colorScheme,
      bg: getComputedStyle(document.body).backgroundColor
    })`);
    if (sysDark.mode !== 'system' || sysDark.theme !== 'dark' || sysDark.scheme !== 'dark' || sysDark.bg !== 'rgb(17, 19, 22)') {
      layoutFailures.push(`System-dark mismatch: ${JSON.stringify(sysDark)}`);
    }

    const expectedThemes = [
      { id: 'light', bg: 'rgb(255, 255, 255)', scheme: 'light' },
      { id: 'dark', bg: 'rgb(17, 19, 22)', scheme: 'dark' },
      { id: 'midnight', bg: 'rgb(11, 16, 27)', scheme: 'dark' },
      { id: 'warm-paper', bg: 'rgb(247, 244, 238)', scheme: 'light' },
      { id: 'high-contrast', bg: 'rgb(0, 0, 0)', scheme: 'dark' }
    ];
    const atomicSteps = await browser.evalJs(`((expected) => {
      window.__FLX_EXT_TEST_API__.openLanguagePopover();
      const inp = document.getElementById('ext-lang-search');
      const body = document.querySelector('.ext-popover-body');
      const topbarRef = document.querySelector('.ext-topbar');
      body.scrollTop = 36;
      inp.focus();
      const beforeScroll = body.scrollTop;
      const steps = [];
      for (const exp of expected) {
        window.__FLX_EXT_TEST_API__.setThemeMode(exp.id);
        const runningAnims = (document.getAnimations ? document.getAnimations() : []).filter((a) => a.playState === 'running').length;
        steps.push({
          id: exp.id,
          stillFocused: document.activeElement === inp,
          scrollPreserved: body.scrollTop === beforeScroll,
          sameDomShell: document.querySelector('.ext-topbar') === topbarRef,
          runningAnims,
          bg: getComputedStyle(document.body).backgroundColor,
          theme: document.documentElement.getAttribute('data-theme'),
          mode: document.documentElement.getAttribute('data-theme-mode'),
          scheme: document.documentElement.style.colorScheme
        });
      }
      window.__FLX_EXT_TEST_API__.closePopover();
      return steps;
    })(${JSON.stringify(expectedThemes)})`);
    for (let i = 0; i < expectedThemes.length; i += 1) {
      const exp = expectedThemes[i];
      const got = atomicSteps[i];
      if (!got || !got.stillFocused || !got.scrollPreserved || !got.sameDomShell || got.runningAnims !== 0 || got.bg !== exp.bg || got.theme !== exp.id || got.mode !== exp.id || got.scheme !== exp.scheme) {
        layoutFailures.push(`Atomic 6-theme switch failed for ${exp.id}: ${JSON.stringify(got)}`);
      }
    }

    const themeGridIds = await browser.evalJs(`(() => {
      window.__FLX_EXT_TEST_API__.openThemePopover();
      const ids = Array.from(document.querySelectorAll('.ext-theme-opt')).map((el) => el.getAttribute('data-theme-id'));
      const overflow = document.documentElement.scrollWidth !== document.documentElement.clientWidth;
      window.__FLX_EXT_TEST_API__.closePopover();
      return { ids, overflow };
    })()`);
    const expectedIds = ['system', 'light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];
    if (JSON.stringify(themeGridIds.ids) !== JSON.stringify(expectedIds) || themeGridIds.overflow) {
      layoutFailures.push(`Theme popover 6-theme grid check failed: ${JSON.stringify(themeGridIds)}`);
    }

    await browser.evalJs(`window.__FLX_EXT_TEST_API__.setThemeMode('system')`);
    await browser.emulateColorScheme('light');
    await sleep(140);
    const sysLight = await browser.evalJs(`({
      mode: document.documentElement.getAttribute('data-theme-mode'),
      theme: document.documentElement.getAttribute('data-theme'),
      scheme: document.documentElement.style.colorScheme,
      bg: getComputedStyle(document.body).backgroundColor
    })`);
    if (sysLight.mode !== 'system' || sysLight.theme !== 'light' || sysLight.scheme !== 'light' || sysLight.bg !== 'rgb(255, 255, 255)') {
      layoutFailures.push(`System-light live follow failed: ${JSON.stringify(sysLight)}`);
    }

    /* Anti-Lost Language Popover Check */
    const langCheck = await browser.evalJs(`(() => {
      window.__FLX_EXT_TEST_API__.openLanguagePopover();
      const opts = Array.from(document.querySelectorAll('.ext-popover-opt')).map((el) => ({
        id: el.getAttribute('data-opt-id'),
        title: (el.querySelector('.ext-popover-opt-title') || {}).textContent || ''
      }));
      window.__FLX_EXT_TEST_API__.closePopover();
      return {
        firstId: opts[0] ? opts[0].id : null,
        count: opts.length,
        hasJa: opts.some((o) => o.id === 'ja' && o.title === '\u65e5\u672c\u8a9e'),
        hasAr: opts.some((o) => o.id === 'ar' && o.title === '\u0627\u0644\u0639\u0631\u0628\u064a\u0629'),
        hasDe: opts.some((o) => o.id === 'de' && o.title === 'Deutsch')
      };
    })()`);
    if (langCheck.firstId !== 'system' || !langCheck.hasJa || !langCheck.hasAr || !langCheck.hasDe || langCheck.count < 30) {
      layoutFailures.push(`Anti-lost language popover failed: ${JSON.stringify(langCheck)}`);
    }

    /* Wave 5 Heal End-State Truth + Mesh Quiet Empty Collapse & Peer Switch Check */
    await browser.emulateColorScheme('dark');
    await browser.navigate(`${srv.baseUrl}/popup/popup.html?lang=en&theme=dark&rpc=${encRpc}&token=${encTok}`);
    const wave5ExtCheck = await browser.evalJs(`(async () => {
      await window.__FLX_EXT_TEST_API__.runSiteHeal('pending.example.com:443');
      const pendEl = document.querySelector('[data-role="ext-heal-truth"]');
      const pendIsGreen = pendEl ? (pendEl.classList.contains('is-success') || pendEl.getAttribute('data-truth-green') === 'true') : true;

      await window.__FLX_EXT_TEST_API__.runSiteHeal('github.com:443');
      const okEl = document.querySelector('[data-role="ext-heal-truth"]');
      const okIsGreen = okEl ? (okEl.classList.contains('is-success') && okEl.getAttribute('data-truth-green') === 'true') : false;
      const healOverflow = document.documentElement.scrollWidth !== document.documentElement.clientWidth || document.documentElement.scrollHeight > document.documentElement.clientHeight;

      window.__FLX_EXT_TEST_API__.openMeshPopover();
      const meshOpts = document.querySelectorAll('[data-action="pick-mesh-peer"]').length;
      await window.__FLX_EXT_TEST_API__.selectMeshPeer('flx://peer/a1b2c3d4e5f60718', 'studio-nas');
      const routedText = document.querySelector('[data-role="ext-mesh-row"]').innerText || '';

      window.__FLX_EXT_TEST_API__.setMeshState({ overall_truth: 'pending_verify', peer_count: 0 }, []);
      const emptyCollapsed = Boolean(document.querySelector('[data-role="ext-mesh-row"][data-mesh-empty="1"]'));
      const emptyNotGreen = Boolean(document.querySelector('[data-role="ext-mesh-row"] [data-truth-green="false"]'));

      return { pendIsGreen, okIsGreen, healOverflow, meshOpts, routedToNas: routedText.includes('studio-nas'), emptyCollapsed, emptyNotGreen };
    })()`);
    if (wave5ExtCheck.pendIsGreen || !wave5ExtCheck.okIsGreen || wave5ExtCheck.healOverflow || wave5ExtCheck.meshOpts < 3 || !wave5ExtCheck.routedToNas || !wave5ExtCheck.emptyCollapsed || !wave5ExtCheck.emptyNotGreen) {
      layoutFailures.push(`Wave 5 extension heal/mesh check failed: ${JSON.stringify(wave5ExtCheck)}`);
    }

    /* Wave 8B Liquid Route End-State Truth + Fail-Closed + Lite Graceful Fallback + One-Click Pair L-014 Zero Leak */
    await browser.emulateColorScheme('dark');
    await browser.navigate(`${srv.baseUrl}/popup/popup.html?lang=en&theme=dark&rpc=${encRpc}&token=${encTok}`);
    const wave8bExtCheck = await browser.evalJs(`(async () => {
      const st0 = window.__FLX_EXT_TEST_API__.getState();
      const liquidStatusUnpacked = Boolean(st0.liquidStatus && st0.liquidStatus.local_node_id && st0.liquidStatus.end_state_truth === 'verified');
      const initEl = document.querySelector('[data-role="ext-liquid-truth"]');
      const initRttText = (document.querySelector('[data-role="ext-liquid-rtt"]') || {}).textContent || '';
      const initGreen = initEl ? initEl.getAttribute('data-truth-green') === 'true' : false;
      const initKind = initEl ? initEl.getAttribute('data-liquid-kind') : '';
      const initRttOk = initRttText.includes('29 ms');

      /* Fail-closed invariant: missing/unknown selected_kind MUST resolve to 'unreachable' and never turn green */
      const normMissing = window.__FLX_EXT_TEST_API__.normalizeLiquidKind(undefined);
      const normEmpty = window.__FLX_EXT_TEST_API__.normalizeLiquidKind('');
      const normUnknown = window.__FLX_EXT_TEST_API__.normalizeLiquidKind('future_unknown_route');
      window.__FLX_EXT_TEST_API__.setLiquidRoute({ selected_kind: 'future_unknown_route', end_state_truth: 'verified', estimated_rtt_ms: 12 });
      const failClosedEl = document.querySelector('[data-role="ext-liquid-truth"]');
      const failClosedOk = normMissing === 'unreachable'
        && normEmpty === 'unreachable'
        && normUnknown === 'unreachable'
        && Boolean(failClosedEl && failClosedEl.getAttribute('data-liquid-kind') === 'unreachable' && failClosedEl.getAttribute('data-truth-green') === 'false');

      await window.__FLX_EXT_TEST_API__.probeLiquidRoute('degraded.example.com', 'ControlTunnel');
      const degEl = document.querySelector('[data-role="ext-liquid-truth"]');
      const degNotGreen = degEl ? degEl.getAttribute('data-truth-green') === 'false' && degEl.classList.contains('is-amber') : false;

      await window.__FLX_EXT_TEST_API__.probeLiquidRoute('127.0.0.1', 'ControlTunnel');
      const pinEl = document.querySelector('[data-role="ext-liquid-truth"]');
      const pinKind = pinEl ? pinEl.getAttribute('data-liquid-kind') : '';

      window.__FLX_EXT_TEST_API__.openPairPopover();
      await window.__FLX_EXT_TEST_API__.createPairCode();
      const fpText = (document.querySelector('[data-role="ext-pair-fp"]') || {}).textContent || '';
      const routingTagText = (document.querySelector('[data-role="ext-pair-routing-tag"]') || {}).textContent || '';
      const relayText = (document.querySelector('[data-role="ext-pair-relay"]') || {}).textContent || '';
      const domSepAttr = (document.querySelector('[data-role="ext-pair-domain-sep"]') || {}).getAttribute ? document.querySelector('[data-role="ext-pair-domain-sep"]').getAttribute('data-auth-domain-separated') : '';
      const stAfterPair = window.__FLX_EXT_TEST_API__.getState();
      const pairMetaCanonical = Boolean(
        stAfterPair.pairMeta
        && stAfterPair.pairMeta.routing_tag
        && stAfterPair.pairMeta.relay_url === 'https://relay.flx.example'
        && stAfterPair.pairMeta.auth_domain_separated === true
        && typeof stAfterPair.pairMeta.expires_at === 'number'
        && stAfterPair.pairMeta.expires_at > 1700000000
        && stAfterPair.pairMeta.expires_at < 100000000000
        && !Object.prototype.hasOwnProperty.call(stAfterPair.pairMeta, 'domain_tag')
        && !Object.prototype.hasOwnProperty.call(stAfterPair.pairMeta, 'expires_at_unix_ms')
      );
      const lastEnvDump = JSON.stringify(stAfterPair.lastEnvelope || {});
      const stateDump = JSON.stringify(stAfterPair);
      const domHtml = document.documentElement.innerHTML;
      let lsDump = '';
      for (let i = 0; i < localStorage.length; i += 1) {
        const k = localStorage.key(i);
        lsDump += k + '=' + localStorage.getItem(k) + ';';
      }
      const lastEnvNoLeak = !lastEnvDump.includes('flx://pair?') && !lastEnvDump.includes('token=') && !lastEnvDump.includes('deadbeef0000');
      const noTokenLeak = lastEnvNoLeak
        && !stateDump.includes('flx://pair?')
        && !stateDump.includes('token=')
        && !domHtml.includes('deadbeef0000')
        && !domHtml.includes('flx://pair?')
        && !lsDump.includes('deadbeef0000')
        && !lsDump.includes('flx://pair');
      const copiedOk = window.__FLX_EXT_TEST_API__.copyEphemeralPairUri();
      const pairOverflow = document.documentElement.scrollWidth !== document.documentElement.clientWidth || document.documentElement.scrollHeight > document.documentElement.clientHeight;
      window.__FLX_EXT_TEST_API__.closePopover();
      const clearedAfterDismiss = window.__FLX_EXT_TEST_API__.getState().pairMeta === null && window.__FLX_EXT_TEST_API__.copyEphemeralPairUri() === false;

      window.__FLX_EXT_TEST_API__.setLiteMode(true);
      const liteEl = document.querySelector('[data-role="ext-liquid-truth"]');
      const liteReadOnlyNotGreen = liteEl ? liteEl.getAttribute('data-truth-green') === 'false' && liteEl.getAttribute('data-liquid-truth') === 'lite' : false;
      const liteOverflow = document.documentElement.scrollWidth !== document.documentElement.clientWidth || document.documentElement.scrollHeight > document.documentElement.clientHeight;

      return {
        liquidStatusUnpacked,
        initGreen,
        initKind,
        initRttOk,
        failClosedOk,
        degNotGreen,
        pinKind,
        fpHasPrefix: fpText.startsWith('fp:'),
        routingTagPresent: routingTagText.length >= 8,
        relayPresent: relayText === 'https://relay.flx.example',
        domSepTrue: domSepAttr === 'true',
        pairMetaCanonical,
        lastEnvNoLeak,
        noTokenLeak,
        copiedOk,
        clearedAfterDismiss,
        pairOverflow,
        liteReadOnlyNotGreen,
        liteOverflow
      };
    })()`);
    if (!wave8bExtCheck.liquidStatusUnpacked || !wave8bExtCheck.initGreen || wave8bExtCheck.initKind !== 'peer_single_hop_egress' || !wave8bExtCheck.initRttOk || !wave8bExtCheck.failClosedOk || !wave8bExtCheck.degNotGreen || wave8bExtCheck.pinKind !== 'pinned_bypass' || !wave8bExtCheck.fpHasPrefix || !wave8bExtCheck.routingTagPresent || !wave8bExtCheck.relayPresent || !wave8bExtCheck.domSepTrue || !wave8bExtCheck.pairMetaCanonical || !wave8bExtCheck.lastEnvNoLeak || !wave8bExtCheck.noTokenLeak || !wave8bExtCheck.copiedOk || !wave8bExtCheck.clearedAfterDismiss || wave8bExtCheck.pairOverflow || !wave8bExtCheck.liteReadOnlyNotGreen || wave8bExtCheck.liteOverflow) {
      layoutFailures.push(`Wave 8B extension liquid/pair check failed: ${JSON.stringify(wave8bExtCheck)}`);
    }

    const g4 = { passed: layoutFailures.length === 0, localesChecked: locales.length, wave5ExtCheck, wave8bExtCheck, failures: layoutFailures };

    /* Gate 5 — Behavioral Render-Level i18n Probe */
    const i18nFailures = [];
    await browser.emulateColorScheme('dark');
    await browser.navigate(`${srv.baseUrl}/popup/popup.html?lang=en&theme=dark&rpc=${encRpc}&token=${encTok}`);
    const enProbe = await browser.evalJs(`(() => {
      window.__FLX_EXT_TEST_API__.ingestEnvelope({
        ok: true,
        code: 'OK',
        facts: { state_version: 9, mode: 'rule', selected_outbound: 'jp-tokyo-01' },
        active_locale: 'en',
        direction: 'ltr',
        message_key: 'status.running',
        params: { mode: 'rule', outbound: 'jp-tokyo-01' },
        message: 'Kernel envelope verified via JP Tokyo (38 ms)'
      });
      const text = document.getElementById('flx-ext-root').innerText || '';
      const cjk = text.match(/[\\u4E00-\\u9FFF\\u3400-\\u4DBF\\u3000-\\u303F\\uFF00-\\uFFEF]/g) || [];
      return {
        verbatim: text.includes('Kernel envelope verified via JP Tokyo (38 ms)'),
        cjkCount: cjk.length
      };
    })()`);
    if (!enProbe.verbatim || enProbe.cjkCount !== 0) {
      i18nFailures.push(`EN probe failed: ${JSON.stringify(enProbe)}`);
    }

    await browser.navigate(`${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=dark&rpc=${encRpc}&token=${encTok}`);
    const zhProbe = await browser.evalJs(`(() => {
      const sentinel = '内核双层信封验证通过，出口稳定无丢包（38 ms）';
      window.__FLX_EXT_TEST_API__.ingestEnvelope({
        ok: true,
        code: 'OK',
        facts: { state_version: 10, mode: 'rule', selected_outbound: 'jp-tokyo-01' },
        active_locale: 'zh-Hans',
        direction: 'ltr',
        message_key: 'status.running',
        params: {},
        message: sentinel
      });
      const text = document.getElementById('flx-ext-root').innerText || '';
      const enSentences = text.match(/\\b[A-Z][a-z]{2,}\\s+[a-z]{2,}\\s+[a-z]{2,}\\b/g) || [];
      return { verbatim: text.includes(sentinel), enSentences };
    })()`);
    if (!zhProbe.verbatim || zhProbe.enSentences.length !== 0) {
      i18nFailures.push(`zh-Hans probe failed: ${JSON.stringify(zhProbe)}`);
    }
    const g5 = { passed: i18nFailures.length === 0, enCjkCount: enProbe.cjkCount, failures: i18nFailures };

    /* Gate 6 — Three-Layer Zero-Flicker Gate (MutationObserver=0, 0 running animations, 3s Idle Diff=0.0000%) */
    const flickerFailures = [];
    await browser.navigate(`${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=dark&rpc=${encRpc}&token=${encTok}`);
    const mutResult = await browser.evalJs(`(() => {
      const target = document.getElementById('flx-ext-root');
      let count = 0;
      const obs = new MutationObserver((records) => { count += records.length; });
      obs.observe(target, { childList: true, subtree: true, attributes: true, characterData: true });
      window.__FLX_EXT_TEST_API__.rerenderSameState();
      window.__FLX_EXT_TEST_API__.rerenderSameState();
      const extra = obs.takeRecords();
      count += extra.length;
      obs.disconnect();
      const runningAnims = (document.getAnimations ? document.getAnimations() : []).filter((a) => a.playState === 'running').length;
      return { mutations: count, runningAnims };
    })()`);
    if (mutResult.mutations !== 0) flickerFailures.push(`MutationObserver expected 0, got ${mutResult.mutations}`);
    if (mutResult.runningAnims !== 0) flickerFailures.push(`Running animations expected 0, got ${mutResult.runningAnims}`);

    /* 3-second idle pixel diff across all 5 solid themes */
    const solidThemes = ['dark', 'light', 'midnight', 'warm-paper', 'high-contrast'];
    const idleDiffByTheme = {};
    for (const tm of solidThemes) {
      await browser.evalJs(`window.__FLX_EXT_TEST_API__.setThemeMode('${tm}')`);
      await sleep(180);
      const frameA = await browser.screenshotPng();
      await sleep(3050);
      const frameB = await browser.screenshotPng();
      const diff = diffPngBuffers(frameA, frameB);
      idleDiffByTheme[tm] = Number((diff.diffRatio * 100).toFixed(4));
      if (diff.diffPixels !== 0) flickerFailures.push(`${tm} 3s idle pixel diff: ${diff.diffPixels} px`);
    }

    const g6 = {
      passed: flickerFailures.length === 0,
      mutationsOnEquivalentUpdate: mutResult.mutations,
      runningAnimationsAtRest: mutResult.runningAnims,
      idleDiffByThemePct: idleDiffByTheme,
      failures: flickerFailures
    };

    /* Gate 7 — Capture Clean Headless Screenshot Evidence (< 500 KB total) */
    const shots = [];
    async function snap(fileName, url, afterJs) {
      await browser.navigate(url);
      if (afterJs) {
        await browser.evalJs(afterJs);
        await sleep(160);
      }
      const png = await browser.screenshotPng();
      const outPath = path.join(EVIDENCE_DIR, fileName);
      fs.writeFileSync(outPath, png);
      shots.push({ file: fileName, bytes: png.length });
    }

    await browser.emulateColorScheme('dark');
    await snap('01-ext-dark-zh-active-lease.png', `${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=dark&rpc=${encRpc}&token=${encTok}`);
    await snap('02-ext-light-en-empty-lease.png', `${srv.baseUrl}/popup/popup.html?lang=en&theme=light&rpc=${encRpc}&token=${encTok}`, `window.__FLX_EXT_TEST_API__.setLeases([], []); window.__FLX_EXT_TEST_API__.setMeshState({ overall_truth: 'pending_verify', peer_count: 0 }, []);`);
    await snap('03-ext-dark-de-tab-router.png', `${srv.baseUrl}/popup/popup.html?lang=de&theme=dark&browser=firefox&tabExit=us-sanjose-01&rpc=${encRpc}&token=${encTok}`, `window.__FLX_EXT_TEST_API__.runSiteHeal('github.com:443')`);
    await snap('04-ext-dark-ar-rtl-lang-popover.png', `${srv.baseUrl}/popup/popup.html?lang=ar&theme=dark&rpc=${encRpc}&token=${encTok}`, `window.__FLX_EXT_TEST_API__.openLanguagePopover()`);
    await snap('05-ext-dark-lite-fallback.png', `${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=dark&lite=1`);
    await snap('06-ext-dark-zh-mesh-popover.png', `${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=dark&rpc=${encRpc}&token=${encTok}`, `(async () => { window.__FLX_EXT_TEST_API__.openPairPopover(); await window.__FLX_EXT_TEST_API__.createPairCode(); })()`);

    const totalEvidenceBytes = shots.reduce((sum, s) => sum + s.bytes, 0);
    const g7 = {
      passed: totalEvidenceBytes < 500 * 1024,
      totalBytes: totalEvidenceBytes,
      totalKb: Number((totalEvidenceBytes / 1024).toFixed(1)),
      screenshots: shots
    };

    const report = {
      suite: 'flx-browser-extension',
      passed: g1.passed && g2.passed && g3.passed && g4.passed && g5.passed && g6.passed && g7.passed,
      gates: { g1, g2, g3, g4, g5, g6, g7 }
    };
    fs.writeFileSync(path.join(EVIDENCE_DIR, 'gate-report.json'), JSON.stringify(report, null, 2));
    console.log(JSON.stringify(report, null, 2));
    if (!report.passed) {
      process.exitCode = 1;
    }
  } finally {
    if (browser) await browser.close();
    srv.server.close();
    if (typeof srv.server.closeAllConnections === 'function') {
      srv.server.closeAllConnections();
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
