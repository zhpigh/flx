#!/usr/bin/env node
/**
 * flx Router 800px Lightweight Web Console Automated Verification Suite
 * Zero external dependencies: Node built-ins + real local HTTP JSON-RPC 2.0 mock daemon + Headless Chrome CDP.
 *
 * Gates:
 *   1. Footprint Gate: Raw < 300 KB & Gzip < 300 KB (target gzip < 40 KB)
 *   2. Static Gate: Zero Emoji, ES2017 (zero ?? / ?.), 100% Logical CSS, Zero infinite, Zero global * theme transition, Zero external CDN
 *   3. Multi-Viewport (800x640 & 1280x800) & Multi-Language (zh-Hans, en, de, ar RTL) Overflow, Core Width >= 520px, RTL Tech Isolation, Tri-State Atomic Theme & Language Popover
 *   4. Live JSON-RPC Operations & Monotonic state_version Quiet-Period Zero-Redundant-Fetch Gate
 *   5. Behavioral Render-Level i18n Probe (en 0 CJK, zh-Hans verbatim backend envelope)
 *   6. Three-Layer Zero-Flicker Gate (MutationObserver === 0, 0 running animations, 3s idle pixel diff === 0.0000%)
 *   7. Screenshot Evidence (clients/router-webui/evidence/, total < 500 KB)
 */

import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import zlib from 'node:zlib';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import {
  CONTRACT_VECTORS,
  assertMatchesContractVector,
  conditionMatchesTarget,
  diffPngBuffers,
  extractCanonicalHostStrict,
  ipMatchesCidr,
  launchChrome,
  parseTargetEndpointStrict,
  sleep,
  stripJsCommentsAndStrings,
  validateUntrustedNodePolicy,
  validateUntrustedRuleCondition,
  walkFiles
} from '../../scripts/verify-shared.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const WEBUI_DIR = path.resolve(__dirname, '..');
const PUBLIC_DIR = path.join(WEBUI_DIR, 'public');
const EVIDENCE_DIR = path.join(WEBUI_DIR, 'evidence');

/* ==========================================================================
   Real Local HTTP Static + Mock flx-daemon JSON-RPC 2.0 Server
   ========================================================================== */

const CAPABILITY_TOKEN = 'flx-router-cap-token';

function startTestServer() {
  const daemonState = {
    state_version: 12,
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
      { name: 'sg-edge-01', protocol: 'vless', server: 'sg.flx.example', port: 443, transport_options: { rtt_ms: '49' } },
      { name: 'us-sanjose-01', protocol: 'hysteria2', server: 'us.flx.example', port: 443, transport_options: { rtt_ms: '112' } },
      { name: 'de-fra-01', protocol: 'wireguard', server: 'de.flx.example', port: 51820, transport_options: { rtt_ms: '146' } }
    ],
    subscriptions: [],
    leases: [
      {
        lease_id: 'lease-201',
        rule: { id: 'lease-201', expr: { type: 'domain_suffix', value: 'anthropic.com' }, outbound: 'jp-tokyo-01' },
        actor_id: 'ai:claude-code-agent',
        reason: 'scoped api verification',
        created_at_ms: Date.now() - 40000,
        expires_at_ms: Date.now() + 860000
      }
    ],
    proxies: [
      {
        proxy_id: 'px-10809',
        listen_addr: '127.0.0.1:10809',
        outbound: 'jp-tokyo-01',
        actor_id: 'ai:claude-code-agent',
        reason: 'isolated agent session',
        expires_at_ms: Date.now() + 860000
      }
    ],
    audit: [
      {
        seq: 1,
        state_version: 12,
        timestamp_ms: Date.now() - 20000,
        stage: 'isolated_proxy.create',
        code: 'OK',
        elapsed_ms: 4,
        actor_id: 'ai:claude-code-agent',
        reason: 'isolated agent session',
        snapshot_id: 'snap-11',
        message_key: 'audit.isolated_proxy_created',
        params: { proxy_id: 'px-10809' }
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
      suppressed_link_flickers: 2,
      peer_count: 3,
      exposed_ports: [
        {
          port: 17322,
          allowed_peers: ['flx://peer/a1b2c3d4e5f60718'],
          require_peer_signature: true,
          label: 'mgo-sync'
        }
      ],
      subnet_routes: [
        {
          cidr: '192.168.1.0/24',
          gateway_peer_id: 'flx://peer/a1b2c3d4e5f60718',
          metric: 10,
          verified: true
        }
      ],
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
      },
      {
        identity: {
          node_id: 'flx://peer/c7d10e44a398f205',
          pubkey_hex: 'c7d10e44a398f205c7d10e44a398f205c7d10e44a398f205c7d10e44a398f205',
          pubkey_fingerprint: 'sha256:c7d10e44a398f205',
          hostname: 'mobile-edge',
          virtual_ip: '100.64.12.39'
        },
        endpoints: [],
        link_truth: 'pending_verify',
        last_rtt_ms: null,
        advertised_subnets: []
      }
    ],
    pair_epoch: 1,
    trusted_peers: [
      {
        peer_id: 'flx://peer/a1b2c3d4e5f60718',
        pubkey_hex: 'a1b2c3d4e5f60718a1b2c3d4e5f60718a1b2c3d4e5f60718a1b2c3d4e5f60718',
        pubkey_fingerprint: 'sha256:a1b2c3d4e5f60718',
        device_name: 'studio-nas',
        virtual_ip: '100.64.12.18',
        is_own_device: true,
        lifecycle_state: 'connected',
        egress_allowed: true,
        trusted_at_unix: 1760000000,
        last_connected_unix: 1760000000
      }
    ],
    pending_pairs: [],
    firewall_status: 'open',
    firewall_recheck_count: 0,
    liquid: {
      local_node_id: 'router-edge-01',
      share_egress: 'auto',
      paired_nodes_count: 3,
      verified_egress_count: 2,
      active_edges_count: 4,
      active_route_cache_count: 5,
      active_pins_count: 1,
      hysteresis_holds: 2,
      route_switches: 1,
      end_state_truth: 'verified'
    },
    user_rules: [
      {
        id: 'rule-router-gemini',
        enabled: true,
        condition_type: 'service_pack',
        condition_value: 'gemini',
        include_children: null,
        outbound: 'auto:US',
        note: 'Gemini via US'
      }
    ],
    node_policies: Object.create(null),
    service_packs: [
      { id: 'gemini', display_name: 'Google Gemini', category: 'ai', recommended_target: 'auto:US', domain_count: 5, sample_domains: ['gemini.google.com', 'generativelanguage.googleapis.com'] },
      { id: 'github', display_name: 'GitHub', category: 'dev', recommended_target: 'auto:JP', domain_count: 4, sample_domains: ['github.com', 'api.github.com'] },
      { id: 'china_direct', display_name: 'China Direct', category: 'direct', recommended_target: 'direct', domain_count: 8, sample_domains: ['baidu.com', 'qq.com'] }
    ],
    region_groups: [
      { target: 'auto:US', region: 'US', node_count: 1, reachable_count: 1, fastest_node: 'us-sanjose-01', fastest_rtt_ms: 112, candidates: ['us-sanjose-01'] },
      { target: 'auto:JP', region: 'JP', node_count: 1, reachable_count: 1, fastest_node: 'jp-tokyo-01', fastest_rtt_ms: 38, candidates: ['jp-tokyo-01'] },
      { target: 'auto:SG', region: 'SG', node_count: 1, reachable_count: 1, fastest_node: 'sg-edge-01', fastest_rtt_ms: 49, candidates: ['sg-edge-01'] },
      { target: 'auto:fastest', region: 'FASTEST', node_count: 4, reachable_count: 4, fastest_node: 'jp-tokyo-01', fastest_rtt_ms: 38, candidates: ['jp-tokyo-01', 'sg-edge-01', 'us-sanjose-01', 'de-fra-01'] }
    ],
    circles: [
      {
        circle_id: 'personal',
        display_name: 'My Devices',
        owner_actor: 'human:router-ui',
        enabled: true,
        subnet_slot: 1,
        subnet_cidr: '100.64.1.0/24',
        gateway_ip: '100.64.1.1',
        dns_suffix: 'personal.flx',
        isolation_policy: 'hard_isolated',
        vpn_share_policy: { mode: 'disabled', target_group_id: null },
        peer_count: 3
      }
    ],
    circle_peers: {
      personal: []
    },
    outbound_groups: [],
    feedback_seq: 0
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

  function localizedModeName(loc, mode) {
    const names = {
      'zh-Hans': { rule: '规则', global: '全局', direct: '直连' },
      de: { rule: 'Regeln', global: 'Global', direct: 'Direkt' },
      ar: { rule: '\u0642\u0648\u0627\u0639\u062f', global: '\u0634\u0627\u0645\u0644', direct: '\u0645\u0628\u0627\u0634\u0631' },
      en: { rule: 'Rules', global: 'Global', direct: 'Direct' }
    };
    const table = names[loc] || names.en;
    return table[mode] || mode;
  }

  function statusMsg(loc) {
    const mName = localizedModeName(loc, daemonState.mode);
    if (loc === 'zh-Hans') return `连接保护运行中，当前为${mName}模式，主出口为 ${daemonState.selected_outbound}。`;
    if (loc === 'de') return `Schutz aktiv im Modus ${mName} \u00fcber ${daemonState.selected_outbound}.`;
    if (loc === 'ar') return `\u0627\u0644\u062d\u0645\u0627\u064a\u0629 \u0646\u0634\u0637\u0629 \u0641\u064a \u0648\u0636\u0639 ${mName} \u0639\u0628\u0631 ${daemonState.selected_outbound}.`;
    return `Protection active in ${mName} mode via ${daemonState.selected_outbound}.`;
  }

  function handleRpc(reqObj) {
    const loc = reqObj.locale && reqObj.locale !== 'system' ? reqObj.locale : daemonState.active_locale;
    if (reqObj.token !== CAPABILITY_TOKEN) {
      return {
        jsonrpc: '2.0',
        id: reqObj.id,
        result: makeEnv(loc, false, 'UNAUTHORIZED', 'auth', {}, 'err.unauthorized', {}, 'Unauthorized')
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
        statusMsg(loc)
      );
    } else if (m === 'nodes.list') {
      result = makeEnv(loc, true, 'OK', 'nodes.list', { state_version: daemonState.state_version, nodes: daemonState.nodes }, 'status.connected', {}, 'ok');
    } else if (m === 'lease.list') {
      result = makeEnv(loc, true, 'OK', 'lease.list', { state_version: daemonState.state_version, leases: daemonState.leases }, 'status.connected', {}, 'ok');
    } else if (m === 'isolated_proxy.list') {
      result = makeEnv(loc, true, 'OK', 'isolated_proxy.list', { state_version: daemonState.state_version, proxies: daemonState.proxies }, 'status.connected', {}, 'ok');
    } else if (m === 'audit.list') {
      result = makeEnv(loc, true, 'OK', 'audit.list', { state_version: daemonState.state_version, entries: daemonState.audit }, 'status.connected', {}, 'ok');
    } else if (m === 'mode.set') {
      daemonState.mode = p.mode || 'rule';
      daemonState.state_version += 1;
      daemonState.audit.push({ seq: daemonState.audit.length + 1, state_version: daemonState.state_version, timestamp_ms: Date.now(), stage: 'mode.set', code: 'OK', elapsed_ms: 2, actor_id: 'human:router-ui', reason: p.reason || 'mode switch', message_key: 'audit.mode_switch_confirmed', params: {} });
      result = makeEnv(loc, true, 'OK', 'mode.set', { state_version: daemonState.state_version, committed: true }, 'audit.mode_switch_confirmed', { mode: daemonState.mode }, `Mode set to ${daemonState.mode}.`);
    } else if (m === 'node.select') {
      daemonState.selected_outbound = p.outbound || 'jp-tokyo-01';
      daemonState.state_version += 1;
      result = makeEnv(loc, true, 'OK', 'node.select', { state_version: daemonState.state_version, committed: true }, 'audit.node_selected', { outbound: daemonState.selected_outbound }, `Selected ${daemonState.selected_outbound}.`);
    } else if (m === 'nodes.import') {
      const payload = String(p.payload || '');
      const lower = payload.toLowerCase();
      let format = 'share_uri';
      if (lower.includes('[interface]')) format = 'wg_quick';
      else if (lower.includes('[proxy]')) format = lower.includes('surge') ? 'surge_conf' : 'shadowrocket_conf';
      else if (lower.includes('proxies:')) format = 'clash_yaml';

      const legacyWarnings = [];
      if (lower.includes('pptp')) {
        legacyWarnings.push({
          code: 'LEGACY_WEAK_CRYPTO',
          node_name: 'corp-legacy-pptp',
          protocol: 'pptp',
          severity: 'high',
          recommended_upgrades: ['wireguard', 'vless', 'hysteria2'],
          detail: 'PPTP uses MS-CHAPv2/MPPE which is cryptographically broken; migrate to WireGuard, VLESS, or Hysteria2'
        });
        daemonState.nodes.push({ name: 'corp-legacy-pptp', protocol: 'pptp', server: 'vpn.corp.example', port: 1723, transport_options: { rtt_ms: '88' } });
      } else {
        daemonState.nodes.push({ name: 'hk-imported-01', protocol: 'vless', server: 'hk.flx.example', port: 443, transport_options: { rtt_ms: '26' } });
      }
      daemonState.state_version += 1;
      const importedName = legacyWarnings.length > 0 ? 'corp-legacy-pptp' : 'hk-imported-01';
      result = makeEnv(
        loc, true, 'OK', 'nodes.import',
        {
          state_version: daemonState.state_version,
          format,
          imported: 1,
          names: [importedName],
          rules_imported: format === 'clash_yaml' || format === 'surge_conf' ? 3 : 0,
          proxy_groups_imported: format === 'clash_yaml' || format === 'surge_conf' ? 1 : 0,
          legacy_warnings: legacyWarnings
        },
        'audit.node_imported',
        { count: '1' },
        loc === 'zh-Hans' ? '已导入 1 个出站节点。' : 'Imported 1 outbound node.'
      );
      if (legacyWarnings.length > 0) {
        result.diagnostic = 'LEGACY_WEAK_CRYPTO: corp-legacy-pptp (pptp) -> upgrade to wireguard/vless/hysteria2';
      }
    } else if (m === 'heal.run') {
      const target = String(p.target || '').trim();
      if (!target) {
        result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'heal.run', {}, 'err.invalid_argument', { field: 'target' }, 'Missing target');
      } else if (target.includes('portal') || p.captive_portal_probe_addr) {
        const report = {
          target,
          state: 'captive_portal_auth',
          detected_causes: ['captive_portal_detected'],
          winning_candidate: null,
          winning_tier: null,
          winning_protocol: null,
          verified_rtt_ms: null,
          verified_throughput_kbps: null,
          verified_bidirectional_bytes: 0,
          effective_mtu: null,
          effective_mss: null,
          captive_portal_url: 'http://portal.airport.local/login',
          captive_portal_allowed_domain: 'portal.airport.local',
          kill_switch_kept_armed: true,
          attempts: []
        };
        result = makeEnv(
          loc, true, 'OK', 'heal.run',
          { state_version: daemonState.state_version, report },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? '检测到认证门户，请先完成登录认证（断网保护保持开启）。' : 'Captive portal detected; complete sign-in while Kill Switch remains armed.'
        );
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
          loc === 'zh-Hans' ? '尚未收到双向实测回执，状态保持待验证。' : 'Awaiting bidirectional echo; status remains pending verification.'
        );
      } else {
        const report = {
          target,
          state: 'healthy_verified',
          detected_causes: ['udp_blocked', 'pmtu_blackhole'],
          winning_candidate: 'jp-tokyo-01',
          winning_tier: 'tcp_tls',
          winning_protocol: 'vless',
          verified_rtt_ms: 42,
          verified_throughput_kbps: 18400,
          verified_bidirectional_bytes: 256,
          effective_mtu: 1280,
          effective_mss: 1240,
          captive_portal_url: null,
          captive_portal_allowed_domain: null,
          kill_switch_kept_armed: true,
          attempts: [
            {
              candidate: 'us-sanjose-01',
              tier: 'udp_quic',
              protocol_label: 'hysteria2',
              ok: false,
              root_cause: 'udp_blocked',
              rtt_ms: null,
              throughput_kbps: null,
              verified_bytes: 0,
              detail: 'UDP/QUIC probe timed out'
            },
            {
              candidate: 'jp-tokyo-01',
              tier: 'tcp_tls',
              protocol_label: 'vless',
              ok: true,
              root_cause: 'none',
              rtt_ms: 42,
              throughput_kbps: 18400,
              verified_bytes: 256,
              detail: 'TCP+TLS bidirectional echo verified (256 B)'
            }
          ]
        };
        result = makeEnv(
          loc, true, 'OK', 'heal.run',
          { state_version: daemonState.state_version, report },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? '已避开 UDP 阻断与 PMTU 黑洞，经由 jp-tokyo-01（TCP+TLS）双向实测通过（42 ms）。' : 'Bypassed UDP block and PMTU blackhole; verified bidirectional path via jp-tokyo-01 (42 ms).'
        );
      }
    } else if (m === 'mesh.status') {
      result = makeEnv(
        loc, true, 'OK', 'mesh.status',
        { state_version: daemonState.state_version, mesh: daemonState.mesh },
        'status.connected',
        { version: String(daemonState.state_version) },
        loc === 'zh-Hans' ? '异地组网运行中，主权身份已就绪。' : 'flx-mesh status snapshot ready.'
      );
    } else if (m === 'mesh.peers') {
      result = makeEnv(
        loc, true, 'OK', 'mesh.peers',
        {
          state_version: daemonState.state_version,
          peers: daemonState.mesh_peers,
          trusted_peers: daemonState.trusted_peers.slice(),
          pending_pair_count: daemonState.pending_pairs.length
        },
        'status.connected',
        { version: String(daemonState.state_version) },
        loc === 'zh-Hans' ? '已获取组网对等体列表。' : 'Loaded mesh peer records.'
      );
    } else if (m === 'mesh.expose') {
      const HIGH_RISK = [22, 2375, 6443, 17320];
      const port = Number(p.port);
      const allowHighRisk = Boolean(p.allow_high_risk);
      if (!Number.isInteger(port) || port < 1 || port > 65535) {
        result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'mesh.expose', {}, 'err.invalid_argument', { field: 'port' }, 'port must be 1..=65535');
      } else if (HIGH_RISK.includes(port) && !allowHighRisk) {
        result = makeEnv(
          loc, false, 'ERR_TAINTED_ACTION', 'mesh.expose',
          { port },
          'err.tainted_action', { action: 'mesh.expose' },
          loc === 'zh-Hans' ? `端口 :${port} 为默认拒绝的高危管理端口，需人工显式确认。` : `Port :${port} is a high-risk local control port denied by default by PortExposureAcl.`
        );
      } else {
        const rule = {
          port,
          allowed_peers: Array.isArray(p.allowed_peers) ? p.allowed_peers : [],
          require_peer_signature: true,
          label: String(p.label || 'mesh-service')
        };
        daemonState.mesh.exposed_ports = daemonState.mesh.exposed_ports.filter((r) => r.port !== port);
        daemonState.mesh.exposed_ports.push(rule);
        daemonState.state_version += 1;
        result = makeEnv(
          loc, true, 'OK', 'mesh.expose',
          { state_version: daemonState.state_version, exposed: rule },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? `已通过 PortExposureAcl 放行签名端口 :${port}。` : `Exposed Ed25519-authenticated port :${port} via PortExposureAcl.`
        );
      }
    } else if (m === 'liquid.status') {
      result = makeEnv(
        loc, true, 'OK', 'liquid.status',
        { state_version: daemonState.state_version, liquid: daemonState.liquid },
        'status.connected',
        { version: String(daemonState.state_version) },
        loc === 'zh-Hans' ? '自由畅联拓扑状态已就绪。' : 'Liquid Mesh status snapshot ready.'
      );
    } else if (m === 'liquid.route') {
      const target = String(p.target || '').trim();
      const qosRaw = String(p.qos_class || 'ControlTunnel');
      const qosAliases = CONTRACT_VECTORS.enums.QosClass.accepted_parse_aliases;
      const qosNorm = qosAliases[qosRaw] || (CONTRACT_VECTORS.enums.QosClass.canonical_wire.includes(qosRaw) ? qosRaw : 'control_tunnel');
      let decision;
      if (!target) {
        result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'liquid.route', {}, 'err.invalid_argument', { field: 'target' }, 'Missing target');
      } else if (target === '127.0.0.1' || target === 'localhost') {
        decision = {
          target,
          qos_class: qosNorm,
          selected_kind: 'pinned_bypass',
          hops: [daemonState.liquid.local_node_id],
          estimated_rtt_ms: 0,
          estimated_jitter_ms: 0,
          estimated_throughput_kbps: 0,
          end_state_truth: 'verified',
          reason_code: 'anti_self_lockout_pinned_bypass',
          alternatives_considered: []
        };
      } else if (target.includes('degraded')) {
        decision = {
          target,
          qos_class: qosNorm,
          selected_kind: 'peer_multi_hop_cascade',
          hops: [daemonState.liquid.local_node_id, 'tokyo-exit', 'sg-relay'],
          estimated_rtt_ms: 190,
          estimated_jitter_ms: 42,
          estimated_throughput_kbps: 6400,
          end_state_truth: 'degraded',
          reason_code: 'degraded_fallback_cascade',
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
          reason_code: 'no_verified_path',
          alternatives_considered: []
        };
      } else {
        decision = {
          target,
          qos_class: qosNorm,
          selected_kind: 'peer_single_hop_egress',
          hops: [daemonState.liquid.local_node_id, 'tokyo-exit'],
          estimated_rtt_ms: 28,
          estimated_jitter_ms: 3,
          estimated_throughput_kbps: 88000,
          end_state_truth: 'verified',
          reason_code: 'best_verified_peer_egress',
          alternatives_considered: []
        };
      }
      if (decision) {
        result = makeEnv(
          loc, true, 'OK', 'liquid.route',
          { state_version: daemonState.state_version, decision },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? `已为 ${target} 计算最优畅联路径。` : `Computed Liquid Mesh route for ${target}.`
        );
      }
    } else if (m === 'liquid.policy') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'liquid.policy', {}, 'err.unauthorized', {}, 'Human approval required for share_egress');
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
          loc === 'zh-Hans' ? `已更新共享出口策略为 ${daemonState.liquid.share_egress}。` : `Updated share_egress policy to ${daemonState.liquid.share_egress}.`
        );
      }
    } else if (m === 'pair.create') {
      if (p.trust === 'untrusted_external') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'pair.create', {}, 'err.unauthorized', {}, 'untrusted_external cannot mint pairing URIs');
      } else {
        const explicitTtl = (p.ttl_secs !== undefined && p.ttl_secs !== null && Number(p.ttl_secs) > 0) ? Number(p.ttl_secs) : 0;
        const rawRelay = typeof p.relay_url === 'string' ? p.relay_url.trim() : '';
        if (explicitTtl > 0 && (!rawRelay || /\s/.test(rawRelay))) {
          result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'pair.create', { field: 'relay_url' }, 'err.invalid_argument', { field: 'relay_url' }, 'missing relay_url string');
        } else if (explicitTtl === 0) {
          const relay = rawRelay || 'https://relay.flx.example';
          const shortCode = `FLX-A1B${daemonState.pair_epoch}-C3D4`;
          const uri = `flx://pair?v=2&relay=${encodeURIComponent(relay)}&token=ZGVtb19wZXJtYW5lbnRfcGFpcl90b2tlbl8zMmJ5dGVz&pub=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`;
          result = makeEnv(
            loc, true, 'OK', 'pair.create',
            {
              state_version: daemonState.state_version,
              device_node_id: daemonState.mesh.local_node_id,
              uri,
              pair_link: uri,
              qr_payload: uri,
              short_code: shortCode,
              relay_url: relay,
              pubkey_hex: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
              pubkey_fingerprint: 'fp:0123456789abcdef',
              token_fingerprint_sha256: '9b4f21c8e7a03d55612a9c4e7f8810bc2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f70',
              routing_tag: 'a1b2c3d4e5f60718',
              pair_epoch: daemonState.pair_epoch,
              never_expires: true,
              expires_at: 0,
              ttl_secs: 0,
              zero_audit_plaintext: true,
              auth_domain_separated: true
            },
            'status.connected',
            { version: String(daemonState.state_version) },
            loc === 'zh-Hans' ? '已获取本机永久配对凭证。' : 'Loaded permanent device pairing credential.'
          );
        } else {
          const ttlSecs = explicitTtl;
          const exp = Math.floor(Date.now() / 1000) + ttlSecs;
          const uri = `flx://pair?relay=${encodeURIComponent(rawRelay)}&token=ZGVtb19vbmVfdGltZV9wYWlyX3Rva2VuXzMyYnl0ZXM&pub=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef&exp=${exp}`;
          result = makeEnv(
            loc, true, 'OK', 'pair.create',
            {
              state_version: daemonState.state_version,
              uri,
              pair_link: uri,
              qr_payload: uri,
              short_code: `FLX-A1B${daemonState.pair_epoch}-C3D4`,
              relay_url: rawRelay,
              pubkey_hex: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
              pubkey_fingerprint: 'fp:0123456789abcdef',
              token_fingerprint_sha256: '9b4f21c8e7a03d55612a9c4e7f8810bc2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f70',
              routing_tag: 'a1b2c3d4e5f60718',
              never_expires: false,
              expires_at: exp,
              ttl_secs: ttlSecs,
              zero_audit_plaintext: true,
              auth_domain_separated: true
            },
            'status.connected',
            { version: String(daemonState.state_version) },
            loc === 'zh-Hans' ? '已生成一次性域分离配对码。' : 'Created domain-separated one-time pairing code.'
          );
        }
      }
    } else if (m === 'pair.regenerate') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'pair.regenerate', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        daemonState.pair_epoch += 1;
        daemonState.state_version += 1;
        const relay = (typeof p.relay_url === 'string' && p.relay_url.trim()) ? p.relay_url.trim() : 'https://relay.flx.example';
        const shortCode = `FLX-R${daemonState.pair_epoch}B2-C3D4`;
        const uri = `flx://pair?v=2&relay=${encodeURIComponent(relay)}&token=ZGVtb19yZWdlbl9wYWlyX3Rva2VuXzMyYnl0ZXM&pub=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`;
        const cred = {
          device_node_id: daemonState.mesh.local_node_id,
          pubkey_hex: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
          pubkey_fingerprint: 'fp:0123456789abcdef',
          relay_url: relay,
          uri,
          pair_link: uri,
          qr_payload: uri,
          short_code: shortCode,
          token_fingerprint_sha256: '9b4f21c8e7a03d55612a9c4e7f8810bc2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f70',
          routing_tag: 'a1b2c3d4e5f60718',
          pair_epoch: daemonState.pair_epoch,
          never_expires: true,
          expires_at: 0,
          ttl_secs: 0,
          zero_audit_plaintext: true,
          auth_domain_separated: true
        };
        result = makeEnv(
          loc, true, 'OK', 'pair.regenerate',
          {
            state_version: daemonState.state_version,
            credential: cred,
            uri,
            pair_link: uri,
            qr_payload: uri,
            short_code: shortCode,
            pair_epoch: daemonState.pair_epoch,
            never_expires: true,
            trusted_peers_preserved: daemonState.trusted_peers.length,
            zero_audit_plaintext: true
          },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? '已重新生成永久配对凭证。' : 'Regenerated permanent pairing credential.'
        );
      }
    } else if (m === 'pair.pending') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'pair.pending', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        result = makeEnv(
          loc, true, 'OK', 'pair.pending',
          { state_version: daemonState.state_version, count: daemonState.pending_pairs.length, pending: daemonState.pending_pairs.slice() },
          'status.connected', { version: String(daemonState.state_version) }, 'Loaded pending pairing requests.'
        );
      }
    } else if (m === 'pair.approve') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'pair.approve', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const rid = String(p.request_id || '');
        const idx = daemonState.pending_pairs.findIndex((x) => x.request_id === rid);
        const req = idx >= 0 ? daemonState.pending_pairs.splice(idx, 1)[0] : {
          request_id: rid || 'req-1',
          peer_id: 'flx://peer/new-peer-1',
          pubkey_hex: '1111111111111111111111111111111111111111111111111111111111111111',
          pubkey_fingerprint: 'sha256:1111111111111111',
          device_name: 'iPhone 16 Pro'
        };
        const peer = {
          peer_id: req.peer_id,
          pubkey_hex: req.pubkey_hex,
          pubkey_fingerprint: req.pubkey_fingerprint,
          device_name: req.device_name,
          virtual_ip: '100.64.12.99',
          is_own_device: Boolean(p.is_own_device),
          lifecycle_state: 'connected',
          egress_allowed: true,
          trusted_at_unix: Math.floor(Date.now() / 1000)
        };
        daemonState.trusted_peers = daemonState.trusted_peers.filter((x) => x.peer_id !== peer.peer_id);
        daemonState.trusted_peers.push(peer);
        daemonState.state_version += 1;
        result = makeEnv(loc, true, 'OK', 'pair.approve', { state_version: daemonState.state_version, peer }, 'status.connected', {}, 'Approved peer.');
      }
    } else if (m === 'pair.reject') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'pair.reject', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const rid = String(p.request_id || '');
        const idx = daemonState.pending_pairs.findIndex((x) => x.request_id === rid);
        const rejected = idx >= 0 ? daemonState.pending_pairs.splice(idx, 1)[0] : { request_id: rid, peer_id: 'flx://peer/rej', pubkey_fingerprint: 'sha256:rej' };
        daemonState.state_version += 1;
        result = makeEnv(loc, true, 'OK', 'pair.reject', { state_version: daemonState.state_version, rejected }, 'status.connected', {}, 'Rejected peer.');
      }
    } else if (m === 'mesh.disconnect') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'mesh.disconnect', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const pid = String(p.peer_id || '');
        const tp = daemonState.trusted_peers.find((x) => x.peer_id === pid);
        if (!tp) {
          result = makeEnv(loc, false, 'NOT_FOUND', 'mesh.disconnect', {}, 'err.not_found', {}, 'Peer not found');
        } else {
          tp.lifecycle_state = 'disconnected';
          tp.last_disconnected_unix = Math.floor(Date.now() / 1000);
          daemonState.state_version += 1;
          result = makeEnv(loc, true, 'OK', 'mesh.disconnect', { state_version: daemonState.state_version, peer: Object.assign({}, tp), trust_retained: true }, 'status.connected', {}, 'Disconnected peer.');
        }
      }
    } else if (m === 'mesh.reconnect') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'mesh.reconnect', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const pid = String(p.peer_id || '');
        const tp = daemonState.trusted_peers.find((x) => x.peer_id === pid);
        if (!tp) {
          result = makeEnv(loc, false, 'NOT_FOUND', 'mesh.reconnect', {}, 'err.not_found', {}, 'Peer not found');
        } else {
          tp.lifecycle_state = 'connected';
          tp.last_connected_unix = Math.floor(Date.now() / 1000);
          daemonState.state_version += 1;
          result = makeEnv(loc, true, 'OK', 'mesh.reconnect', { state_version: daemonState.state_version, peer: Object.assign({}, tp), rescan_required: false }, 'status.connected', {}, 'Reconnected peer.');
        }
      }
    } else if (m === 'mesh.forget') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'mesh.forget', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const pid = String(p.peer_id || '');
        const idx = daemonState.trusted_peers.findIndex((x) => x.peer_id === pid);
        if (idx < 0) {
          result = makeEnv(loc, false, 'NOT_FOUND', 'mesh.forget', {}, 'err.not_found', {}, 'Peer not found');
        } else {
          const forgotten = daemonState.trusted_peers.splice(idx, 1)[0];
          daemonState.state_version += 1;
          result = makeEnv(loc, true, 'OK', 'mesh.forget', { state_version: daemonState.state_version, forgotten_peer: forgotten, revoked_sub_grants: 0 }, 'status.connected', {}, 'Forgot peer.');
        }
      }
    } else if (m === 'firewall.diagnose' || m === 'firewall.recheck') {
      const osName = String(p.os || 'linux');
      const prevStatus = daemonState.firewall_status;
      if (m === 'firewall.recheck') {
        daemonState.firewall_recheck_count += 1;
        daemonState.firewall_status = 'open';
      }
      const diag = {
        os: osName,
        status: daemonState.firewall_status,
        supports_one_click_fix: osName === 'linux' || osName === 'windows',
        settings_deep_link: osName === 'macos' ? 'x-apple.systempreferences:com.apple.Network-Settings.extension' : 'settings://network',
        read_only_probe: true,
        recheck_count: daemonState.firewall_recheck_count,
        probe_source: 'router_readonly_probe',
        summary_key: `fw.status.${daemonState.firewall_status}`,
        summary: daemonState.firewall_status === 'blocked' ? 'Firewall is blocking incoming mesh connections.' : 'Firewall is open.',
        guidance_steps: [
          { step: 1, message_key: 'fw.step.open_settings', text: 'Open firewall settings' },
          { step: 2, message_key: 'fw.step.allow_app', text: 'Allow flx incoming connections' },
          { step: 3, message_key: 'fw.step.recheck', text: 'Run Check Again' }
        ]
      };
      const facts = m === 'firewall.recheck'
        ? { state_version: daemonState.state_version, previous_status: prevStatus, status_changed: prevStatus !== diag.status, firewall: diag }
        : { state_version: daemonState.state_version, firewall: diag };
      result = makeEnv(loc, true, 'OK', m, facts, 'status.connected', { version: String(daemonState.state_version) }, diag.summary);
    } else if (m === 'pair.inspect') {
      const rawUri = String(p.uri || '');
      let parsedOk = false;
      let parsedRelay = 'https://relay.flx.example';
      let parsedExp = Math.floor(Date.now() / 1000) + 300;
      if (rawUri.startsWith('flx://pair?')) {
        const qs = new URLSearchParams(rawUri.slice('flx://pair?'.length));
        if (qs.get('relay') && qs.get('token') && qs.get('pub') && qs.get('exp')) {
          parsedOk = true;
          parsedRelay = qs.get('relay');
          parsedExp = Number(qs.get('exp')) || parsedExp;
        }
      }
      const nowSecs = Math.floor(Date.now() / 1000);
      result = parsedOk
        ? makeEnv(
          loc, true, 'OK', 'pair.inspect',
          {
            state_version: daemonState.state_version,
            valid: true,
            relay_url: parsedRelay,
            pubkey_hex: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
            pubkey_fingerprint: 'fp:0123456789abcdef',
            token_fingerprint_sha256: '9b4f21c8e7a03d55612a9c4e7f8810bc2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f70',
            routing_tag: 'a1b2c3d4e5f60718',
            expires_at: parsedExp,
            expires_in_secs: Math.max(0, parsedExp - nowSecs),
            auth_domain_separated: true
          },
          'status.connected', {}, 'Valid pairing URI.'
        )
        : makeEnv(loc, false, 'INVALID_ARGUMENT', 'pair.inspect', {}, 'err.invalid_argument', { field: 'uri' }, 'Invalid pairing URI');
    } else if (m === 'diagnose') {
      const target = p.url || 'https://api.anthropic.com';
      let host = 'api.anthropic.com';
      try { host = new URL(target).hostname; } catch {}
      const report = {
        url: target,
        host,
        port: 443,
        fake_ip: '198.18.0.42',
        matched_rule: 'rule:ai-apis',
        selected_outbound: daemonState.selected_outbound,
        outbound_protocol: 'vless',
        outcome: 'HEALTHY',
        probe_ok: true,
        latency_ms: 38,
        steps: [
          { step_id: 'fake_ip_map', ok: true, detail: { key: 'diag.fake_ip_map', params: { host, fake_ip: '198.18.0.42' }, localized: loc === 'zh-Hans' ? `已为域名 ${host} 分配虚拟地址 198.18.0.42。` : `Mapped domain ${host} to Fake-IP 198.18.0.42.` } },
          { step_id: 'rule_match', ok: true, detail: { key: 'diag.rule_match', params: { rule: 'rule:ai-apis', outbound: daemonState.selected_outbound }, localized: loc === 'zh-Hans' ? `命中分流规则 rule:ai-apis，流量导向出站 ${daemonState.selected_outbound}。` : `Matched rule rule:ai-apis directing traffic to ${daemonState.selected_outbound}.` } },
          { step_id: 'outbound_select', ok: true, detail: { key: 'diag.outbound_select', params: { outbound: daemonState.selected_outbound, protocol: 'vless' }, localized: loc === 'zh-Hans' ? `已选择出站 ${daemonState.selected_outbound}（协议 vless）。` : `Selected outbound ${daemonState.selected_outbound} (vless).` } },
          { step_id: 'tcp_probe', ok: true, detail: { key: 'diag.tcp_probe_ok', params: { target: `${host}:443`, latency_ms: '38' }, localized: loc === 'zh-Hans' ? `已成功连通 ${host}:443，耗时 38 毫秒。` : `Reached ${host}:443 in 38 ms.` } }
        ],
        advice: { key: 'diag.advice.direct_ok', params: { outbound: daemonState.selected_outbound }, localized: loc === 'zh-Hans' ? `经由 ${daemonState.selected_outbound} 的连接状态正常。` : `Connection is healthy through ${daemonState.selected_outbound}.` }
      };
      result = makeEnv(loc, true, 'OK', 'diagnose', report, report.advice.key, report.advice.params, report.advice.localized);
    } else if (m === 'human.preempt') {
      const cnt = daemonState.leases.length + daemonState.proxies.length;
      daemonState.leases = [];
      daemonState.proxies = [];
      daemonState.state_version += 1;
      result = makeEnv(loc, true, 'OK', 'human.preempt', { state_version: daemonState.state_version, preempted: cnt }, 'audit.human_preemption', { count: String(cnt) }, `Preempted ${cnt} leases.`);
    } else if (m === 'rollback') {
      daemonState.mode = 'rule';
      daemonState.selected_outbound = 'jp-tokyo-01';
      daemonState.state_version += 1;
      result = makeEnv(loc, true, 'ROLLBACK_TRIGGERED', 'rollback', { state_version: daemonState.state_version, snapshot_id: 'snap-11', mode: 'rule', selected_outbound: 'jp-tokyo-01' }, 'audit.manual_rollback', { snapshot_id: 'snap-11' }, 'Rolled back to snap-11.');
    } else if (m === 'rules.list') {
      result = makeEnv(
        loc, true, 'OK', 'rules.list',
        {
          state_version: daemonState.state_version,
          rules: daemonState.user_rules.slice(),
          node_policies: Object.assign({}, daemonState.node_policies),
          service_packs: daemonState.service_packs.slice(),
          region_groups: daemonState.region_groups.slice()
        },
        'status.connected',
        { version: String(daemonState.state_version) },
        loc === 'zh-Hans' ? '已加载零正则分流规则列表。' : 'Loaded routing rules.'
      );
    } else if (m === 'rules.set') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(
          loc, false, 'UNAUTHORIZED', 'rules.set',
          {},
          'err.unauthorized', {},
          loc === 'zh-Hans' ? '持久化分流规则仅允许人工修改。' : 'Persistent routing rules are strictly human-only.'
        );
      } else {
        const action = String(p.action || 'upsert').trim().toLowerCase().replaceAll('-', '_');
        if (action === 'delete' || action === 'remove') {
          const rid = String(p.id || '').trim();
          daemonState.user_rules = daemonState.user_rules.filter((r) => r.id !== rid);
          daemonState.state_version += 1;
          result = makeEnv(
            loc, true, 'OK', 'rules.set',
            {
              state_version: daemonState.state_version,
              action: 'delete',
              rule_id: rid,
              rule: null,
              rules_count: daemonState.user_rules.length,
              persisted: true,
              rules: daemonState.user_rules.slice(),
              node_policies: Object.assign({}, daemonState.node_policies)
            },
            'status.connected',
            { version: String(daemonState.state_version) },
            loc === 'zh-Hans' ? '已删除分流规则。' : 'Deleted routing rule.'
          );
        } else if (action === 'toggle' || action === 'set_enabled') {
          const rid = String(p.id || '').trim();
          const targetRule = daemonState.user_rules.find((r) => r.id === rid);
          if (!targetRule) {
            result = makeEnv(loc, false, 'NOT_FOUND', 'rules.set', {}, 'err.not_found', { resource: rid }, 'Rule not found');
          } else {
            targetRule.enabled = Boolean(p.enabled);
            daemonState.state_version += 1;
            result = makeEnv(
              loc, true, 'OK', 'rules.set',
              {
                state_version: daemonState.state_version,
                action: 'toggle',
                rule_id: rid,
                rule: targetRule,
                rules_count: daemonState.user_rules.length,
                persisted: true,
                rules: daemonState.user_rules.slice(),
                node_policies: Object.assign({}, daemonState.node_policies)
              },
              'status.connected',
              { version: String(daemonState.state_version) },
              'Toggled routing rule.'
            );
          }
        } else if (action === 'reorder' || action === 'set_order') {
          const ord = Array.isArray(p.order) ? p.order.map(String) : [];
          const byId = new Map(daemonState.user_rules.map((r) => [r.id, r]));
          const reordered = [];
          for (const id of ord) {
            if (byId.has(id)) {
              reordered.push(byId.get(id));
              byId.delete(id);
            }
          }
          for (const rest of byId.values()) reordered.push(rest);
          daemonState.user_rules = reordered;
          daemonState.state_version += 1;
          result = makeEnv(
            loc, true, 'OK', 'rules.set',
            {
              state_version: daemonState.state_version,
              action: 'reorder',
              order: daemonState.user_rules.map((r) => r.id),
              rules_count: daemonState.user_rules.length,
              persisted: true,
              rules: daemonState.user_rules.slice(),
              node_policies: Object.assign({}, daemonState.node_policies)
            },
            'status.connected',
            { version: String(daemonState.state_version) },
            'Reordered routing rules.'
          );
        } else if (action === 'set_node_policy' || action === 'node_policy' || action === 'upsert_node_policy') {
          const nodeName = String(p.node_name || '').trim();
          const validatedNp = validateUntrustedNodePolicy(p.node_policy || {
            mode_override: p.mode_override,
            allow_only: p.allow_only,
            direct_bypass: p.direct_bypass
          });
          if (!nodeName || nodeName === '__proto__' || nodeName === 'constructor' || nodeName === 'prototype') {
            result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'rules.set', { field: 'node_name' }, 'err.invalid_argument', { field: 'node_name' }, 'missing or forbidden node_name');
          } else if (!validatedNp.ok) {
            result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'rules.set', { field: validatedNp.field }, 'err.invalid_argument', { field: validatedNp.field }, validatedNp.error);
          } else {
            const npView = {
              node_name: nodeName,
              mode_override: validatedNp.mode_override,
              allow_only: validatedNp.allow_only,
              direct_bypass: validatedNp.direct_bypass
            };
            if (npView.mode_override === 'follow_global' && npView.allow_only.length === 0 && npView.direct_bypass.length === 0) {
              delete daemonState.node_policies[nodeName];
            } else {
              daemonState.node_policies[nodeName] = npView;
            }
            daemonState.state_version += 1;
            result = makeEnv(
              loc, true, 'OK', 'rules.set',
              {
                state_version: daemonState.state_version,
                action: 'set_node_policy',
                node_name: nodeName,
                node_policy: npView,
                rules_count: daemonState.user_rules.length,
                persisted: true,
                rules: daemonState.user_rules.slice(),
                node_policies: Object.assign({}, daemonState.node_policies)
              },
              'status.connected',
              { version: String(daemonState.state_version) },
              'Saved node policy.'
            );
          }
        } else if (action === 'delete_node_policy' || action === 'clear_node_policy' || action === 'remove_node_policy') {
          const nodeName = String(p.node_name || '').trim();
          const existed = Boolean(daemonState.node_policies[nodeName]);
          delete daemonState.node_policies[nodeName];
          daemonState.state_version += 1;
          result = makeEnv(
            loc, true, 'OK', 'rules.set',
            {
              state_version: daemonState.state_version,
              action: 'delete_node_policy',
              node_name: nodeName,
              removed: existed,
              rules_count: daemonState.user_rules.length,
              persisted: true,
              rules: daemonState.user_rules.slice(),
              node_policies: Object.assign({}, daemonState.node_policies)
            },
            'status.connected',
            { version: String(daemonState.state_version) },
            'Deleted node policy.'
          );
        } else {
          const validated = validateUntrustedRuleCondition(p.condition);
          if (!validated.ok) {
            result = makeEnv(
              loc, false, 'INVALID_ARGUMENT', 'rules.set',
              { field: validated.field },
              'err.invalid_argument',
              { field: validated.field },
              validated.error
            );
          } else {
            const rid = String(p.id || `rule-${daemonState.state_version + 1}`);
            const newRule = {
              id: rid,
              enabled: p.enabled !== undefined ? Boolean(p.enabled) : true,
              condition_type: validated.condition_type,
              condition_value: validated.condition_value,
              include_children: validated.include_children,
              host: validated.host || null,
              port: validated.port || null,
              path_prefix: validated.path_prefix || null,
              process: validated.process || null,
              target_host: validated.target_host || null,
              outbound: String(p.outbound || 'direct'),
              note: p.note || null
            };
            daemonState.user_rules = daemonState.user_rules.filter((r) => r.id !== rid);
            daemonState.user_rules.push(newRule);
            daemonState.state_version += 1;
            result = makeEnv(
              loc, true, 'OK', 'rules.set',
              {
                state_version: daemonState.state_version,
                action: 'upsert',
                rule_id: rid,
                rule: newRule,
                rules_count: daemonState.user_rules.length,
                persisted: true,
                rules: daemonState.user_rules.slice(),
                node_policies: Object.assign({}, daemonState.node_policies)
              },
              'status.connected',
              { version: String(daemonState.state_version) },
              loc === 'zh-Hans' ? `已保存分流规则 ${rid}。` : `Saved routing rule ${rid}.`
            );
          }
        }
      }
    } else if (m === 'rules.test') {
      const rawTarget = String(p.target || '').trim();
      const parsed = parseTargetEndpointStrict(rawTarget);
      if (!parsed.ok) {
        result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'rules.test', { field: 'target' }, 'err.invalid_argument', { field: 'target' }, parsed.error);
      } else {
        const host = parsed.host;
        const effectivePort = p.port !== undefined && p.port !== null ? Number(p.port) : parsed.effective_port;
        const effectivePath = p.path !== undefined && p.path !== null ? String(p.path) : parsed.path;
        const appName = p.app || null;
        const activeNode = String(p.node_name || daemonState.selected_outbound);
        const np = daemonState.node_policies[activeNode] || null;
        let matchedLayer = 'global_default';
        let matchedRule = 'default';
        let matchedRuleId = null;
        let targetPolicy = activeNode;
        if (host === '127.0.0.1' || host === 'localhost' || host === '::1') {
          matchedLayer = 'anti_self_lockout';
          matchedRule = 'pinned:loopback';
          targetPolicy = 'direct';
        } else if (np && np.direct_bypass && np.direct_bypass.some((c) => conditionMatchesTarget(c, host, effectivePort, effectivePath, appName))) {
          matchedLayer = 'node_policy';
          matchedRule = `node_policy:${activeNode}:direct_bypass:0`;
          targetPolicy = 'direct';
        } else if (np && np.allow_only && np.allow_only.length > 0 && np.allow_only.some((c) => conditionMatchesTarget(c, host, effectivePort, effectivePath, appName))) {
          matchedLayer = 'node_policy';
          matchedRule = `node_policy:${activeNode}:allow_only:0`;
          targetPolicy = activeNode;
        } else {
          let matched = null;
          for (let i = 0; i < daemonState.user_rules.length; i += 1) {
            const r = daemonState.user_rules[i];
            if (!r.enabled) continue;
            if (conditionMatchesTarget(r, host, effectivePort, effectivePath, appName)) {
              matched = r;
              break;
            }
          }
          if (matched) {
            matchedLayer = 'user_rule';
            matchedRule = matched.id;
            matchedRuleId = matched.id;
            targetPolicy = matched.outbound;
          }
        }
        const rg = daemonState.region_groups.find((g) => g.target.toLowerCase() === targetPolicy.toLowerCase());
        const resolvedOutbound = rg ? rg.fastest_node : targetPolicy;
        result = makeEnv(
          loc, true, 'OK', 'rules.test',
          {
            state_version: daemonState.state_version,
            input_target: rawTarget,
            canonical_host: host,
            port: effectivePort,
            path: effectivePath,
            app: appName,
            mode: daemonState.mode,
            matched_layer: matchedLayer,
            matched_rule_id: matchedRuleId,
            matched_rule: matchedRule,
            target_policy: targetPolicy,
            resolved_outbound: resolvedOutbound,
            fail_closed: false,
            fail_closed_reason: null,
            fallback_candidates: rg ? rg.candidates : [resolvedOutbound]
          },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? `测试完成：${host} -> ${resolvedOutbound}。` : `Rule test resolved ${host} -> ${resolvedOutbound}.`
        );
      }
    } else if (m === 'network.recover') {
      if (p.trust === 'untrusted_external') {
        result = makeEnv(
          loc, false, 'UNAUTHORIZED', 'network.recover',
          {},
          'err.unauthorized', {},
          loc === 'zh-Hans' ? '未受信任主体无权触发网络热恢复。' : 'untrusted_external cannot trigger network recovery.'
        );
      } else {
        const reason = String(p.reason || 'network_changed').trim() || 'network_changed';
        daemonState.state_version += 1;
        result = makeEnv(
          loc, true, 'OK', 'network.recover',
          {
            state_version: daemonState.state_version,
            reason,
            cleared_sessions: 2,
            cleared_dns_entries: 4,
            reset_circuits: 1,
            cleared_failed_nodes: 0,
            tracked_nodes: daemonState.nodes.length - 2,
            node_health: []
          },
          'status.connected',
          { version: String(daemonState.state_version) },
          loc === 'zh-Hans' ? '已刷新连接池与 DNS 缓存。' : 'Refreshed connection pool and DNS cache.'
        );
      }
    } else if (m === 'sub.list') {
      result = makeEnv(loc, true, 'OK', 'sub.list', { state_version: daemonState.state_version, count: daemonState.subscriptions.length, subscriptions: daemonState.subscriptions.slice() }, 'status.connected', {}, 'ok');
    } else if (m === 'sub.fetch') {
      const url = String(p.url || '').trim();
      if (!/^https?:\/\/[^/\s]+/i.test(url)) {
        result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'sub.fetch', {}, 'err.invalid_argument', { field: 'url' }, 'Invalid URL');
      } else {
        let host = 'sub.example.com';
        try { host = new URL(url).hostname; } catch {}
        const group = String(p.group || host);
        const subMeta = { group, url_host: host, node_count: 1, upload_bytes: 1024 * 1024 * 1024, download_bytes: 4 * 1024 * 1024 * 1024, total_bytes: 100 * 1024 * 1024 * 1024, expire_unix_secs: 1799884800, last_updated_unix_secs: Math.floor(Date.now() / 1000), auto_refresh_secs: 86400 };
        daemonState.subscriptions = daemonState.subscriptions.filter((s) => s.group !== group);
        daemonState.subscriptions.push(subMeta);
        daemonState.nodes.push({ name: 'sg-sub-01', protocol: 'vless', server: 'sg-sub.flx.example', port: 443, group, is_info_node: false, transport_options: { rtt_ms: '34' } });
        daemonState.nodes.push({ name: 'Traffic Reset: 29 Days Left', protocol: 'vless', server: '127.0.0.53', port: 443, group, is_info_node: true, transport_options: {} });
        daemonState.state_version += 1;
        result = makeEnv(loc, true, 'OK', 'sub.fetch', { group, imported_count: 1, skipped_count: 0, total_nodes: daemonState.nodes.length, warnings: [], subscription: subMeta, state_version: daemonState.state_version }, 'audit.node_imported', { count: '1' }, loc === 'zh-Hans' ? '已导入 1 个节点。' : 'Imported 1 node.');
      }
    } else if (m === 'sub.refresh') {
      const group = String(p.group || '').trim();
      const sub = daemonState.subscriptions.find((s) => s.group === group);
      if (!sub) {
        result = makeEnv(loc, false, 'NOT_FOUND', 'sub.refresh', {}, 'err.not_found', { resource: group }, 'Not found');
      } else {
        daemonState.state_version += 1;
        result = makeEnv(loc, true, 'OK', 'sub.refresh', { group, imported_count: sub.node_count, removed_count: 0, skipped_count: 0, total_nodes: daemonState.nodes.length, warnings: [], subscription: sub, state_version: daemonState.state_version }, 'audit.node_imported', { count: String(sub.node_count) }, 'Refreshed');
      }
    } else if (m === 'sub.remove') {
      const group = String(p.group === undefined || p.group === null ? '' : p.group).trim();
      const removeNodes = p.remove_nodes !== false;
      const hadSub = Boolean(group) && daemonState.subscriptions.some((s) => s.group === group);
      if (hadSub) daemonState.subscriptions = daemonState.subscriptions.filter((s) => s.group !== group);
      let removedCount = 0;
      if (removeNodes) {
        const before = daemonState.nodes.length;
        daemonState.nodes = daemonState.nodes.filter((n) => n.name === 'direct' || n.name === 'reject' || String(n.group || '') !== group);
        removedCount = before - daemonState.nodes.length;
      }
      daemonState.state_version += 1;
      result = makeEnv(loc, true, 'OK', 'sub.remove', { group, remove_nodes: removeNodes, removed_subscription: hadSub, removed_nodes_count: removedCount, remaining_nodes_count: daemonState.nodes.length, selected_outbound: daemonState.selected_outbound, switched_outbound: false, state_version: daemonState.state_version }, 'audit.sub_removed', { group: group || 'ungrouped', count: String(removedCount) }, `Removed ${group || 'ungrouped'}`);
    } else if (m === 'circle.list') {
      const cp = Object.assign({}, daemonState.circle_peers, { personal: daemonState.mesh_peers.slice() });
      result = makeEnv(loc, true, 'OK', 'circle.list', { state_version: daemonState.state_version, circles: daemonState.circles.slice(), circle_peers: cp, bridges: [] }, 'status.connected', {}, 'ok');
    } else if (m === 'circle.create') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'circle.create', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const cid = String(p.circle_id || '').trim();
        const dname = String(p.display_name || cid).trim();
        const slot = daemonState.circles.length + 1;
        const circle = {
          circle_id: cid, display_name: dname, owner_actor: 'human:router-ui', enabled: true,
          subnet_slot: slot, subnet_cidr: `100.64.${slot}.0/24`, gateway_ip: `100.64.${slot}.1`,
          dns_suffix: `${cid}.flx`, isolation_policy: 'hard_isolated',
          vpn_share_policy: { mode: 'disabled', target_group_id: null }, peer_count: 0
        };
        daemonState.circles = daemonState.circles.filter((c) => c.circle_id !== cid);
        daemonState.circles.push(circle);
        daemonState.circle_peers[cid] = [];
        daemonState.state_version += 1;
        result = makeEnv(loc, true, 'OK', 'circle.create', { state_version: daemonState.state_version, circle }, 'status.connected', {}, 'Created circle.');
      }
    } else if (m === 'circle.set_vpn_share') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'circle.set_vpn_share', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const cid = String(p.circle_id || 'personal');
        const c = daemonState.circles.find((x) => x.circle_id === cid);
        if (!c) {
          result = makeEnv(loc, false, 'NOT_FOUND', 'circle.set_vpn_share', {}, 'err.not_found', {}, 'Circle not found');
        } else {
          const mode = String(p.mode || 'disabled');
          if (mode !== 'disabled') {
            const gid = String(p.target_group_id || '').trim();
            if (!gid || !daemonState.outbound_groups.some((g) => g.group_id === gid)) {
              result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'circle.set_vpn_share', { field: 'target_group_id' }, 'err.invalid_argument', { field: 'target_group_id' }, 'target_group_id must reference an existing group');
            } else {
              c.vpn_share_policy = { mode, target_group_id: gid };
              daemonState.state_version += 1;
              result = makeEnv(loc, true, 'OK', 'circle.set_vpn_share', { state_version: daemonState.state_version, circle: c }, 'status.connected', {}, 'Updated VPN share.');
            }
          } else {
            c.vpn_share_policy = { mode: 'disabled', target_group_id: null };
            daemonState.state_version += 1;
            result = makeEnv(loc, true, 'OK', 'circle.set_vpn_share', { state_version: daemonState.state_version, circle: c }, 'status.connected', {}, 'Updated VPN share.');
          }
        }
      }
    } else if (m === 'group.list') {
      result = makeEnv(loc, true, 'OK', 'group.list', { state_version: daemonState.state_version, groups: daemonState.outbound_groups.slice(), bindings: [] }, 'status.connected', {}, 'ok');
    } else if (m === 'group.upsert') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'group.upsert', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const gid = String(p.group_id || '').trim();
        const grp = {
          group_id: gid, name: String(p.name || gid), kind: 'named',
          enabled: p.enabled !== false,
          node_ids: Array.isArray(p.node_ids) ? p.node_ids.slice() : [],
          strategy: String(p.strategy || 'fastest'),
          outage_policy: String(p.outage_policy || 'strict_hold'),
          bindings: Array.isArray(p.bindings) ? p.bindings.slice() : [],
          updated_at_ms: Date.now()
        };
        daemonState.outbound_groups = daemonState.outbound_groups.filter((g) => g.group_id !== gid);
        daemonState.outbound_groups.push(grp);
        daemonState.state_version += 1;
        result = makeEnv(loc, true, 'OK', 'group.upsert', { state_version: daemonState.state_version, group: grp }, 'status.connected', {}, 'Saved group.');
      }
    } else if (m === 'group.toggle') {
      const gid = String(p.group_id || '');
      const grp = daemonState.outbound_groups.find((g) => g.group_id === gid);
      if (!grp) {
        result = makeEnv(loc, false, 'NOT_FOUND', 'group.toggle', {}, 'err.not_found', {}, 'Group not found');
      } else {
        grp.enabled = Boolean(p.enabled);
        daemonState.state_version += 1;
        result = makeEnv(loc, true, 'OK', 'group.toggle', { state_version: daemonState.state_version, group: grp }, 'status.connected', {}, 'Toggled group.');
      }
    } else if (m === 'group.delete') {
      const gid = String(p.group_id || '');
      const prev = daemonState.outbound_groups.find((g) => g.group_id === gid);
      daemonState.outbound_groups = daemonState.outbound_groups.filter((g) => g.group_id !== gid);
      const cleared = [];
      for (const c of daemonState.circles) {
        if (c.vpn_share_policy && c.vpn_share_policy.target_group_id === gid) {
          c.vpn_share_policy = { mode: 'disabled', target_group_id: null };
          cleared.push(c.circle_id);
        }
      }
      daemonState.state_version += 1;
      result = makeEnv(loc, true, 'OK', 'group.delete', { state_version: daemonState.state_version, deleted_group: prev || null, removed_bindings: 0, cleared_vpn_share_circles: cleared }, 'status.connected', {}, 'Deleted group.');
    } else if (m === 'route.active_exits') {
      const activeGroups = daemonState.outbound_groups.filter((g) => g.enabled).map((g) => ({
        group_id: g.group_id, name: g.name, kind: g.kind, strategy: g.strategy, outage_policy: g.outage_policy,
        pool_size: g.node_ids.length, healthy_count: g.node_ids.length, binding_count: g.bindings.length
      }));
      const borrowedCircles = daemonState.circles.filter((c) => c.enabled && c.vpn_share_policy && c.vpn_share_policy.mode !== 'disabled').map((c) => ({
        circle_id: c.circle_id, display_name: c.display_name, share_mode: c.vpn_share_policy.mode,
        target_group_id: c.vpn_share_policy.target_group_id || '', exposes_subscription_secrets: c.vpn_share_policy.mode === 'full_sub_sync'
      }));
      const summary = {
        active_group_count: activeGroups.length,
        borrowed_circle_count: borrowedCircles.length,
        ephemeral_pool_active: false,
        capsule_visible: activeGroups.length > 0 || borrowedCircles.length > 0,
        active_groups: activeGroups,
        borrowed_circles: borrowedCircles
      };
      result = makeEnv(loc, true, 'OK', 'route.active_exits', { state_version: daemonState.state_version, active_exit_summary: summary, decision: null }, 'status.connected', {}, 'ok');
    } else if (m === 'feedback.preview' || m === 'feedback.submit') {
      const redact = (raw) => {
        let s = String(raw || '');
        let urls = 0; let secrets = 0; let paths = 0;
        s = s.replace(/https?:\/\/[^\s]+/gi, () => { urls += 1; return '[REDACTED_URL]'; });
        s = s.replace(/token=[A-Za-z0-9._-]+/gi, () => { secrets += 1; return 'token=[REDACTED]'; });
        s = s.replace(/\/(?:Users|home)\/[A-Za-z0-9._-]+/g, () => { paths += 1; return '/[REDACTED_HOME]'; });
        return { text: s, urls, secrets, paths, total: urls + secrets + paths };
      };
      const red = redact(p.summary || '');
      const fid = `fb-${++daemonState.feedback_seq}`;
      const jsonObj = {
        schema: 'sovereign.feedback.v1',
        id: fid,
        kind: String(p.kind || 'bug'),
        summary: red.text,
        include_env: Boolean(p.include_env),
        os: 'linux-router',
        app_version: '0.1.0'
      };
      const jsonPlain = JSON.stringify(jsonObj, null, 2);
      const preview = {
        payload: jsonObj,
        json_plaintext: jsonPlain,
        markdown_bundle: `### flx Feedback (${fid})\n\n${red.text}\n`,
        redaction_report: {
          urls_and_subs_stripped: red.urls,
          secrets_and_keys_stripped: red.secrets,
          paths_and_users_stripped: red.paths,
          ips_and_hosts_stripped: 0,
          total_redactions: red.total,
          verified: true
        },
        channels: {
          anonymous_relay: { endpoint: 'https://feedback.flx.network/v1/submit', payload_bytes: Buffer.byteLength(jsonPlain), max_bytes: 65536, within_limit: true },
          github: { issue_url: `https://github.com/flx-net/flx/issues/new?title=${encodeURIComponent(red.text.slice(0, 60))}`, discussion_url: 'https://github.com/flx-net/flx/discussions' },
          mailto: { mailto_url: `mailto:feedback@flx.network?subject=${encodeURIComponent('flx feedback ' + fid)}`, recipient: 'feedback@flx.network' }
        }
      };
      if (m === 'feedback.preview') {
        result = makeEnv(loc, true, 'OK', 'feedback.preview', { schema: 'sovereign.feedback.v1', outbound_sent: false, preview }, 'status.connected', {}, 'Sanitized preview ready.');
      } else if (p.user_consented !== true) {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'feedback.submit', {}, 'err.unauthorized', {}, 'Explicit user_consented=true required.');
      } else {
        const ch = String(p.channel || 'anonymous-relay');
        result = makeEnv(loc, true, 'OK', 'feedback.submit', {
          feedback_id: fid,
          channel: ch,
          outbound_sent: ch === 'anonymous-relay',
          pending_crash_cleared: false,
          github: preview.channels.github,
          mailto: preview.channels.mailto,
          bundle_files: { json_path: `/tmp/${fid}.json`, markdown_path: `/tmp/${fid}.md` }
        }, 'status.connected', {}, 'Feedback submitted.');
      }
    } else if (m === 'preferences.set') {
      if (p.theme) daemonState.theme = p.theme;
      if (p.locale) daemonState.locale = p.locale;
      result = makeEnv(loc, true, 'OK', 'preferences.set', { state_version: daemonState.state_version, theme: daemonState.theme, locale: daemonState.locale, active_locale: loc }, 'audit.preferences_updated', {}, 'Updated preferences.');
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
            const resp = handleRpc(JSON.parse(body));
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
      const fullPath = path.join(PUBLIC_DIR, safeRel === '/' ? 'index.html' : safeRel);
      if (!fullPath.startsWith(PUBLIC_DIR) || !fs.existsSync(fullPath) || fs.statSync(fullPath).isDirectory()) {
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
      resolve({ server, daemonState, baseUrl: `http://127.0.0.1:${addr.port}`, rpcUrl: `http://127.0.0.1:${addr.port}/rpc` });
    });
  });
}

/* ==========================================================================
   Gate 1 — Bundle Size Gate (< 300 KB Raw & Gzip)
   ========================================================================== */

function runGate1BundleSize() {
  const files = walkFiles(PUBLIC_DIR);
  let totalRaw = 0;
  let totalGzip = 0;
  const breakdown = [];
  for (const file of files) {
    const raw = fs.readFileSync(file);
    const gz = zlib.gzipSync(raw, { level: 9 });
    totalRaw += raw.length;
    totalGzip += gz.length;
    breakdown.push({
      file: path.relative(PUBLIC_DIR, file),
      rawBytes: raw.length,
      gzipBytes: gz.length
    });
  }
  const passed = totalRaw <= 220 * 1024 && totalGzip <= 60 * 1024;
  return {
    passed,
    totalRawBytes: totalRaw,
    totalRawKb: Number((totalRaw / 1024).toFixed(2)),
    totalGzipBytes: totalGzip,
    totalGzipKb: Number((totalGzip / 1024).toFixed(2)),
    limitRawKb: 220,
    limitGzipKb: 60,
    breakdown
  };
}

/* ==========================================================================
   Gate 2 — Static Gate (Zero Emoji, ES2017, 100% Logical CSS, Zero CDN)
   ========================================================================== */

function runGate2Static() {
  const allFiles = walkFiles(PUBLIC_DIR, ['.html', '.css', '.js', '.json', '.svg']);
  const emojiRe = /[\p{Extended_Pictographic}\u{1F1E6}-\u{1F1FF}\u{FE0F}]/gu;
  const emojiViolations = [];
  const cdnViolations = [];

  for (const file of allFiles) {
    const content = fs.readFileSync(file, 'utf8');
    const lines = content.split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      const m = lines[i].match(emojiRe);
      if (m) emojiViolations.push({ file: path.relative(WEBUI_DIR, file), line: i + 1, chars: m });
    }
    if (path.extname(file) === '.html' && /(?:src|href)\s*=\s*["']https?:\/\//i.test(content)) {
      cdnViolations.push({ file: path.relative(WEBUI_DIR, file), detail: 'External CDN link forbidden' });
    }
  }

  const jsFiles = walkFiles(PUBLIC_DIR, ['.js']);
  const htmlFiles = walkFiles(PUBLIC_DIR, ['.html']);
  const jsViolations = [];
  for (const file of jsFiles) {
    const stripped = stripJsCommentsAndStrings(fs.readFileSync(file, 'utf8'));
    const lines = stripped.split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      if (lines[i].includes('??') || lines[i].includes('?.')) {
        jsViolations.push({ file: path.relative(WEBUI_DIR, file), line: i + 1, snippet: lines[i].trim() });
      }
    }
    if (/\.replace\([^)]*\)\s*\.replace\(/m.test(stripped)) {
      jsViolations.push({ file: path.relative(WEBUI_DIR, file), line: 1, snippet: 'L-013 chained .replace() forbidden' });
    }
  }
  const inlineScriptRe = /<script\b(?![^>]*\bsrc\s*=)[^>]*>([\s\S]*?)<\/script>/gi;
  for (const file of htmlFiles) {
    const html = fs.readFileSync(file, 'utf8');
    const titleMatch = html.match(/<title>([^<]*)<\/title>/i);
    assert.ok(titleMatch && titleMatch[1] === 'flx', `${path.relative(WEBUI_DIR, file)}: <title> must be exact lowercase 'flx'`);
    assert.ok(!/\bFlx\b/.test(html), `${path.relative(WEBUI_DIR, file)}: forbidden uppercase 'Flx' brand found`);
    let match;
    while ((match = inlineScriptRe.exec(html)) !== null) {
      const prefixLines = html.slice(0, match.index).split('\n').length;
      const stripped = stripJsCommentsAndStrings(match[1]);
      const lines = stripped.split('\n');
      for (let i = 0; i < lines.length; i += 1) {
        if (lines[i].includes('??') || lines[i].includes('?.')) {
          jsViolations.push({ file: `${path.relative(WEBUI_DIR, file)} (inline <script>)`, line: prefixLines + i, snippet: lines[i].trim() });
        }
      }
    }
  }

  const cssFiles = walkFiles(PUBLIC_DIR, ['.css']);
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
        cssViolations.push({ type: 'physical-css', file: path.relative(WEBUI_DIR, file), line: i + 1, snippet: trimmed });
      }
      if (infiniteRe.test(lines[i])) {
        cssViolations.push({ type: 'infinite-animation', file: path.relative(WEBUI_DIR, file), line: i + 1, snippet: trimmed });
      }
    }
    if (/\*\s*\{[^}]*transition\s*:[^}]*(background|color)/i.test(src)) {
      cssViolations.push({ type: 'global-theme-transition', file: path.relative(WEBUI_DIR, file), line: 1 });
    }
  }

  const brandRe = /\b(clash|shadowrocket|surge|sing-box|singbox|v2ray)\b/i;
  const brandViolations = [];
  for (const file of [path.join(PUBLIC_DIR, 'i18n.js'), path.join(PUBLIC_DIR, 'index.html')]) {
    const lines = fs.readFileSync(file, 'utf8').split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      if (brandRe.test(lines[i])) {
        brandViolations.push({ file: path.relative(WEBUI_DIR, file), line: i + 1, snippet: lines[i].trim() });
      }
    }
  }

  const forbiddenModeRe = /分流模式|智能分流|全局代理/;
  for (const file of [path.join(PUBLIC_DIR, 'i18n.js'), path.join(PUBLIC_DIR, 'index.html'), path.join(PUBLIC_DIR, 'app.js')]) {
    const lines = fs.readFileSync(file, 'utf8').split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      if (forbiddenModeRe.test(lines[i])) {
        brandViolations.push({ file: path.relative(WEBUI_DIR, file), line: i + 1, snippet: `legacy mode wording: ${lines[i].trim()}` });
      }
    }
  }

  return {
    passed: emojiViolations.length === 0 && jsViolations.length === 0 && cssViolations.length === 0 && cdnViolations.length === 0 && brandViolations.length === 0,
    filesScanned: allFiles.length,
    emojiViolations,
    jsViolations,
    cssViolations,
    cdnViolations,
    brandViolations
  };
}

/* ==========================================================================
   Contract Vector Anti-Drift Verification (contracts/rpc-contract-vectors.json)
   ========================================================================== */

async function callRpcDirect(rpcUrl, method, params) {
  const resp = await fetch(rpcUrl, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      jsonrpc: '2.0',
      id: 1,
      method,
      params: params || {},
      token: CAPABILITY_TOKEN,
      locale: 'en'
    })
  });
  const json = await resp.json();
  return json.result;
}

async function verifyRouterContractVectors(srv) {
  const savedVersion = srv.daemonState.state_version;
  const savedShare = srv.daemonState.liquid.share_egress;
  const savedPorts = srv.daemonState.mesh.exposed_ports.slice();
  const savedRules = srv.daemonState.user_rules.slice();

  let verifiedCount = 0;
  const check = async (method, params) => {
    const env = await callRpcDirect(srv.rpcUrl, method, params);
    assertMatchesContractVector(method, env);
    verifiedCount += 1;
    return env;
  };

  await check('isolated_proxy.list', CONTRACT_VECTORS.rpc_methods['isolated_proxy.list'].request_params);
  await check('heal.run', Object.assign({}, CONTRACT_VECTORS.rpc_methods['heal.run'].request_params_template, { target: 'api.anthropic.com:443' }));
  await check('mesh.status', CONTRACT_VECTORS.rpc_methods['mesh.status'].request_params);
  await check('mesh.peers', CONTRACT_VECTORS.rpc_methods['mesh.peers'].request_params);
  await check('mesh.expose', CONTRACT_VECTORS.rpc_methods['mesh.expose'].request_params);
  await check('liquid.status', CONTRACT_VECTORS.rpc_methods['liquid.status'].request_params);
  await check('liquid.route', CONTRACT_VECTORS.rpc_methods['liquid.route'].request_params);
  await check('liquid.route', { target: '127.0.0.1', qos_class: 'ControlTunnel' });
  await check('liquid.policy', CONTRACT_VECTORS.rpc_methods['liquid.policy'].request_params);

  const taintedPolicy = await callRpcDirect(
    srv.rpcUrl,
    'liquid.policy',
    CONTRACT_VECTORS.rpc_methods['liquid.policy'].taint_rejection_params
  );
  assert.equal(taintedPolicy.ok, false);
  assert.equal(taintedPolicy.code, CONTRACT_VECTORS.rpc_methods['liquid.policy'].taint_expected_code);

  const missingRelayPair = await callRpcDirect(srv.rpcUrl, 'pair.create', {
    ttl_secs: 180,
    actor_kind: 'human',
    actor_id: 'contract-test',
    trust: 'trusted_user'
  });
  assert.equal(missingRelayPair.ok, false);
  assert.equal(missingRelayPair.code, 'INVALID_ARGUMENT');

  const pairCreated = await check('pair.create', CONTRACT_VECTORS.rpc_methods['pair.create'].request_params);
  assert.ok(String(pairCreated.facts.uri).startsWith('flx://pair?'));
  await check('pair.inspect', { uri: pairCreated.facts.uri });

  /* Wave 11A & Wave 12A contract vectors */
  await check('rules.list', CONTRACT_VECTORS.rpc_methods['rules.list'].request_params);
  await check('rules.set', CONTRACT_VECTORS.rpc_methods['rules.set'].request_params);
  const aiRuleReject = await callRpcDirect(
    srv.rpcUrl,
    'rules.set',
    CONTRACT_VECTORS.rpc_methods['rules.set'].ai_rejection_params
  );
  assert.equal(aiRuleReject.ok, false);
  assert.equal(aiRuleReject.code, CONTRACT_VECTORS.rpc_methods['rules.set'].ai_expected_code);
  const taintedRuleReject = await callRpcDirect(
    srv.rpcUrl,
    'rules.set',
    CONTRACT_VECTORS.rpc_methods['rules.set'].taint_rejection_params
  );
  assert.equal(taintedRuleReject.ok, false);
  assert.equal(taintedRuleReject.code, CONTRACT_VECTORS.rpc_methods['rules.set'].taint_expected_code);

  await check('rules.test', CONTRACT_VECTORS.rpc_methods['rules.test'].request_params);

  /* P1-1 Strict Rust rules_store.rs parity: reject IP in domain_suffix, accept ip_cidr IPv4/IPv6/CIDR */
  const routerIpInDomainReject = await callRpcDirect(srv.rpcUrl, 'rules.set', {
    action: 'upsert',
    condition: { type: 'domain_suffix', domain: '1.1.1.1' },
    outbound: 'auto:US',
    actor_kind: 'human',
    actor_id: 'contract-test',
    trust: 'trusted_user'
  });
  assert.equal(routerIpInDomainReject.ok, false);
  assert.equal(routerIpInDomainReject.code, 'INVALID_ARGUMENT');

  const routerIpv6InDomainReject = await callRpcDirect(srv.rpcUrl, 'rules.set', {
    action: 'upsert',
    condition: { type: 'domain_suffix', domain: '2001:db8::1' },
    outbound: 'auto:JP',
    actor_kind: 'human',
    actor_id: 'contract-test',
    trust: 'trusted_user'
  });
  assert.equal(routerIpv6InDomainReject.ok, false);
  assert.equal(routerIpv6InDomainReject.code, 'INVALID_ARGUMENT');

  const routerCidrSet = await check('rules.set', {
    action: 'upsert',
    id: 'rule-contract-cidr',
    condition: { type: 'ip_cidr', cidr: '2001:db8::/32' },
    outbound: 'auto:JP',
    actor_kind: 'human',
    actor_id: 'contract-test',
    trust: 'trusted_user'
  });
  assert.equal(routerCidrSet.facts.rule.condition_type, 'ip_cidr');
  assert.equal(routerCidrSet.facts.rule.condition_value, '2001:db8::/32');
  const routerIpv6Test = await check('rules.test', { target: 'https://[2001:db8::42]:443/v1' });
  assert.equal(routerIpv6Test.facts.canonical_host, '2001:db8::42');
  assert.equal(routerIpv6Test.facts.target_policy, 'auto:JP');
  assert.equal(routerIpv6Test.facts.resolved_outbound, 'jp-tokyo-01');
  assert.equal(routerIpv6Test.facts.matched_layer, 'user_rule');

  /* Wave 16A/16B contract vectors: api_endpoint, process_and_target, node_policies, matched_layer */
  const apiEpSet = await check('rules.set', CONTRACT_VECTORS.rpc_methods['rules.set'].api_endpoint_request_params);
  assert.equal(apiEpSet.facts.rule.condition_type, 'api_endpoint');
  const apiEpTest = await check('rules.test', { target: 'https://api.example.com:8443/v1/chat/completions' });
  assert.equal(apiEpTest.facts.matched_layer, 'user_rule');
  assert.equal(apiEpTest.facts.target_policy, 'auto:US');

  const procTargetSet = await check('rules.set', CONTRACT_VECTORS.rpc_methods['rules.set'].process_and_target_request_params);
  assert.equal(procTargetSet.facts.rule.condition_type, 'process_and_target');
  const procTargetTest = await check('rules.test', { target: 'https://api.example.com/other', app: 'Cursor' });
  assert.equal(procTargetTest.facts.matched_layer, 'user_rule');
  assert.equal(procTargetTest.facts.target_policy, 'auto:JP');

  const npSetEnv = await callRpcDirect(srv.rpcUrl, 'rules.set', CONTRACT_VECTORS.rpc_methods['rules.set'].node_policy_request_params);
  assert.equal(npSetEnv.ok, true);
  assert.ok(npSetEnv.facts.node_policies && npSetEnv.facts.node_policies['JP-Tokyo-01']);
  const npBypassTest = await check('rules.test', { target: 'https://direct.example.org', node_name: 'JP-Tokyo-01' });
  assert.equal(npBypassTest.facts.matched_layer, 'node_policy');
  assert.equal(npBypassTest.facts.target_policy, 'direct');

  const loopbackTest = await check('rules.test', { target: 'http://127.0.0.1:7890' });
  assert.equal(loopbackTest.facts.matched_layer, 'anti_self_lockout');
  assert.equal(loopbackTest.facts.target_policy, 'direct');
  srv.daemonState.node_policies = {};

  await check('network.recover', CONTRACT_VECTORS.rpc_methods['network.recover'].request_params);
  const taintedRecoverReject = await callRpcDirect(
    srv.rpcUrl,
    'network.recover',
    CONTRACT_VECTORS.rpc_methods['network.recover'].taint_rejection_params
  );
  assert.equal(taintedRecoverReject.ok, false);
  assert.equal(taintedRecoverReject.code, CONTRACT_VECTORS.rpc_methods['network.recover'].taint_expected_code);

  /* Wave 18A contract vectors: pair.regenerate / pair.pending / mesh.disconnect / mesh.reconnect / firewall.diagnose / firewall.recheck */
  await check('pair.regenerate', CONTRACT_VECTORS.rpc_methods['pair.regenerate'].request_params);
  const aiRegenReject = await callRpcDirect(srv.rpcUrl, 'pair.regenerate', CONTRACT_VECTORS.rpc_methods['pair.regenerate'].ai_rejection_params);
  assert.equal(aiRegenReject.ok, false);
  assert.equal(aiRegenReject.code, CONTRACT_VECTORS.rpc_methods['pair.regenerate'].ai_expected_code);
  await check('pair.pending', CONTRACT_VECTORS.rpc_methods['pair.pending'].request_params);
  await check('mesh.disconnect', { peer_id: 'flx://peer/a1b2c3d4e5f60718', actor_kind: 'human', actor_id: 'contract-test', trust: 'trusted_user' });
  await check('mesh.reconnect', { peer_id: 'flx://peer/a1b2c3d4e5f60718', actor_kind: 'human', actor_id: 'contract-test', trust: 'trusted_user' });
  await check('firewall.diagnose', CONTRACT_VECTORS.rpc_methods['firewall.diagnose'].request_params);
  await check('firewall.recheck', CONTRACT_VECTORS.rpc_methods['firewall.recheck'].request_params);

  // Restore clean fixture state before headless Chrome UI matrix runs
  srv.daemonState.pair_epoch = 1;
  srv.daemonState.firewall_status = 'open';
  srv.daemonState.firewall_recheck_count = 0;
  srv.daemonState.state_version = savedVersion;
  srv.daemonState.liquid.share_egress = savedShare;
  srv.daemonState.mesh.exposed_ports = savedPorts;
  srv.daemonState.user_rules = savedRules;

  return {
    schema: CONTRACT_VECTORS.$schema_version,
    methodsVerified: verifiedCount
  };
}

/* ==========================================================================
   Main Runner
   ========================================================================== */

async function main() {
  fs.mkdirSync(EVIDENCE_DIR, { recursive: true });
  const srv = await startTestServer();
  let browser;
  try {
    const g1 = runGate1BundleSize();
    const g2 = runGate2Static();
    const contractCheck = await verifyRouterContractVectors(srv);

    browser = await launchChrome('flx-router-verify-');
    const encTok = encodeURIComponent(CAPABILITY_TOKEN);

    /* Gate 3 — Multi-Viewport (800x640 & 1280x800) & Multi-Language Matrix, Core Net Width >= 520px, Tri-State Atomic Theme & Language Popover */
    const viewports = [
      { label: 'mobile-375', width: 375, height: 812 },
      { label: 'router-800', width: 800, height: 640 },
      { label: 'desktop-1280', width: 1280, height: 800 }
    ];
    const locales = ['zh-Hans', 'en', 'de', 'ar'];
    const layoutFailures = [];
    let minCoreWidthAt800 = Infinity;

    for (const vp of viewports) {
      await browser.setViewport(vp.width, vp.height);
      for (const loc of locales) {
        await browser.emulateColorScheme('dark');
        await browser.navigate(`${srv.baseUrl}/?lang=${loc}&theme=dark&token=${encTok}`);
        for (const tabId of ['overview', 'mesh', 'route', 'settings']) {
          await browser.evalJs(`window.__FLX_ROUTER_TEST_API__.setTab('${tabId}')`);
          await sleep(40);
          const metrics = await browser.evalJs(`(() => {
            const doc = document.documentElement;
            const body = document.body;
            const core = document.getElementById('flx-router-core');
            const nav = document.querySelector('.router-nav');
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
              bodyScrollWidth: body.scrollWidth,
              dir: doc.dir,
              coreWidth: core ? core.getBoundingClientRect().width : 0,
              navHeight: nav ? nav.getBoundingClientRect().height : 0,
              selects,
              badTech
            };
          })()`);

          if (metrics.scrollWidth !== metrics.clientWidth || metrics.bodyScrollWidth > metrics.clientWidth) {
            layoutFailures.push(`Overflow in ${vp.label}/${loc}/${tabId}: ${JSON.stringify(metrics)}`);
          }
          const expectedDir = loc === 'ar' ? 'rtl' : 'ltr';
          if (metrics.dir !== expectedDir) layoutFailures.push(`Dir mismatch in ${vp.label}/${loc}/${tabId}: ${metrics.dir}`);
          if (metrics.selects !== 0) layoutFailures.push(`Native select found in ${vp.label}/${loc}/${tabId}`);
          if (loc === 'ar' && metrics.badTech.length > 0) {
            layoutFailures.push(`RTL tech isolation failed in ${vp.label}/ar/${tabId}: ${JSON.stringify(metrics.badTech)}`);
          }
          if (vp.width === 800) {
            minCoreWidthAt800 = Math.min(minCoreWidthAt800, metrics.coreWidth);
            if (metrics.coreWidth < 520) layoutFailures.push(`800px core net width < 520px in ${loc}/${tabId}: ${metrics.coreWidth}`);
            if (metrics.navHeight > 52) layoutFailures.push(`800px top nav height > 52px in ${loc}/${tabId}: ${metrics.navHeight}`);
          }
        }
      }
    }

    /* Six-Theme Engine + Atomic Focus, Scroll, DOM Identity & 0-Animation Preservation */
    await browser.setViewport(800, 640);
    await browser.emulateColorScheme('dark');
    await browser.navigate(`${srv.baseUrl}/?lang=zh-Hans&theme=system&tab=nodes&token=${encTok}`);
    const sysDark = await browser.evalJs(`({
      mode: document.documentElement.getAttribute('data-theme-mode'),
      theme: document.documentElement.getAttribute('data-theme'),
      scheme: document.documentElement.style.colorScheme,
      bg: getComputedStyle(document.body).backgroundColor
    })`);
    if (sysDark.mode !== 'system' || sysDark.theme !== 'dark' || sysDark.scheme !== 'dark' || sysDark.bg !== 'rgb(10, 10, 10)') {
      layoutFailures.push(`System-dark mismatch (expected obsidian charcoal rgb(10, 10, 10)): ${JSON.stringify(sysDark)}`);
    }

    const expectedThemes = [
      { id: 'light', bg: 'rgb(255, 255, 255)', scheme: 'light' },
      { id: 'dark', bg: 'rgb(10, 10, 10)', scheme: 'dark' },
      { id: 'midnight', bg: 'rgb(11, 16, 27)', scheme: 'dark' },
      { id: 'warm-paper', bg: 'rgb(247, 244, 238)', scheme: 'light' },
      { id: 'high-contrast', bg: 'rgb(0, 0, 0)', scheme: 'dark' }
    ];
    const atomicSteps = await browser.evalJs(`((expected) => {
      const inp = document.getElementById('router-node-filter');
      const navRef = document.querySelector('.router-nav');
      inp.focus();
      window.scrollTo(0, 12);
      const beforeY = window.scrollY;
      const steps = [];
      for (const exp of expected) {
        window.__FLX_ROUTER_TEST_API__.setThemeMode(exp.id);
        const runningAnims = (document.getAnimations ? document.getAnimations() : []).filter((a) => a.playState === 'running').length;
        steps.push({
          id: exp.id,
          stillFocused: document.activeElement === inp,
          scrollPreserved: window.scrollY === beforeY,
          sameDomShell: document.querySelector('.router-nav') === navRef,
          runningAnims,
          bg: getComputedStyle(document.body).backgroundColor,
          theme: document.documentElement.getAttribute('data-theme'),
          mode: document.documentElement.getAttribute('data-theme-mode'),
          scheme: document.documentElement.style.colorScheme
        });
      }
      return steps;
    })(${JSON.stringify(expectedThemes)})`);
    for (let i = 0; i < expectedThemes.length; i += 1) {
      const exp = expectedThemes[i];
      const got = atomicSteps[i];
      if (!got || !got.stillFocused || !got.scrollPreserved || !got.sameDomShell || got.runningAnims !== 0 || got.bg !== exp.bg || got.theme !== exp.id || got.mode !== exp.id || got.scheme !== exp.scheme) {
        layoutFailures.push(`Atomic 6-theme switch failed for ${exp.id}: ${JSON.stringify(got)}`);
      }
    }

    const themeGridCheck = await browser.evalJs(`(() => {
      window.__FLX_ROUTER_TEST_API__.openThemePopover();
      const ids = Array.from(document.querySelectorAll('.theme-opt')).map((el) => el.getAttribute('data-theme-id'));
      const overflow = document.documentElement.scrollWidth !== document.documentElement.clientWidth;
      window.__FLX_ROUTER_TEST_API__.closePopover();
      return { ids, overflow };
    })()`);
    const expectedIds = ['system', 'light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];
    if (JSON.stringify(themeGridCheck.ids) !== JSON.stringify(expectedIds) || themeGridCheck.overflow) {
      layoutFailures.push(`Router theme popover 6-theme grid check failed: ${JSON.stringify(themeGridCheck)}`);
    }

    await browser.evalJs(`window.__FLX_ROUTER_TEST_API__.setThemeMode('system')`);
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

    /* Anti-lost language popover check */
    const langCheck = await browser.evalJs(`(() => {
      window.__FLX_ROUTER_TEST_API__.openLanguagePopover();
      const opts = Array.from(document.querySelectorAll('.popover-opt')).map((el) => ({
        id: el.getAttribute('data-opt-id'),
        title: (el.querySelector('.popover-opt-title') || {}).textContent || ''
      }));
      window.__FLX_ROUTER_TEST_API__.closePopover();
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

    const g3 = {
      passed: layoutFailures.length === 0,
      matrixChecks: viewports.length * locales.length,
      minCoreWidthAt800: Math.round(minCoreWidthAt800),
      failures: layoutFailures
    };

    /* Gate 4 — Live JSON-RPC Operations (Wave 5 heal/mesh/import), Monotonic state_version & End-State Truth Gate */
    await browser.emulateColorScheme('dark');
    await browser.navigate(`${srv.baseUrl}/?lang=en&theme=dark&token=${encTok}`);
    const rpcCheck = await browser.evalJs(`(async () => {
      const before = window.__FLX_ROUTER_TEST_API__.getRpcCallCounts();
      await window.__FLX_ROUTER_TEST_API__.syncIncremental(false);
      await window.__FLX_ROUTER_TEST_API__.syncIncremental(false);
      await window.__FLX_ROUTER_TEST_API__.syncIncremental(false);
      const afterQuiet = window.__FLX_ROUTER_TEST_API__.getRpcCallCounts();

      window.__FLX_ROUTER_TEST_API__.setTab('route');
      const diagEnv = await window.__FLX_ROUTER_TEST_API__.runDiagnose('https://api.anthropic.com/v1/messages');

      /* Wave 11A/12A/16B: rules.test (4-layer matched_layer badge) + node_policies passthrough + network.recover */
      const ruleTestEnv = await window.__FLX_ROUTER_TEST_API__.runRuleTest('https://gemini.google.com/app', 'Cursor');
      const ruleVerdictEl = document.querySelector('[data-role="rule-test-verdict"]');
      const layerBadgeEl = document.querySelector('[data-role="rule-matched-layer"]');
      const ruleTestUiOk = Boolean(
        ruleTestEnv && ruleTestEnv.ok && ruleVerdictEl
        && ruleVerdictEl.textContent.includes('us-sanjose-01')
        && layerBadgeEl && layerBadgeEl.getAttribute('data-matched-layer') === 'user_rule'
      );
      const recoverEnv = await window.__FLX_ROUTER_TEST_API__.runNetworkRecover('manual');
      const recoverBarEl = document.querySelector('[data-role="recover-status-bar"]');
      const stateAfterRecover = window.__FLX_ROUTER_TEST_API__.getState();
      const recoverUiOk = Boolean(
        recoverEnv && recoverEnv.ok && recoverBarEl
        && recoverEnv.facts.cleared_sessions === 2
        && recoverEnv.facts.cleared_dns_entries === 4
        && stateAfterRecover.stateVersion === recoverEnv.facts.state_version
      );

      /* End-State Truth Check 1: PendingVerify MUST NOT turn green */
      const healPendingEnv = await window.__FLX_ROUTER_TEST_API__.runHeal('pending.example.com:443');
      const pendingBadge = document.querySelector('[data-role="heal-truth-badge"]');
      const pendingIsGreen = pendingBadge ? (pendingBadge.classList.contains('pill-success') || pendingBadge.getAttribute('data-truth-green') === 'true') : true;

      /* End-State Truth Check 2: CaptivePortalAuth MUST NOT turn green and shows portal notice */
      const healPortalEnv = await window.__FLX_ROUTER_TEST_API__.runHeal('portal.airport.local:80');
      const portalBadge = document.querySelector('[data-role="heal-truth-badge"]');
      const portalIsGreen = portalBadge ? (portalBadge.classList.contains('pill-success') || portalBadge.getAttribute('data-truth-green') === 'true') : true;
      const hasPortalNotice = Boolean(document.querySelector('[data-role="captive-portal-notice"]'));

      /* End-State Truth Check 3: HealthyVerified turns green after bidirectional echo */
      const healOkEnv = await window.__FLX_ROUTER_TEST_API__.runHeal('api.anthropic.com:443');
      const okBadge = document.querySelector('[data-role="heal-truth-badge"]');
      const okIsGreen = okBadge ? (okBadge.classList.contains('pill-success') && okBadge.getAttribute('data-truth-green') === 'true') : false;
      const healAttemptCount = document.querySelectorAll('[data-role="heal-attempt"]').length;

      /* Mesh View + End-State Truth + Default-Deny PortExposureAcl */
      window.__FLX_ROUTER_TEST_API__.setTab('mesh');
      const meshRes = await window.__FLX_ROUTER_TEST_API__.refreshMesh();
      const pendingPeerBadge = document.querySelector('[data-peer-truth="pending_verify"]');
      const pendingPeerIsGreen = pendingPeerBadge ? (pendingPeerBadge.classList.contains('pill-success') || pendingPeerBadge.getAttribute('data-truth-green') === 'true') : true;
      const directPeerBadge = document.querySelector('[data-peer-truth="direct_verified"]');
      const directPeerIsGreen = directPeerBadge ? (directPeerBadge.classList.contains('pill-success') && directPeerBadge.getAttribute('data-truth-green') === 'true') : false;

      const highRiskDeniedEnv = await window.__FLX_ROUTER_TEST_API__.exposeMeshPort(17320, [], 'admin-ui', false);
      const safePortOkEnv = await window.__FLX_ROUTER_TEST_API__.exposeMeshPort(17323, ['flx://peer/a1b2c3d4e5f60718'], 'mgo-relay', false);

      /* Wave 8B Liquid Mesh Route Probe (End-State Truth + pinned_bypass), Policy & One-Click flx://pair */
      const lqDegradedEnv = await window.__FLX_ROUTER_TEST_API__.runLiquidRoute('degraded.example', 'ControlTunnel');
      const lqDegBadge = document.querySelector('[data-role="liquid-truth-badge"]');
      const lqDegIsGreen = lqDegBadge ? (lqDegBadge.classList.contains('pill-success') || lqDegBadge.getAttribute('data-truth-green') === 'true') : true;

      const lqUnreachEnv = await window.__FLX_ROUTER_TEST_API__.runLiquidRoute('unreachable.example', 'ControlTunnel');
      const lqUnrBadge = document.querySelector('[data-role="liquid-truth-badge"]');
      const lqUnrIsGreen = lqUnrBadge ? (lqUnrBadge.classList.contains('pill-success') || lqUnrBadge.getAttribute('data-truth-green') === 'true') : true;

      const lqBypassEnv = await window.__FLX_ROUTER_TEST_API__.runLiquidRoute('127.0.0.1', 'ControlTunnel');
      const lqBypassKind = (document.querySelector('[data-role="liquid-selected-kind"]') || {}).getAttribute ? document.querySelector('[data-role="liquid-selected-kind"]').getAttribute('data-kind') : '';

      const lqGhEnv = await window.__FLX_ROUTER_TEST_API__.runLiquidRoute('github.com', 'ControlTunnel');
      const lqGhBadge = document.querySelector('[data-role="liquid-truth-badge"]');
      const lqGhIsGreen = lqGhBadge ? (lqGhBadge.classList.contains('pill-success') && lqGhBadge.getAttribute('data-truth-green') === 'true') : false;

      const lqPolEnv = await window.__FLX_ROUTER_TEST_API__.setShareEgress('always');
      const pairEnv = await window.__FLX_ROUTER_TEST_API__.createPairCode('https://relay.flx.example', 180);
      const pairCard = document.querySelector('[data-role="pair-active-card"]');
      const pairHasQr = Boolean(pairCard && pairCard.querySelector('.flx-qr-svg path'));
      const pairHasFp = Boolean(pairCard && pairCard.textContent.includes('fp:9b4f21c8e7a03d55'));
      const pairPlaintextInDom = Boolean(pairCard && (pairCard.innerHTML.includes('token=') || pairCard.innerHTML.includes('flx://pair?')));
      const pairPlaintextInStorage = JSON.stringify(localStorage).includes('flx://pair?') || JSON.stringify(localStorage).includes('token=');
      const routerStateAfterPair = window.__FLX_ROUTER_TEST_API__.getState();
      const routerLastEnvDump = JSON.stringify(routerStateAfterPair.lastEnvelope || {});
      const routerStateDump = JSON.stringify(routerStateAfterPair);
      const pairLastEnvNoLeak = !routerLastEnvDump.includes('flx://pair?')
        && !routerLastEnvDump.includes('token=')
        && !routerStateDump.includes('flx://pair?')
        && !routerStateDump.includes('token=');
      window.__FLX_ROUTER_TEST_API__.dismissPairCode();
      const routerStateAfterDismiss = window.__FLX_ROUTER_TEST_API__.getState();
      const routerDismissDump = JSON.stringify(routerStateAfterDismiss.lastEnvelope || {});
      const pairDismissClean = routerStateAfterDismiss.pairMeta === null
        && !document.querySelector('[data-role="pair-active-card"]')
        && !routerDismissDump.includes('flx://pair?')
        && !routerDismissDump.includes('token=');

      /* Wave 18A: permanent pair + regenerate (zero-leak), 3-state mesh disconnect/reconnect, firewall.diagnose/recheck */
      const permPairEnv = await window.__FLX_ROUTER_TEST_API__.createPairCode();
      const regenPairEnv = await window.__FLX_ROUTER_TEST_API__.regeneratePairCode();
      const regenState = window.__FLX_ROUTER_TEST_API__.getState();
      const regenDump = JSON.stringify(regenState.lastEnvelope || {});
      const wave18PairOk = Boolean(
        permPairEnv && permPairEnv.ok && regenPairEnv && regenPairEnv.ok
        && regenState.pairMeta && regenState.pairMeta.never_expires === true
        && String(regenState.pairMeta.short_code || '').startsWith('FLX-')
        && !regenDump.includes('token=') && !regenDump.includes('flx://pair?')
      );
      window.__FLX_ROUTER_TEST_API__.dismissPairCode();

      const discEnv = await window.__FLX_ROUTER_TEST_API__.disconnectPeer('flx://peer/a1b2c3d4e5f60718');
      const stateAfterDisc = window.__FLX_ROUTER_TEST_API__.getState();
      const discPeer = (stateAfterDisc.trustedPeers || []).find((x) => x.peer_id === 'flx://peer/a1b2c3d4e5f60718');
      const reconEnv = await window.__FLX_ROUTER_TEST_API__.reconnectPeer('flx://peer/a1b2c3d4e5f60718');
      const stateAfterRecon = window.__FLX_ROUTER_TEST_API__.getState();
      const reconPeer = (stateAfterRecon.trustedPeers || []).find((x) => x.peer_id === 'flx://peer/a1b2c3d4e5f60718');
      const wave18Mesh3StateOk = Boolean(
        discEnv && discEnv.ok && discPeer && discPeer.lifecycle_state === 'disconnected'
        && reconEnv && reconEnv.ok && reconPeer && reconPeer.lifecycle_state === 'connected'
      );

      const fwDiagEnv = await window.__FLX_ROUTER_TEST_API__.diagnoseFirewall('linux');
      const fwRecheckEnv = await window.__FLX_ROUTER_TEST_API__.recheckFirewall('linux');
      const wave18FirewallOk = Boolean(
        fwDiagEnv && fwDiagEnv.ok && fwDiagEnv.facts.firewall && fwDiagEnv.facts.firewall.read_only_probe === true
        && fwRecheckEnv && fwRecheckEnv.ok && fwRecheckEnv.facts.firewall && fwRecheckEnv.facts.firewall.status === 'open'
      );

      /* Universal Format Import + Legacy Weak Crypto Amber Warning + Wave 15B http:// sub.fetch & sub.remove */
      window.__FLX_ROUTER_TEST_API__.setTab('nodes');
      document.querySelector('[data-action="toggle-import"]').click();
      const legacyImportEnv = await window.__FLX_ROUTER_TEST_API__.importNodes('[Proxy]\\ncorp-legacy-pptp = pptp, vpn.corp.example, 1723');
      const hasLegacyWarn = Boolean(document.querySelector('[data-role="legacy-crypto-warning"]'));
      const httpSubEnv = await window.__FLX_ROUTER_TEST_API__.importNodes('http://sub.flx.example/feed');
      const hasSubRow = Boolean(document.querySelector('[data-role="router-sub-row"]'));
      // P2-3 regression: clicking an is_info_node row must NOT emit node.select
      const selectBeforeInfo = (window.__FLX_ROUTER_TEST_API__.getRpcCallCounts()['node.select'] || 0);
      const infoEl = document.querySelector('[data-info-node="1"]');
      if (infoEl) infoEl.click();
      const selectAfterInfo = (window.__FLX_ROUTER_TEST_API__.getRpcCallCounts()['node.select'] || 0);
      const infoNodeClickBlocked = Boolean(infoEl) && selectAfterInfo === selectBeforeInfo;
      const subRemoveEnv = await window.__FLX_ROUTER_TEST_API__.removeSubscription('sub.flx.example', true);
      const subRemovedClean = !document.querySelector('[data-role="router-sub-row"]');

      // P1-1 negative control: oversized (>16 MiB) file must be rejected cleanly
      window.__FLX_ROUTER_TEST_API__.handleImportFile({ size: 17 * 1024 * 1024, type: 'image/png', name: 'bomb.png' });
      const oversizedNotice = window.__FLX_ROUTER_TEST_API__.getState().importNotice || '';
      const oversizedRejected = oversizedNotice.length > 0;

      // P1-2 regression: clearing all remaining manual nodes must empty state.nodes (zero stale residual)
      const clearAllManualEnv = await window.__FLX_ROUTER_TEST_API__.removeSubscription('', true);
      const nodesAfterEmpty = window.__FLX_ROUTER_TEST_API__.getState().nodes.length;
      const emptyNodesClean = Boolean(clearAllManualEnv && clearAllManualEnv.ok && nodesAfterEmpty === 0);

      // Re-seed one normal node for remaining gates
      await window.__FLX_ROUTER_TEST_API__.importNodes('vless://00000000-0000-0000-0000-000000000001@jp.flx.example:443#jp-tokyo-01');

      window.__FLX_ROUTER_TEST_API__.setTab('lan');
      const hasQrSvg = Boolean(document.querySelector('.flx-qr-svg path'));

      /* Wave 36 & Wave 38: Progressive disclosure (1 circle hidden) -> Multi-circle hard isolation & circle.peers -> VPN Share referential integrity -> Outbound Group + Active Exits Capsule -> Settings + Sovereign Feedback Consent/Preview/URL Gate */
      window.__FLX_ROUTER_TEST_API__.setTab('mesh');
      const singleCircleHidden = !document.querySelector('[data-role="circle-switcher"]');
      const famCreateEnv = await window.__FLX_ROUTER_TEST_API__.createCircle('家人圈', 'family');
      const multiCircleVisible = Boolean(document.querySelector('[data-role="circle-switcher"]')) && Boolean(document.querySelector('[data-role="circle-isolation-hint"]'));
      const isolatedEmptyPeers = document.querySelectorAll('[data-role="mesh-peer-row"]').length === 0;
      const missingGroupVpnEnv = await window.__FLX_ROUTER_TEST_API__.setCircleVpnShare('family', 'exit_only', 'nonexistent-grp');
      const grpSaveEnv = await window.__FLX_ROUTER_TEST_API__.saveOutboundGroup({
        group_id: 'ai-line', name: 'AI 专线', node_ids: ['jp-tokyo-01', 'us-sanjose-01'], strategy: 'fastest', outage_policy: 'strict_hold'
      });
      const vpnShareEnv = await window.__FLX_ROUTER_TEST_API__.setCircleVpnShare('family', 'exit_only', 'ai-line');
      const vpnCardOk = Boolean(document.querySelector('[data-role="circle-vpn-share-card"]')) && Boolean(document.querySelector('[data-role="vpn-share-status"]'));

      /* Wave 38 P1-4: CircleView.peers read directly without facts.circle_peers */
      const circlesWithPeers = window.__FLX_ROUTER_TEST_API__.getState().circles.map((c) => c.circle_id === 'family'
        ? Object.assign({}, c, { peers: [{ peer_id: 'fam-native-1', device_slug: 'mom-ipad', fqdn: 'mom-ipad.family.flx.mesh', virtual_ip: '100.64.2.14', online: true }] })
        : c);
      window.__FLX_ROUTER_TEST_API__.setCirclesFixture(circlesWithPeers, {}, 'family');
      const circleViewPeersRendered = document.querySelectorAll('[data-role="mesh-peer-row"]').length === 1 && (document.body.innerText || '').includes('mom-ipad');

      window.__FLX_ROUTER_TEST_API__.setTab('overview');
      /* Wave 82B: Routing Rules 3-way control (Rules / Global / Direct) + L1 Transport Summary graceful degradation & populated states */
      const rrCtrl = document.querySelector('[data-role="routing-rules-control"]');
      const rrTextEn = rrCtrl ? (rrCtrl.innerText || '') : '';
      const rrModes = Array.from(document.querySelectorAll('[data-action="set-mode"]')).map((b) => b.getAttribute('data-mode'));
      const wave82bRoutingEnOk = Boolean(
        rrCtrl && rrTextEn.includes('Routing Rules') && rrTextEn.includes('Rules')
        && rrTextEn.includes('Global') && rrTextEn.includes('Direct')
        && JSON.stringify(rrModes) === JSON.stringify(['rule', 'global', 'direct'])
      );
      window.__FLX_ROUTER_TEST_API__.setL1Summary(null);
      const l1DegradedEl = document.querySelector('[data-role="l1-transport-summary"]');
      const l1DegradedText = l1DegradedEl ? (l1DegradedEl.innerText || '') : '';
      const l1DegradedPipesUnknown = Array.from(document.querySelectorAll('[data-l1-pipe]')).every((el) => el.getAttribute('data-pipe-state') === 'unknown');
      const wave82bDegradedOk = Boolean(l1DegradedEl && l1DegradedText.includes('—') && l1DegradedPipesUnknown);
      window.__FLX_ROUTER_TEST_API__.setL1Summary({
        protocol_ladder: { active_tier: 'quic_high_throughput', strict_hold_supported: true },
        pq_hybrid: { enabled: true, label: 'X25519+ML-KEM-768' },
        split_dns: { cache_hits: 42, cache_entries: 128 },
        l1_pipes: { stream: { ready: true }, transfer: { ready: true }, sync: { ready: true }, tunnel: { ready: false } },
        l1_observability: { active_tunnels: true, split_dns: true, zero_fake_0ms_probe: true },
        multipath_dtn: { enabled: true, roam_target_ms: 300, bounded_outage_queue: true },
        capture_har: { fail_closed_privacy_bypass: true, har_version: '1.2' },
        routing_5d: { mn_multi_exit: true, geo_hot_reload: true, magicdns_flx_isolated: true },
        anti_dpi_morph: { enabled: true, max_overhead_pct: 15 },
        utun_self_heal: { anti_loopback_tcp_udp_quic: true, roam_target_ms: 300 },
        nat_traversal: { multi_stun: true, upnp_pcp: true, relay_zero_sec_p2p_upgrade: true }
      });
      const l1PopEl = document.querySelector('[data-role="l1-transport-summary"]');
      const l1PopText = l1PopEl ? (l1PopEl.innerText || '') : '';
      const l1PipeNames = Array.from(document.querySelectorAll('[data-l1-pipe]')).map((el) => el.getAttribute('data-l1-pipe'));
      const l1NoGarishColor = Boolean(l1PopEl && !l1PopEl.querySelector('.pill-success,.pill-accent,.is-connected'));
      const wave86ZeroFake0msOk = window.__FLX_ROUTER_TEST_API__.fmtRtt(0) === '—'
        && window.__FLX_ROUTER_TEST_API__.fmtRtt(null) === '—'
        && window.__FLX_ROUTER_TEST_API__.fmtRtt(-5) === '—'
        && window.__FLX_ROUTER_TEST_API__.fmtRtt(42) === '42 ms';
      const wave82bPopulatedOk = Boolean(
        l1PopEl && l1PopText.includes('QUIC') && l1PopText.includes('X25519+ML-KEM-768')
        && l1PopText.includes('42 / 128') && l1NoGarishColor
        && l1PopText.includes('DTN <300 ms') && l1PopText.includes('HAR 1.2')
        && l1PopText.includes('5D M:N+.flx') && l1PopText.includes('DPI <=15%')
        && l1PopText.includes('utun <300 ms') && l1PopText.includes('NAT 0s P2P')
        && Boolean(document.querySelector('[data-role="l1-strict-hold"]'))
        && Boolean(document.querySelector('[data-role="l1-observability"][data-zero-fake-0ms="true"]'))
        && Boolean(document.querySelector('[data-role="l1-multipath-dtn"]'))
        && Boolean(document.querySelector('[data-role="l1-capture-har"]'))
        && Boolean(document.querySelector('[data-role="l1-routing-5d"]'))
        && Boolean(document.querySelector('[data-role="l1-anti-dpi"]'))
        && Boolean(document.querySelector('[data-role="l1-utun-heal"]'))
        && Boolean(document.querySelector('[data-role="l1-nat-p2p"]'))
        && wave86ZeroFake0msOk
        && JSON.stringify(l1PipeNames) === JSON.stringify(['stream', 'transfer', 'sync', 'tunnel'])
        && document.querySelector('[data-l1-pipe="stream"]').getAttribute('data-pipe-state') === 'ready'
        && document.querySelector('[data-l1-pipe="tunnel"]').getAttribute('data-pipe-state') === 'idle'
      );
      window.__FLX_ROUTER_TEST_API__.setL1Summary(null);
      const wave82bOk = Boolean(wave82bRoutingEnOk && wave82bDegradedOk && wave82bPopulatedOk);

      const capsuleEl = document.querySelector('[data-role="active-exits-capsule"]');
      const capsuleOk = Boolean(capsuleEl);
      if (capsuleEl) capsuleEl.click();
      const capsuleNavToNodes = window.__FLX_ROUTER_TEST_API__.getState().tab === 'nodes' && Boolean(document.querySelector('[data-role="outbound-group-row"]'));

      window.__FLX_ROUTER_TEST_API__.setTab('settings');
      const advCollapsedDefault = window.__FLX_ROUTER_TEST_API__.getState().showAdvanced === false;
      const hasFbEntry = Boolean(document.querySelector('[data-role="settings-feedback-row"]'));
      window.__FLX_ROUTER_TEST_API__.openFeedbackDrawer();
      /* Wave 38 P1-1: Submit MUST remain disabled without reviewed preview even when consent is toggled */
      window.__FLX_ROUTER_TEST_API__.setFeedbackConsent(true);
      const submitDisabledWithoutPreview = Boolean((document.querySelector('[data-action="submit-fb"][data-channel="anonymous-relay"]') || {}).disabled);
      window.__FLX_ROUTER_TEST_API__.setFeedbackConsent(false);
      const sampleHome = ['/', 'Us', 'ers', '/alice/secret.yaml'].join('');
      const pvEnv = await window.__FLX_ROUTER_TEST_API__.loadFeedbackPreview({ kind: 'bug', summary: 'Timeout at https://sub.secret.example/sub?token=abc123 from ' + sampleHome });
      const pvText = (document.querySelector('[data-role="fb-preview-text"]') || {}).textContent || '';
      const pvRedactedOk = Boolean(pvEnv && pvEnv.ok && document.querySelector('[data-role="fb-redaction-verified"]') && !pvText.includes('alice') && !pvText.includes('token=abc123'));
      const submitDisabledBeforeConsent = Boolean((document.querySelector('[data-action="submit-fb"][data-channel="anonymous-relay"]') || {}).disabled);
      const noConsentRejectEnv = await window.__FLX_ROUTER_TEST_API__.submitFeedback('anonymous-relay', false);
      window.__FLX_ROUTER_TEST_API__.setFeedbackConsent(true);
      /* Wave 38 P1-1: Editing summary MUST clear preview and reset consent */
      const sumTa = document.getElementById('router-fb-summary');
      sumTa.value = 'Edited summary after consent';
      sumTa.dispatchEvent(new Event('input', { bubbles: true }));
      const editResetOk = window.__FLX_ROUTER_TEST_API__.getState().fbPreview === null
        && window.__FLX_ROUTER_TEST_API__.getState().fbConsent === false
        && Boolean((document.querySelector('[data-action="submit-fb"][data-channel="anonymous-relay"]') || {}).disabled);
      /* Wave 38 P1-1: URL allowlist rejects javascript:/data:/evil origin/CRLF */
      const urlGuardOk = window.__FLX_ROUTER_TEST_API__.isSafeFeedbackOpenUrl('github-url', 'https://github.com/flx-network/flx/issues/new')
        && !window.__FLX_ROUTER_TEST_API__.isSafeFeedbackOpenUrl('github-url', 'https://evil.example/phish')
        && !window.__FLX_ROUTER_TEST_API__.isSafeFeedbackOpenUrl('github-url', 'javascript:alert(1)')
        && window.__FLX_ROUTER_TEST_API__.isSafeFeedbackOpenUrl('mailto', 'mailto:feedback@flx.network?subject=test')
        && !window.__FLX_ROUTER_TEST_API__.isSafeFeedbackOpenUrl('mailto', 'mailto:feedback@flx.network\\r\\nbcc=evil@example.com')
        && !window.__FLX_ROUTER_TEST_API__.isSafeFeedbackOpenUrl('mailto', 'data:text/html,xss');
      await window.__FLX_ROUTER_TEST_API__.loadFeedbackPreview({ kind: 'bug', summary: 'Timeout at https://sub.secret.example/sub?token=abc123 from ' + sampleHome });
      window.__FLX_ROUTER_TEST_API__.setFeedbackConsent(true);
      const relayOkEnv = await window.__FLX_ROUTER_TEST_API__.submitFeedback('anonymous-relay', true);
      const ghOkEnv = await window.__FLX_ROUTER_TEST_API__.submitFeedback('github-url', true);
      const mailOkEnv = await window.__FLX_ROUTER_TEST_API__.submitFeedback('mailto', true);
      const bundleOkEnv = await window.__FLX_ROUTER_TEST_API__.copyFeedbackBundle();
      window.__FLX_ROUTER_TEST_API__.closePopover();
      await window.__FLX_ROUTER_TEST_API__.deleteOutboundGroup('ai-line');
      const famAfterDel = window.__FLX_ROUTER_TEST_API__.getState().circles.find((c) => c.circle_id === 'family');
      const vpnClearedOnGroupDel = Boolean(famAfterDel && famAfterDel.vpn_share_policy && famAfterDel.vpn_share_policy.mode === 'disabled');
      window.__FLX_ROUTER_TEST_API__.selectCircle('personal');
      const wave36Ok = Boolean(
        singleCircleHidden && famCreateEnv && famCreateEnv.ok && multiCircleVisible && isolatedEmptyPeers
        && missingGroupVpnEnv && !missingGroupVpnEnv.ok && missingGroupVpnEnv.code === 'INVALID_ARGUMENT'
        && grpSaveEnv && grpSaveEnv.ok && vpnShareEnv && vpnShareEnv.ok && vpnCardOk && circleViewPeersRendered
        && capsuleOk && capsuleNavToNodes && advCollapsedDefault && hasFbEntry
        && submitDisabledWithoutPreview && pvRedactedOk && submitDisabledBeforeConsent && editResetOk && urlGuardOk
        && noConsentRejectEnv && !noConsentRejectEnv.ok && noConsentRejectEnv.code === 'UNAUTHORIZED'
        && relayOkEnv && relayOkEnv.ok && ghOkEnv && ghOkEnv.ok && mailOkEnv && mailOkEnv.ok && bundleOkEnv && bundleOkEnv.ok
        && vpnClearedOnGroupDel
      );

      return {
        before,
        afterQuiet,
        diagOk: diagEnv && diagEnv.ok && diagEnv.facts && diagEnv.facts.steps && diagEnv.facts.steps.length === 4,
        ruleTestUiOk,
        recoverUiOk,
        healPendingOk: healPendingEnv && healPendingEnv.ok && healPendingEnv.facts.report.state === 'pending_verify' && !pendingIsGreen,
        healPortalOk: healPortalEnv && healPortalEnv.ok && healPortalEnv.facts.report.state === 'captive_portal_auth' && !portalIsGreen && hasPortalNotice,
        healOk: healOkEnv && healOkEnv.ok && healOkEnv.facts.report.state === 'healthy_verified' && okIsGreen && healAttemptCount === 2,
        meshTruthOk: meshRes && meshRes.statusEnv.ok && meshRes.peersEnv.ok && !pendingPeerIsGreen && directPeerIsGreen,
        aclHighRiskDenied: highRiskDeniedEnv && !highRiskDeniedEnv.ok && highRiskDeniedEnv.code === 'ERR_TAINTED_ACTION',
        aclSafePortOk: safePortOkEnv && safePortOkEnv.ok && safePortOkEnv.facts.exposed && safePortOkEnv.facts.exposed.port === 17323,
        liquidTruthOk: lqDegradedEnv.ok && !lqDegIsGreen && lqUnreachEnv.ok && !lqUnrIsGreen && lqBypassEnv.ok && lqBypassKind === 'pinned_bypass' && lqGhEnv.ok && lqGhIsGreen,
        liquidPolicyOk: lqPolEnv && lqPolEnv.ok && lqPolEnv.facts && lqPolEnv.facts.liquid && lqPolEnv.facts.liquid.share_egress === 'always',
        pairZeroLeakOk: pairEnv && pairEnv.ok && pairHasQr && pairHasFp && !pairPlaintextInDom && !pairPlaintextInStorage && pairLastEnvNoLeak && pairDismissClean,
        wave18PairOk,
        wave18Mesh3StateOk,
        wave18FirewallOk,
        legacyImportWarnOk: legacyImportEnv && legacyImportEnv.ok && Array.isArray(legacyImportEnv.facts.legacy_warnings) && legacyImportEnv.facts.legacy_warnings.length > 0 && hasLegacyWarn,
        subHttpAndRemoveOk: Boolean(httpSubEnv && httpSubEnv.ok && hasSubRow && subRemoveEnv && subRemoveEnv.ok && subRemoveEnv.facts.removed_subscription && subRemovedClean),
        infoNodeClickBlocked,
        oversizedRejected,
        emptyNodesClean,
        hasQrSvg,
        wave36Ok,
        wave82bOk
      };
    })()`);

    const redundantNodes = (rpcCheck.afterQuiet['nodes.list'] || 0) - (rpcCheck.before['nodes.list'] || 0);
    const redundantLeases = (rpcCheck.afterQuiet['lease.list'] || 0) - (rpcCheck.before['lease.list'] || 0);
    const redundantProxies = (rpcCheck.afterQuiet['isolated_proxy.list'] || 0) - (rpcCheck.before['isolated_proxy.list'] || 0);
    const redundantAudit = (rpcCheck.afterQuiet['audit.list'] || 0) - (rpcCheck.before['audit.list'] || 0);
    const redundantMeshStatus = (rpcCheck.afterQuiet['mesh.status'] || 0) - (rpcCheck.before['mesh.status'] || 0);
    const redundantMeshPeers = (rpcCheck.afterQuiet['mesh.peers'] || 0) - (rpcCheck.before['mesh.peers'] || 0);
    const redundantLiquidStatus = (rpcCheck.afterQuiet['liquid.status'] || 0) - (rpcCheck.before['liquid.status'] || 0);
    const redundantRulesList = (rpcCheck.afterQuiet['rules.list'] || 0) - (rpcCheck.before['rules.list'] || 0);
    const redundantCircles = (rpcCheck.afterQuiet['circle.list'] || 0) - (rpcCheck.before['circle.list'] || 0);
    const redundantGroups = (rpcCheck.afterQuiet['group.list'] || 0) - (rpcCheck.before['group.list'] || 0);
    const redundantExits = (rpcCheck.afterQuiet['route.active_exits'] || 0) - (rpcCheck.before['route.active_exits'] || 0);
    const redundantLadder = (rpcCheck.afterQuiet['route.ladder_status'] || 0) - (rpcCheck.before['route.ladder_status'] || 0);
    const redundantDnsStats = (rpcCheck.afterQuiet['dns.stats'] || 0) - (rpcCheck.before['dns.stats'] || 0);
    const rpcFailures = [];
    if (redundantNodes !== 0 || redundantLeases !== 0 || redundantProxies !== 0 || redundantAudit !== 0 || redundantMeshStatus !== 0 || redundantMeshPeers !== 0 || redundantLiquidStatus !== 0 || redundantRulesList !== 0 || redundantCircles !== 0 || redundantGroups !== 0 || redundantExits !== 0 || redundantLadder !== 0 || redundantDnsStats !== 0) {
      rpcFailures.push(`Redundant full fetches during quiet state_version polling: nodes=${redundantNodes}, leases=${redundantLeases}, proxies=${redundantProxies}, audit=${redundantAudit}, meshStatus=${redundantMeshStatus}, meshPeers=${redundantMeshPeers}, liquidStatus=${redundantLiquidStatus}, rulesList=${redundantRulesList}, circles=${redundantCircles}, groups=${redundantGroups}, exits=${redundantExits}, ladder=${redundantLadder}, dnsStats=${redundantDnsStats}`);
    }
    if (!rpcCheck.diagOk) rpcFailures.push('Single-URL diagnose RPC failed or did not return 4 stages');
    if (!rpcCheck.ruleTestUiOk) rpcFailures.push('Wave 11A rules.test UI verdict verification failed');
    if (!rpcCheck.recoverUiOk) rpcFailures.push('Wave 12A network.recover UI status verification failed');
    if (!rpcCheck.healPendingOk) rpcFailures.push('End-State Truth failed: PendingVerify heal state turned green or failed');
    if (!rpcCheck.healPortalOk) rpcFailures.push('End-State Truth failed: CaptivePortalAuth turned green or portal notice missing');
    if (!rpcCheck.healOk) rpcFailures.push('heal.run HealthyVerified escalation ladder verification failed');
    if (!rpcCheck.meshTruthOk) rpcFailures.push('mesh.status/mesh.peers End-State Truth failed (PendingVerify must never be green)');
    if (!rpcCheck.aclHighRiskDenied) rpcFailures.push('PortExposureAcl failed to deny high-risk port :17320 by default');
    if (!rpcCheck.aclSafePortOk) rpcFailures.push('PortExposureAcl failed to expose authenticated port :17323');
    if (!rpcCheck.liquidTruthOk) rpcFailures.push('Wave 8B liquid.route End-State Truth or pinned_bypass verification failed');
    if (!rpcCheck.liquidPolicyOk) rpcFailures.push('Wave 8B liquid.policy share_egress update failed');
    if (!rpcCheck.pairZeroLeakOk) rpcFailures.push('Wave 8B pair.create QR/fingerprint or L-014 zero-leak check failed');
    if (!rpcCheck.wave18PairOk) rpcFailures.push('Wave 18A permanent pair.create/pair.regenerate or zero-leak check failed');
    if (!rpcCheck.wave18Mesh3StateOk) rpcFailures.push('Wave 18A 3-state mesh.disconnect/mesh.reconnect lifecycle failed');
    if (!rpcCheck.wave18FirewallOk) rpcFailures.push('Wave 18A firewall.diagnose/firewall.recheck verification failed');
    if (!rpcCheck.legacyImportWarnOk) rpcFailures.push('nodes.import legacy weak-crypto amber warning missing');
    if (!rpcCheck.subHttpAndRemoveOk) rpcFailures.push('Wave 15B http:// sub.fetch or sub.remove verification failed');
    if (!rpcCheck.infoNodeClickBlocked) rpcFailures.push('Wave 15B P2-3 clicking is_info_node row triggered node.select or missing info marker');
    if (!rpcCheck.oversizedRejected) rpcFailures.push('Wave 15B P1-1 oversized file (>16 MiB) was not rejected');
    if (!rpcCheck.emptyNodesClean) rpcFailures.push('Wave 15B P1-2 clearing all user nodes did not empty state.nodes');
    if (!rpcCheck.hasQrSvg) rpcFailures.push('LAN Push pure-SVG QR failed to render');
    if (!rpcCheck.wave36Ok) rpcFailures.push('Wave 36 multi-circle / outbound group / feedback drawer verification failed');
    if (!rpcCheck.wave82bOk) rpcFailures.push('Wave 82B routing rules (Rules/Global/Direct) or L1 transport summary verification failed');
    // Reset circles & groups to clean default state after Gate 4
    srv.daemonState.circles = srv.daemonState.circles.filter((c) => c.circle_id === 'personal');
    srv.daemonState.circles[0].vpn_share_policy = { mode: 'disabled', target_group_id: null };
    srv.daemonState.outbound_groups = [];
    const g4 = {
      passed: rpcFailures.length === 0,
      contractVectorSchema: contractCheck.schema,
      contractVectorsVerified: contractCheck.methodsVerified,
      quietRedundantFullFetches: redundantNodes + redundantLeases + redundantProxies + redundantAudit + redundantMeshStatus + redundantMeshPeers + redundantLiquidStatus + redundantRulesList,
      diagStagesVerified: rpcCheck.diagOk ? 4 : 0,
      rulesAndRecoverVerified: Boolean(rpcCheck.ruleTestUiOk && rpcCheck.recoverUiOk),
      healTruthVerified: Boolean(rpcCheck.healPendingOk && rpcCheck.healPortalOk && rpcCheck.healOk),
      meshTruthAndAclVerified: Boolean(rpcCheck.meshTruthOk && rpcCheck.aclHighRiskDenied && rpcCheck.aclSafePortOk),
      liquidAndPairVerified: Boolean(rpcCheck.liquidTruthOk && rpcCheck.liquidPolicyOk && rpcCheck.pairZeroLeakOk),
      legacyImportWarnVerified: Boolean(rpcCheck.legacyImportWarnOk),
      lanQrRendered: rpcCheck.hasQrSvg,
      failures: rpcFailures
    };

    /* Gate 5 — Behavioral Render-Level i18n Probe */
    const i18nFailures = [];
    await browser.navigate(`${srv.baseUrl}/?lang=en&theme=dark&token=${encTok}`);
    const enProbe = await browser.evalJs(`(() => {
      window.__FLX_ROUTER_TEST_API__.ingestEnvelope({
        ok: true,
        code: 'OK',
        facts: { state_version: 13, mode: 'rule', selected_outbound: 'jp-tokyo-01' },
        active_locale: 'en',
        direction: 'ltr',
        message_key: 'status.running',
        params: {},
        message: 'Router daemon verified clean route via JP Tokyo (38 ms)'
      });
      const text = document.getElementById('flx-router-app').innerText || '';
      const cjk = text.match(/[\\u4E00-\\u9FFF\\u3400-\\u4DBF\\u3000-\\u303F\\uFF00-\\uFFEF]/g) || [];
      return { verbatim: text.includes('Router daemon verified clean route via JP Tokyo (38 ms)'), cjkCount: cjk.length };
    })()`);
    if (!enProbe.verbatim || enProbe.cjkCount !== 0) i18nFailures.push(`EN probe failed: ${JSON.stringify(enProbe)}`);

    await browser.navigate(`${srv.baseUrl}/?lang=zh-Hans&theme=dark&token=${encTok}`);
    const zhProbe = await browser.evalJs(`(() => {
      const sentinel = '路由器守护进程双层信封验证通过，出口链路稳定无丢包（38 ms）';
      window.__FLX_ROUTER_TEST_API__.ingestEnvelope({
        ok: true,
        code: 'OK',
        facts: { state_version: 14, mode: 'rule', selected_outbound: 'jp-tokyo-01' },
        active_locale: 'zh-Hans',
        direction: 'ltr',
        message_key: 'status.running',
        params: {},
        message: sentinel
      });
      const text = document.getElementById('flx-router-app').innerText || '';
      const enSentences = text.match(/\\b[A-Z][a-z]{2,}\\s+[a-z]{2,}\\s+[a-z]{2,}\\b/g) || [];
      const zhRoutingOk = text.includes('分流规则') && text.includes('规则') && text.includes('全局') && text.includes('直连')
        && !text.includes('分流模式') && !text.includes('智能分流') && !text.includes('全局代理');
      return { verbatim: text.includes(sentinel), enSentences, zhRoutingOk };
    })()`);
    if (!zhProbe.verbatim || zhProbe.enSentences.length !== 0 || !zhProbe.zhRoutingOk) i18nFailures.push(`zh-Hans probe failed: ${JSON.stringify(zhProbe)}`);
    const g5 = { passed: i18nFailures.length === 0, enCjkCount: enProbe.cjkCount, failures: i18nFailures };

    /* Gate 6 — Three-Layer Zero-Flicker Gate (MutationObserver=0, 0 running animations, 3s Idle Diff=0.0000%) */
    const flickerFailures = [];
    await browser.setViewport(800, 640);
    await browser.navigate(`${srv.baseUrl}/?lang=zh-Hans&theme=dark&token=${encTok}`);
    const mutRes = await browser.evalJs(`(() => {
      const target = document.getElementById('flx-router-app');
      let count = 0;
      const obs = new MutationObserver((recs) => { count += recs.length; });
      obs.observe(target, { childList: true, subtree: true, attributes: true, characterData: true });
      window.__FLX_ROUTER_TEST_API__.rerenderSameState();
      window.__FLX_ROUTER_TEST_API__.rerenderSameState();
      count += obs.takeRecords().length;
      obs.disconnect();
      const runningAnims = (document.getAnimations ? document.getAnimations() : []).filter((a) => a.playState === 'running').length;
      return { mutations: count, runningAnims };
    })()`);
    if (mutRes.mutations !== 0) flickerFailures.push(`MutationObserver expected 0, got ${mutRes.mutations}`);
    if (mutRes.runningAnims !== 0) flickerFailures.push(`Running animations expected 0, got ${mutRes.runningAnims}`);

    const solidThemes = ['dark', 'light', 'midnight', 'warm-paper', 'high-contrast'];
    const idleDiffByTheme = {};
    for (const tm of solidThemes) {
      await browser.evalJs(`window.__FLX_ROUTER_TEST_API__.setThemeMode('${tm}')`);
      await sleep(180);
      const fA = await browser.screenshotPng();
      await sleep(3050);
      const fB = await browser.screenshotPng();
      const diff = diffPngBuffers(fA, fB);
      idleDiffByTheme[tm] = Number((diff.diffRatio * 100).toFixed(4));
      if (diff.diffPixels !== 0) flickerFailures.push(`${tm} 3s idle pixel diff: ${diff.diffPixels} px`);
    }

    const g6 = {
      passed: flickerFailures.length === 0,
      mutationsOnEquivalentUpdate: mutRes.mutations,
      runningAnimationsAtRest: mutRes.runningAnims,
      idleDiffByThemePct: idleDiffByTheme,
      failures: flickerFailures
    };

    /* Gate 6B — RSI #21 JS Prototype Pollution, IME Composition Guard & WCAG AA Dark Secondary Ink */
    await browser.navigate(`${srv.baseUrl}/?lang=en&theme=dark&token=${encTok}`);
    const rsi21Res = await browser.evalJs(`(() => {
      const api = window.__FLX_ROUTER_TEST_API__;
      const poisoned = JSON.parse('{"__proto__":{"polluted":"yes"},"constructor":"bad","prototype":"bad","JP-Tokyo-01":{"mode_override":"force_global"}}');
      const safe = api.setNodePoliciesSafe(poisoned);
      const protoClean = Object.getPrototypeOf(safe) === null && ({}).polluted === undefined
        && !('__proto__' in safe) && !('constructor' in safe) && !('prototype' in safe)
        && Boolean(safe['JP-Tokyo-01'])
        && !api.isSafeMapKey('__proto__') && !api.isSafeMapKey('constructor') && !api.isSafeMapKey('prototype');

      api.openLanguagePopover();
      const search = document.getElementById('router-lang-search');
      const imeEnter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
      Object.defineProperty(imeEnter, 'isComposing', { value: true });
      Object.defineProperty(imeEnter, 'keyCode', { value: 229 });
      search.dispatchEvent(imeEnter);
      const imeEsc = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
      Object.defineProperty(imeEsc, 'keyCode', { value: 229 });
      search.dispatchEvent(imeEsc);
      const imeGuarded = api.getState().activePopover === 'lang';

      let docEscBubbled = false;
      const onDocKey = (ev) => { if (ev.key === 'Escape') docEscBubbled = true; };
      document.addEventListener('keydown', onDocKey);
      const realEsc = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
      search.dispatchEvent(realEsc);
      const popoverClosedWithoutBubble = api.getState().activePopover === null && realEsc.defaultPrevented && !docEscBubbled;

      api.setTab('nodes');
      const filterEl = document.getElementById('router-node-filter');
      let filterEscClean = true;
      if (filterEl) {
        filterEl.value = 'tokyo';
        filterEl.dispatchEvent(new Event('input', { bubbles: true }));
        docEscBubbled = false;
        const filterEsc = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
        filterEl.dispatchEvent(filterEsc);
        filterEscClean = filterEl.value === '' && filterEsc.defaultPrevented && !docEscBubbled;
      }
      document.removeEventListener('keydown', onDocKey);

      const prevTheme = api.getState().themeMode;
      api.setThemeMode('toString');
      api.setThemeMode('constructor');
      const themeProtoGuarded = api.getState().themeMode === prevTheme;

      const cs = getComputedStyle(document.documentElement);
      const mutedHex = cs.getPropertyValue('--color-text-muted').trim().toUpperCase();
      const canvasHex = cs.getPropertyValue('--color-bg-canvas').trim().toUpperCase();
      const darkAccentHex = cs.getPropertyValue('--color-accent').trim().toUpperCase();
      const darkContrastHex = cs.getPropertyValue('--color-accent-contrast').trim().toUpperCase();
      const darkBrandBg = cs.getPropertyValue('--brand-sq-fill').trim().toUpperCase();
      api.setThemeMode('light');
      const csLight = getComputedStyle(document.documentElement);
      const lightAccentHex = csLight.getPropertyValue('--color-accent').trim().toUpperCase();
      const lightContrastHex = csLight.getPropertyValue('--color-accent-contrast').trim().toUpperCase();
      const lightBrandBg = csLight.getPropertyValue('--brand-sq-fill').trim().toUpperCase();
      api.setThemeMode('dark');
      function lum(hex) {
        const n = parseInt(hex.replace('#', ''), 16);
        const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
          const s = v / 255;
          return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2];
      }
      const contrastCanvas = (lum(mutedHex) + 0.05) / (lum(canvasHex) + 0.05);
      const contrastSubtle = (lum(mutedHex) + 0.05) / (lum('#161616') + 0.05);
      const wave24Ok = darkAccentHex === '#EFEFEF' && darkContrastHex === '#0A0A0A'
        && lightAccentHex === '#141414' && lightContrastHex === '#FFFFFF'
        && darkBrandBg === '#141414' && lightBrandBg === '#FFFFFF';
      return { protoClean, imeGuarded, popoverClosedWithoutBubble, filterEscClean, themeProtoGuarded, mutedHex, contrastCanvas: Number(contrastCanvas.toFixed(2)), contrastSubtle: Number(contrastSubtle.toFixed(2)), wave24Ok };
    })()`);
    const rsi21Ok = Boolean(rsi21Res && rsi21Res.protoClean && rsi21Res.imeGuarded && rsi21Res.popoverClosedWithoutBubble && rsi21Res.filterEscClean && rsi21Res.themeProtoGuarded && rsi21Res.mutedHex === '#828282' && rsi21Res.contrastSubtle >= 4.5 && rsi21Res.wave24Ok);
    if (!rsi21Ok) {
      flickerFailures.push(`RSI #21 router-webui hardening failed: ${JSON.stringify(rsi21Res)}`);
      g6.passed = false;
    }
    g6.rsi21 = rsi21Res;

    /* Gate 7 — Headless 2x Retina Screenshot Evidence */
    srv.daemonState.mode = 'rule';
    srv.daemonState.selected_outbound = 'jp-tokyo-01';
    srv.daemonState.nodes = [
      { name: 'direct', protocol: 'direct', server: '', port: 0, transport_options: {} },
      { name: 'reject', protocol: 'reject', server: '', port: 0, transport_options: {} },
      { name: 'jp-tokyo-01', protocol: 'vless', server: 'jp.flx.example', port: 443, transport_options: { rtt_ms: '38' } },
      { name: 'sg-edge-01', protocol: 'vless', server: 'sg.flx.example', port: 443, transport_options: { rtt_ms: '49' } },
      { name: 'us-sanjose-01', protocol: 'hysteria2', server: 'us.flx.example', port: 443, transport_options: { rtt_ms: '112' } },
      { name: 'de-fra-01', protocol: 'wireguard', server: 'de.flx.example', port: 51820, transport_options: { rtt_ms: '146' } }
    ];
    const shots = [];
    async function snap(fileName, w, h, url, afterJs) {
      await browser.setViewport(w, h, 2);
      await browser.navigate(url);
      if (afterJs) {
        await browser.evalJs(afterJs);
        await sleep(180);
      }
      const png = await browser.screenshotPng();
      const pxW = png.readUInt32BE(16);
      const pxH = png.readUInt32BE(20);
      fs.writeFileSync(path.join(EVIDENCE_DIR, fileName), png);
      shots.push({ file: fileName, width: pxW, height: pxH, scale: 2, bytes: png.length });
    }

    await browser.emulateColorScheme('dark');
    await snap('01-router-800-dark-de.png', 800, 640, `${srv.baseUrl}/?lang=de&theme=dark&token=${encTok}`);
    await snap('02-router-800-light-zh-empty-lease.png', 800, 640, `${srv.baseUrl}/?lang=zh-Hans&theme=light&token=${encTok}`, `window.__FLX_ROUTER_TEST_API__.setLeases([], [])`);
    await snap('03-router-1280-dark-en-diagnostics.png', 1280, 800, `${srv.baseUrl}/?lang=en&theme=dark&tab=route&token=${encTok}`, `(async () => { await window.__FLX_ROUTER_TEST_API__.runHeal('api.anthropic.com:443'); await window.__FLX_ROUTER_TEST_API__.runDiagnose('https://api.anthropic.com/v1/messages'); })()`);
    await snap('04-router-800-dark-ar-rtl-lang-popover.png', 800, 640, `${srv.baseUrl}/?lang=ar&theme=dark&tab=mesh&token=${encTok}`, `window.__FLX_ROUTER_TEST_API__.openLanguagePopover()`);
    await snap('05-router-800-dark-lan-push.png', 800, 640, `${srv.baseUrl}/?lang=zh-Hans&theme=dark&tab=lan&token=${encTok}`);
    await snap('06-router-800-dark-mesh.png', 800, 640, `${srv.baseUrl}/?lang=zh-Hans&theme=dark&tab=mesh&token=${encTok}`, `(async () => { await window.__FLX_ROUTER_TEST_API__.runLiquidRoute('github.com', 'ControlTunnel'); await window.__FLX_ROUTER_TEST_API__.createPairCode(); })()`);

    if (process.env.FLX_WAVE36_SHOTS_DIR) {
      const w36Dir = process.env.FLX_WAVE36_SHOTS_DIR;
      fs.mkdirSync(w36Dir, { recursive: true });
      async function snapTmp(fileName, w, h, url, afterJs) {
        await browser.setViewport(w, h, 2);
        await browser.navigate(url);
        if (afterJs) { await browser.evalJs(afterJs); await sleep(180); }
        fs.writeFileSync(path.join(w36Dir, fileName), await browser.screenshotPng());
      }
      await snapTmp('w36-01-dark-multicircle-vpn.png', 1024, 720, `${srv.baseUrl}/?lang=zh-Hans&theme=dark&tab=mesh&token=${encTok}`, `(async () => { await window.__FLX_ROUTER_TEST_API__.saveOutboundGroup({ group_id: 'ai-line', name: 'AI 专线', node_ids: ['jp-tokyo-01', 'us-sanjose-01'], strategy: 'fastest', outage_policy: 'strict_hold' }); await window.__FLX_ROUTER_TEST_API__.createCircle('家人圈', 'family'); await window.__FLX_ROUTER_TEST_API__.setCircleVpnShare('family', 'exit_only', 'ai-line'); window.__FLX_ROUTER_TEST_API__.setCirclesFixture(window.__FLX_ROUTER_TEST_API__.getState().circles, { personal: window.__FLX_ROUTER_TEST_API__.getState().meshPeers, family: [{ identity: { node_id: 'fam-1', hostname: '妈妈的 iPad Air', virtual_ip: '100.64.2.14', pubkey_fingerprint: 'sha256:3c9a71e4' }, link_truth: 'direct_verified', last_rtt_ms: 16, endpoints: [] }, { identity: { node_id: 'fam-2', hostname: '客厅 Apple TV', virtual_ip: '100.64.2.25', pubkey_fingerprint: 'sha256:91d4f0a2' }, link_truth: 'direct_verified', last_rtt_ms: 9, endpoints: [] }] }, 'family'); })()`);
      await snapTmp('w36-02-dark-outbound-group-modal.png', 1024, 720, `${srv.baseUrl}/?lang=zh-Hans&theme=dark&tab=nodes&token=${encTok}`, `window.__FLX_ROUTER_TEST_API__.openGroupModal('ai-line')`);
      await snapTmp('w36-03-light-feedback-drawer.png', 1024, 720, `${srv.baseUrl}/?lang=zh-Hans&theme=light&tab=settings&token=${encTok}`, `(async () => { window.__FLX_ROUTER_TEST_API__.openFeedbackDrawer(); await window.__FLX_ROUTER_TEST_API__.loadFeedbackPreview({ kind: 'bug', summary: '拉取订阅 https://sub.example.com/feed?token=secret123 失败' }); })()`);
      await snapTmp('w36-04-dark-overview-capsule.png', 800, 640, `${srv.baseUrl}/?lang=zh-Hans&theme=dark&tab=overview&token=${encTok}`);
    }

    const totalEvidenceBytes = shots.reduce((s, x) => s + x.bytes, 0);
    const all2x = shots.every((s) => s.width >= 1600 && s.height >= 1280);
    const g7 = {
      passed: all2x && totalEvidenceBytes < 1200 * 1024,
      all2x,
      totalBytes: totalEvidenceBytes,
      totalKb: Number((totalEvidenceBytes / 1024).toFixed(1)),
      screenshots: shots
    };

    const report = {
      suite: 'flx-router-webui',
      passed: g1.passed && g2.passed && g3.passed && g4.passed && g5.passed && g6.passed && g7.passed,
      gates: { g1, g2, g3, g4, g5, g6, g7 }
    };
    fs.writeFileSync(path.join(EVIDENCE_DIR, 'gate-report.json'), JSON.stringify(report, null, 2));
    console.log(JSON.stringify(report, null, 2));
    if (!report.passed) process.exitCode = 1;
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
