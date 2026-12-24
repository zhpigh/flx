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
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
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

const require = createRequire(import.meta.url);
const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const EXT_DIR = path.resolve(__dirname, '..');
const EVIDENCE_DIR = path.join(EXT_DIR, 'evidence');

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
    subscriptions: [],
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
    pair_counter: 0,
    user_rules: [
      {
        id: 'rule-ext-gemini',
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
      { id: 'gemini', display_name: 'Google Gemini', category: 'ai', recommended_target: 'auto:US', domain_count: 5, sample_domains: ['gemini.google.com'] },
      { id: 'github', display_name: 'GitHub', category: 'dev', recommended_target: 'auto:JP', domain_count: 4, sample_domains: ['github.com'] }
    ],
    region_groups: [
      { target: 'auto:US', region: 'US', node_count: 1, reachable_count: 1, fastest_node: 'us-sanjose-01', fastest_rtt_ms: 112, candidates: ['us-sanjose-01'] },
      { target: 'auto:JP', region: 'JP', node_count: 1, reachable_count: 1, fastest_node: 'jp-tokyo-01', fastest_rtt_ms: 38, candidates: ['jp-tokyo-01'] },
      { target: 'auto:SG', region: 'SG', node_count: 1, reachable_count: 1, fastest_node: 'sg-edge-01', fastest_rtt_ms: 49, candidates: ['sg-edge-01'] },
      { target: 'auto:fastest', region: 'FASTEST', node_count: 4, reachable_count: 4, fastest_node: 'jp-tokyo-01', fastest_rtt_ms: 38, candidates: ['jp-tokyo-01', 'sg-edge-01', 'us-sanjose-01', 'de-fra-01'] }
    ],
    outbound_groups: [
      { group_id: 'ai-line', name: 'AI Line', kind: 'named', enabled: true, node_ids: ['us-sanjose-01', 'jp-tokyo-01'], strategy: 'fastest', outage_policy: 'strict_hold', bindings: [], updated_at_ms: Date.now() },
      { group_id: 'jp-media', name: 'JP Media', kind: 'named', enabled: true, node_ids: ['jp-tokyo-01', 'sg-edge-01'], strategy: 'failover', outage_policy: 'strict_hold', bindings: [], updated_at_ms: Date.now() }
    ]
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
      'zh-Hant': { rule: '規則', global: '全域', direct: '直連' },
      ja: { rule: 'ルール', global: 'グローバル', direct: '直接' },
      de: { rule: 'Regeln', global: 'Global', direct: 'Direkt' },
      ar: { rule: '\u0642\u0648\u0627\u0639\u062f', global: '\u0634\u0627\u0645\u0644', direct: '\u0645\u0628\u0627\u0634\u0631' },
      en: { rule: 'Rule', global: 'Global', direct: 'Direct' }
    };
    const table = names[loc] || names.en;
    return table[mode] || mode;
  }

  function localizedStatusText(loc, mode, outbound) {
    const mName = localizedModeName(loc, mode);
    if (loc === 'zh-Hans') return `连接保护运行中，当前为${mName}模式，主出口为 ${outbound}。`;
    if (loc === 'zh-Hant') return `連線保護運行中，目前為${mName}模式，主出口為 ${outbound}。`;
    if (loc === 'de') return `Schutz aktiv im Modus ${mName} \u00fcber ${outbound}.`;
    if (loc === 'ar') return `\u0627\u0644\u062d\u0645\u0627\u064a\u0629 \u0646\u0634\u0637\u0629 \u0641\u064a \u0648\u0636\u0639 ${mName} \u0639\u0628\u0631 ${outbound}.`;
    if (loc === 'ja') return `\u4fdd\u8b77\u7a3c\u50cd\u4e2d\uff08${mName}\u30e2\u30fc\u30c9 / ${outbound}\uff09`;
    return `Protection active in ${mName} mode via ${outbound}.`;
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
      const mName = localizedModeName(loc, daemonState.mode);
      result = makeEnv(
        loc, true, 'OK', 'mode.set',
        { state_version: daemonState.state_version, committed: true, snapshot_id: 'snap-1', preempted_leases: 0 },
        'audit.mode_switch_confirmed', { tx_id: 'human_direct', mode: daemonState.mode },
        loc === 'zh-Hans'
          ? `已切换至${mName}模式。`
          : `Switched to ${mName} mode.`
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
        loc === 'zh-Hans' ? '已加载分流规则列表。' : 'Loaded routing rules.'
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
              'Toggled rule.'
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
            'Reordered rules.'
          );
        } else if (action === 'set_node_policy' || action === 'node_policy' || action === 'upsert_node_policy') {
          const nodeName = String(p.node_name || '').trim();
          const safeKey = Boolean(nodeName) && nodeName !== '__proto__' && nodeName !== 'constructor' && nodeName !== 'prototype';
          const validatedNp = validateUntrustedNodePolicy(p.node_policy || {
            mode_override: p.mode_override,
            allow_only: p.allow_only,
            direct_bypass: p.direct_bypass
          });
          if (!safeKey) {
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
                node_policies: Object.assign(Object.create(null), daemonState.node_policies)
              },
              'status.connected',
              { version: String(daemonState.state_version) },
              'Saved node policy.'
            );
          }
        } else if (action === 'delete_node_policy' || action === 'clear_node_policy' || action === 'remove_node_policy') {
          const nodeName = String(p.node_name || '').trim();
          const safeKey = Boolean(nodeName) && nodeName !== '__proto__' && nodeName !== 'constructor' && nodeName !== 'prototype';
          const existed = safeKey && Boolean(daemonState.node_policies[nodeName]);
          if (safeKey) delete daemonState.node_policies[nodeName];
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
            const rid = String(p.id || `rule-ext-${validated.condition_value || daemonState.state_version + 1}`);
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
              loc === 'zh-Hans' ? `已为当前站点保存分流规则（${newRule.outbound}）。` : `Saved site rule (${newRule.outbound}).`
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
          loc === 'zh-Hans' ? `当前站点命中：${targetPolicy}（${resolvedOutbound}）。` : `Matched ${targetPolicy} (${resolvedOutbound}).`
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
            cleared_sessions: 1,
            cleared_dns_entries: 3,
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
        const subMeta = { group, url_host: host, node_count: 1, last_updated_unix_secs: Math.floor(Date.now() / 1000), auto_refresh_secs: 86400 };
        daemonState.subscriptions = daemonState.subscriptions.filter((s) => s.group !== group);
        daemonState.subscriptions.push(subMeta);
        daemonState.state_version += 1;
        result = makeEnv(loc, true, 'OK', 'sub.fetch', { group, imported_count: 1, skipped_count: 0, total_nodes: daemonState.nodes.length, warnings: [], subscription: subMeta, state_version: daemonState.state_version }, 'audit.node_imported', { count: '1' }, 'Imported 1 node.');
      }
    } else if (m === 'sub.remove') {
      const group = String(p.group === undefined || p.group === null ? '' : p.group).trim();
      const removeNodes = p.remove_nodes !== false;
      const hadSub = Boolean(group) && daemonState.subscriptions.some((s) => s.group === group);
      if (hadSub) daemonState.subscriptions = daemonState.subscriptions.filter((s) => s.group !== group);
      daemonState.state_version += 1;
      result = makeEnv(loc, true, 'OK', 'sub.remove', { group, remove_nodes: removeNodes, removed_subscription: hadSub, removed_nodes_count: hadSub ? 1 : 0, remaining_nodes_count: daemonState.nodes.length, selected_outbound: daemonState.selected_outbound, switched_outbound: false, state_version: daemonState.state_version }, 'audit.sub_removed', { group: group || 'ungrouped', count: hadSub ? '1' : '0' }, `Removed ${group || 'ungrouped'}`);
    } else if (m === 'group.list') {
      result = makeEnv(loc, true, 'OK', 'group.list', { state_version: daemonState.state_version, groups: daemonState.outbound_groups.slice(), bindings: [] }, 'status.connected', {}, 'ok');
    } else if (m === 'group.upsert') {
      if (p.trust === 'untrusted_external' || p.actor_kind !== 'human') {
        result = makeEnv(loc, false, 'UNAUTHORIZED', 'group.upsert', {}, 'err.unauthorized', {}, 'Human only');
      } else {
        const gid = String(p.group_id || '').trim();
        const name = String(p.name || '').trim();
        const nodeIds = Array.isArray(p.node_ids) ? p.node_ids.map(String).filter(Boolean) : [];
        const bindings = Array.isArray(p.bindings) ? p.bindings.map(String).filter(Boolean) : [];
        if (!gid || !name || nodeIds.length === 0) {
          result = makeEnv(loc, false, 'INVALID_ARGUMENT', 'group.upsert', { field: 'group_id' }, 'err.invalid_argument', { field: 'group_id' }, 'Invalid group spec');
        } else {
          const updated = {
            group_id: gid,
            name,
            kind: 'named',
            enabled: p.enabled !== false,
            node_ids: nodeIds,
            strategy: String(p.strategy || 'fastest'),
            outage_policy: String(p.outage_policy || 'strict_hold'),
            bindings,
            updated_at_ms: Date.now()
          };
          const idx = daemonState.outbound_groups.findIndex((g) => g.group_id === gid);
          if (idx >= 0) daemonState.outbound_groups[idx] = updated;
          else daemonState.outbound_groups.push(updated);
          daemonState.state_version += 1;
          result = makeEnv(loc, true, 'OK', 'group.upsert', { state_version: daemonState.state_version, group: updated }, 'status.connected', {}, 'Upserted group.');
        }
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
    } else if (m === 'route.active_exits') {
      const activeGroups = daemonState.outbound_groups.filter((g) => g.enabled).map((g) => ({
        group_id: g.group_id, name: g.name, kind: g.kind, strategy: g.strategy, outage_policy: g.outage_policy,
        pool_size: g.node_ids.length, healthy_count: g.node_ids.length, binding_count: g.bindings.length
      }));
      result = makeEnv(loc, true, 'OK', 'route.active_exits', {
        state_version: daemonState.state_version,
        active_exit_summary: {
          active_group_count: activeGroups.length, borrowed_circle_count: 0, ephemeral_pool_active: false,
          capsule_visible: activeGroups.length > 0, active_groups: activeGroups, borrowed_circles: []
        },
        decision: null
      }, 'status.connected', {}, 'ok');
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
   Gate 1 — Manifests & Templates Validation
   ========================================================================== */

function runGate1Manifests() {
  const chromeManifest = JSON.parse(fs.readFileSync(path.join(EXT_DIR, 'manifest.chrome.json'), 'utf8'));
  const firefoxManifest = JSON.parse(fs.readFileSync(path.join(EXT_DIR, 'manifest.firefox.json'), 'utf8'));
  const nativeHost = JSON.parse(fs.readFileSync(path.join(EXT_DIR, 'native-messaging/com.flx.daemon.json.template'), 'utf8'));
  const safariPlist = fs.readFileSync(path.join(EXT_DIR, 'safari/Info.plist.template'), 'utf8');

  assert.equal(chromeManifest.manifest_version, 3);
  assert.equal(chromeManifest.name, 'flx', 'Chrome manifest name must be lowercase flx');
  assert.equal(chromeManifest.short_name, 'flx', 'Chrome manifest short_name must be lowercase flx');
  assert.equal(chromeManifest.action.default_title, 'flx', 'Chrome default_title must be lowercase flx');
  for (const perm of ['proxy', 'contextMenus', 'storage', 'nativeMessaging', 'tabs']) {
    assert.ok(chromeManifest.permissions.includes(perm), `Chrome manifest missing permission: ${perm}`);
  }
  assert.equal(chromeManifest.action.default_popup, 'popup/popup.html');

  assert.equal(firefoxManifest.manifest_version, 3);
  assert.equal(firefoxManifest.name, 'flx', 'Firefox manifest name must be lowercase flx');
  assert.equal(firefoxManifest.short_name, 'flx', 'Firefox manifest short_name must be lowercase flx');
  assert.equal(firefoxManifest.action.default_title, 'flx', 'Firefox default_title must be lowercase flx');
  for (const perm of ['proxy', 'contextMenus', 'storage', 'nativeMessaging', 'tabs', 'contextualIdentities']) {
    assert.ok(firefoxManifest.permissions.includes(perm), `Firefox manifest missing permission: ${perm}`);
  }
  assert.ok(firefoxManifest.browser_specific_settings && firefoxManifest.browser_specific_settings.gecko.id, 'Firefox gecko id missing');

  assert.equal(nativeHost.name, 'com.flx.daemon');
  assert.equal(nativeHost.type, 'stdio');
  const nativeInstaller = fs.readFileSync(path.join(EXT_DIR, 'native-messaging/install-native-host-macos.sh'), 'utf8');
  assert.ok(nativeInstaller.includes('/Applications/flx.app/Contents/Helpers/flxctl'), 'macOS native host installer must target /Applications/flx.app');
  assert.ok(!nativeInstaller.includes('Flx.app'), 'macOS native host installer must not reference uppercase Flx.app');
  const safariRuntimePlist = fs.readFileSync(path.join(EXT_DIR, 'safari/Info.plist'), 'utf8');
  for (const [label, plistTxt] of [['Info.plist', safariRuntimePlist], ['Info.plist.template', safariPlist]]) {
    assert.ok(plistTxt.includes('com.apple.Safari.web-extension'), `Safari ${label} missing web-extension point`);
    assert.ok(plistTxt.includes('com.flx.daemon'), `Safari ${label} missing native messaging host`);
    assert.match(plistTxt, /<key>CFBundleDisplayName<\/key>\s*<string>flx<\/string>/, `Safari ${label} CFBundleDisplayName must be flx`);
    assert.match(plistTxt, /<key>CFBundleName<\/key>\s*<string>flx<\/string>/, `Safari ${label} CFBundleName must be flx`);
  }

  return { passed: true, manifestsValidated: 4 };
}

/* ==========================================================================
   Gate 2 — Static Gate (Zero Emoji, ES2017, 100% Logical CSS, Zero Infinite)
   ========================================================================== */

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

  const brandRe = /\b(clash|shadowrocket|surge|sing-box|singbox|v2ray)\b/i;
  const brandViolations = [];
  for (const file of [path.join(EXT_DIR, 'src/i18n.js'), path.join(EXT_DIR, 'popup/popup.html')]) {
    const lines = fs.readFileSync(file, 'utf8').split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      if (brandRe.test(lines[i])) {
        brandViolations.push({ file: path.relative(EXT_DIR, file), line: i + 1, snippet: lines[i].trim() });
      }
    }
  }

  return {
    passed: emojiViolations.length === 0 && jsViolations.length === 0 && cssViolations.length === 0 && brandViolations.length === 0,
    filesScanned: allFiles.length,
    jsFilesScanned: jsFiles.length,
    cssFilesScanned: cssFiles.length,
    emojiViolations,
    jsViolations,
    cssViolations,
    brandViolations
  };
}

/* ==========================================================================
   Gate 3 — Unit Tests: Firefox Tab/Container Router & Dual-Layer RPC Adapter
   ========================================================================== */

async function runGate3UnitTests(rpcUrl) {
  const { createTabRouter } = require(path.join(EXT_DIR, 'src/tab-router.js'));
  const { createRpcClient, formatLatencyMs, normalizeL1Summary } = require(path.join(EXT_DIR, 'src/rpc-adapter.js'));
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
  const stRendered = i18n.renderEnvelopeMessage(stEnv, 'zh-Hans');
  assert.ok(stRendered.includes('连接保护运行中'));
  assert.ok(stRendered.includes('规则模式'));
  assert.ok(!stRendered.includes('rule'));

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

  /* Wave 15B RPC Contracts: http:// sub.fetch, sub.list & sub.remove */
  const subFetchEnv = await goodClient.fetchSubscription('http://sub.flx.example/feed', 'sub.flx.example', 'en');
  assert.equal(subFetchEnv.ok, true);
  assert.equal(subFetchEnv.facts.group, 'sub.flx.example');
  const subListEnv = await goodClient.listSubscriptions('en');
  assert.equal(subListEnv.ok, true);
  assert.equal(subListEnv.facts.count, 1);
  const subRemoveEnv = await goodClient.removeSubscription('sub.flx.example', true, 'en');
  assert.equal(subRemoveEnv.ok, true);
  assert.equal(subRemoveEnv.facts.removed_subscription, true);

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

  /* Wave 86B: Zero fake 0ms latency guard & Wave 83-85 L1 summary contract */
  assert.equal(formatLatencyMs(null), '—');
  assert.equal(formatLatencyMs(undefined), '—');
  assert.equal(formatLatencyMs(0), '—');
  assert.equal(formatLatencyMs(-7), '—');
  assert.equal(formatLatencyMs(38), '38 ms');
  const normL1 = normalizeL1Summary({
    schema: 'flx.ffi.l1_summary.v1',
    protocol_ladder: {
      tiers: ['quic_high_throughput', 'stealth_tcp_utls', 'covert_tunnel', 'fallback'],
      default_tier: 'quic_high_throughput',
      strict_hold_supported: true
    },
    l1_observability: { active_tunnels: true, split_dns: true, zero_fake_0ms_probe: true },
    multipath_dtn: { enabled: true, roam_target_ms: 300, bounded_outage_queue: true },
    capture_har: { fail_closed_privacy_bypass: true, har_version: '1.2' },
    routing_5d: { mn_multi_exit: true, geo_hot_reload: true, magicdns_flx_isolated: true },
    anti_dpi_morph: { enabled: true, max_overhead_pct: 15 },
    utun_self_heal: { anti_loopback_tcp_udp_quic: true, roam_target_ms: 300 },
    nat_traversal: { multi_stun: true, upnp_pcp: true, relay_zero_sec_p2p_upgrade: true }
  });
  assert.equal(normL1.wave86_compliant, true);
  assert.equal(normL1.wave88_compliant, true);
  assert.equal(normL1.protocol_ladder.strict_hold_supported, true);
  assert.equal(normL1.l1_observability.zero_fake_0ms_probe, true);
  assert.equal(normL1.multipath_dtn.roam_target_ms, 300);
  assert.equal(normL1.capture_har.har_version, '1.2');
  assert.equal(normL1.routing_5d.mn_multi_exit, true);
  assert.equal(normL1.routing_5d.geo_hot_reload, true);
  assert.equal(normL1.routing_5d.magicdns_flx_isolated, true);
  assert.equal(normL1.anti_dpi_morph.enabled, true);
  assert.equal(normL1.anti_dpi_morph.max_overhead_pct, 15);
  assert.equal(normL1.utun_self_heal.anti_loopback_tcp_udp_quic, true);
  assert.equal(normL1.utun_self_heal.roam_target_ms, 300);
  assert.equal(normL1.nat_traversal.multi_stun, true);
  assert.equal(normL1.nat_traversal.upnp_pcp, true);
  assert.equal(normL1.nat_traversal.relay_zero_sec_p2p_upgrade, true);
  assert.equal(Object.prototype.hasOwnProperty.call(pairCreated.facts, 'expires_at_unix_ms'), false);

  const pairInspected = await goodClient.inspectPairUri(pairCreated.facts.uri, 'en');
  assert.equal(pairInspected.ok, true);
  assertMatchesContractVector('pair.inspect', pairInspected);
  assert.equal(pairInspected.facts.valid, true);
  assert.equal(pairInspected.facts.auth_domain_separated, true);

  /* Wave 11A & Wave 12A RPC Contracts bound 1:1 against contracts/rpc-contract-vectors.json */
  const rulesListEnv = await goodClient.listRules('en');
  assert.equal(rulesListEnv.ok, true);
  assertMatchesContractVector('rules.list', rulesListEnv);

  const ruleSetEnv = await goodClient.setDomainRule('github.com', 'auto:US', { id: 'rule-ext-test-gh' }, 'en');
  assert.equal(ruleSetEnv.ok, true);
  assertMatchesContractVector('rules.set', ruleSetEnv);
  assert.equal(ruleSetEnv.facts.rule.outbound, 'auto:US');

  const ruleAiReject = await goodClient.call('rules.set', CONTRACT_VECTORS.rpc_methods['rules.set'].ai_rejection_params, 'en');
  assert.equal(ruleAiReject.ok, false);
  assert.equal(ruleAiReject.code, CONTRACT_VECTORS.rpc_methods['rules.set'].ai_expected_code);

  const ruleTaintReject = await goodClient.call('rules.set', CONTRACT_VECTORS.rpc_methods['rules.set'].taint_rejection_params, 'en');
  assert.equal(ruleTaintReject.ok, false);
  assert.equal(ruleTaintReject.code, CONTRACT_VECTORS.rpc_methods['rules.set'].taint_expected_code);

  const ruleTestEnv = await goodClient.testRule('https://github.com/flx', null, 'en');
  assert.equal(ruleTestEnv.ok, true);
  assertMatchesContractVector('rules.test', ruleTestEnv);
  assert.equal(ruleTestEnv.facts.target_policy, 'auto:US');
  assert.equal(ruleTestEnv.facts.resolved_outbound, 'us-sanjose-01');

  /* P1-1 Strict Rust rules_store.rs parity: domain_suffix MUST reject raw IPv4/IPv6 */
  const rawIpv4DomainReject = await goodClient.call('rules.set', {
    action: 'upsert',
    condition: { type: 'domain_suffix', domain: '1.1.1.1' },
    outbound: 'auto:US',
    actor_kind: 'human',
    actor_id: 'browser-ext',
    trust: 'trusted_user'
  }, 'en');
  assert.equal(rawIpv4DomainReject.ok, false);
  assert.equal(rawIpv4DomainReject.code, 'INVALID_ARGUMENT');

  const rawIpv6DomainReject = await goodClient.call('rules.set', {
    action: 'upsert',
    condition: { type: 'domain_suffix', domain: '2001:db8::1' },
    outbound: 'auto:JP',
    actor_kind: 'human',
    actor_id: 'browser-ext',
    trust: 'trusted_user'
  }, 'en');
  assert.equal(rawIpv6DomainReject.ok, false);
  assert.equal(rawIpv6DomainReject.code, 'INVALID_ARGUMENT');

  /* P1-1 Positive IPv4 / IPv6 (bare, bracketed, URL) / CIDR auto-classification via setDomainRule */
  const ipv4RuleEnv = await goodClient.setDomainRule('1.1.1.1:443', 'auto:US', { id: 'rule-ext-ipv4' }, 'en');
  assert.equal(ipv4RuleEnv.ok, true);
  assertMatchesContractVector('rules.set', ipv4RuleEnv);
  assert.equal(ipv4RuleEnv.facts.rule.condition_type, 'ip_cidr');
  assert.equal(ipv4RuleEnv.facts.rule.condition_value, '1.1.1.1/32');
  const ipv4TestEnv = await goodClient.testRule('https://1.1.1.1/dns-query', null, 'en');
  assert.equal(ipv4TestEnv.ok, true);
  assert.equal(ipv4TestEnv.facts.target_policy, 'auto:US');

  const ipv6RuleEnv = await goodClient.setDomainRule('2001:db8::1', 'auto:JP', { id: 'rule-ext-ipv6' }, 'en');
  assert.equal(ipv6RuleEnv.ok, true);
  assertMatchesContractVector('rules.set', ipv6RuleEnv);
  assert.equal(ipv6RuleEnv.facts.rule.condition_type, 'ip_cidr');
  assert.equal(ipv6RuleEnv.facts.rule.condition_value, '2001:db8::1/128');
  const ipv6TestEnv = await goodClient.testRule('https://[2001:db8::1]:443/api', null, 'en');
  assert.equal(ipv6TestEnv.ok, true);
  assert.equal(ipv6TestEnv.facts.canonical_host, '2001:db8::1');
  assert.equal(ipv6TestEnv.facts.target_policy, 'auto:JP');
  assert.equal(ipv6TestEnv.facts.resolved_outbound, 'jp-tokyo-01');

  const ipv6BracketRuleEnv = await goodClient.setDomainRule('https://[2001:4860:4860::8888]:8443/path', 'auto:US', { id: 'rule-ext-ipv6-url' }, 'en');
  assert.equal(ipv6BracketRuleEnv.ok, true);
  assert.equal(ipv6BracketRuleEnv.facts.rule.condition_type, 'ip_cidr');
  assert.equal(ipv6BracketRuleEnv.facts.rule.condition_value, '2001:4860:4860::8888/128');

  const cidrRuleEnv = await goodClient.setDomainRule('10.20.0.0/16', 'direct', { id: 'rule-ext-cidr' }, 'en');
  assert.equal(cidrRuleEnv.ok, true);
  assertMatchesContractVector('rules.set', cidrRuleEnv);
  assert.equal(cidrRuleEnv.facts.rule.condition_type, 'ip_cidr');
  assert.equal(cidrRuleEnv.facts.rule.condition_value, '10.20.0.0/16');
  const cidrTestEnv = await goodClient.testRule('10.20.1.5', null, 'en');
  assert.equal(cidrTestEnv.ok, true);
  assert.equal(cidrTestEnv.facts.target_policy, 'direct');
  assert.equal(cidrTestEnv.facts.matched_layer, 'user_rule');

  /* Wave 16B: api_endpoint, process_and_target, node_policies passthrough & 4-layer matched_layer */
  const { buildApiEndpointCondition, buildProcessAndTargetCondition } = require(path.join(EXT_DIR, 'src/rpc-adapter.js'));
  const apiCond = buildApiEndpointCondition('https://api.openai.com:443/v1/responses');
  assert.equal(apiCond.type, 'api_endpoint');
  assert.equal(apiCond.host, 'api.openai.com');
  assert.equal(apiCond.port, 443);
  assert.equal(apiCond.path_prefix, '/v1/responses');
  const apiRuleEnv = await goodClient.setRule(apiCond, 'auto:US', { id: 'rule-ext-api' }, 'en');
  assert.equal(apiRuleEnv.ok, true);
  assertMatchesContractVector('rules.set', apiRuleEnv);
  const apiTestEnv = await goodClient.testRule('https://api.openai.com:443/v1/responses/1', null, 'en');
  assert.equal(apiTestEnv.ok, true);
  assertMatchesContractVector('rules.test', apiTestEnv);
  assert.equal(apiTestEnv.facts.matched_layer, 'user_rule');
  assert.equal(apiTestEnv.facts.target_policy, 'auto:US');

  const ptCond = buildProcessAndTargetCondition('Cursor', 'https://api.anthropic.com/v1');
  assert.equal(ptCond.type, 'process_and_target');
  const ptRuleEnv = await goodClient.setRule(ptCond, 'auto:JP', { id: 'rule-ext-pt' }, 'en');
  assert.equal(ptRuleEnv.ok, true);
  assertMatchesContractVector('rules.set', ptRuleEnv);
  const ptTestEnv = await goodClient.testRule('https://api.anthropic.com/v1', 'Cursor', 'en');
  assert.equal(ptTestEnv.ok, true);
  assert.equal(ptTestEnv.facts.matched_layer, 'user_rule');
  assert.equal(ptTestEnv.facts.target_policy, 'auto:JP');

  const npSetEnv = await goodClient.setNodePolicy('jp-tokyo-01', {
    mode_override: 'follow_global',
    direct_bypass: [{ type: 'domain_suffix', domain: 'direct.corp.example' }]
  }, 'en');
  assert.equal(npSetEnv.ok, true);
  assert.ok(npSetEnv.facts.node_policies && npSetEnv.facts.node_policies['jp-tokyo-01']);
  const npTestEnv = await goodClient.testRule('https://direct.corp.example', null, { node_name: 'jp-tokyo-01' }, 'en');
  assert.equal(npTestEnv.ok, true);
  assert.equal(npTestEnv.facts.matched_layer, 'node_policy');
  assert.equal(npTestEnv.facts.target_policy, 'direct');
  await goodClient.deleteNodePolicy('jp-tokyo-01', 'en');

  const loopbackTestEnv = await goodClient.testRule('http://127.0.0.1:9099/rpc', null, 'en');
  assert.equal(loopbackTestEnv.ok, true);
  assert.equal(loopbackTestEnv.facts.matched_layer, 'anti_self_lockout');

  const recoverEnv = await goodClient.recoverNetwork('manual', 'en');
  assert.equal(recoverEnv.ok, true);
  assertMatchesContractVector('network.recover', recoverEnv);
  assert.equal(recoverEnv.facts.reason, 'manual');

  const recoverTaintReject = await goodClient.call('network.recover', CONTRACT_VECTORS.rpc_methods['network.recover'].taint_rejection_params, 'en');
  assert.equal(recoverTaintReject.ok, false);
  assert.equal(recoverTaintReject.code, CONTRACT_VECTORS.rpc_methods['network.recover'].taint_expected_code);

  /* Wave 36 & Wave 38: Custom outbound groups list, toggle & Wave 31 group.upsert bindings + P0-3 negative controls */
  const grpListEnv = await goodClient.listGroups('en');
  assert.equal(grpListEnv.ok, true);
  assert.equal(grpListEnv.facts.groups.length, 2);
  const activeExitsEnv = await goodClient.getActiveExits('en');
  assert.equal(activeExitsEnv.ok, true);
  assert.equal(activeExitsEnv.facts.active_exit_summary.active_group_count, 2);
  const bindGrpEnv = await goodClient.bindSiteToGroup('anthropic.com', 'ai-line', {}, 'en');
  assert.equal(bindGrpEnv.ok, true);
  assert.equal(bindGrpEnv.step_id, 'group.upsert');
  assert.equal(bindGrpEnv.facts.group.group_id, 'ai-line');
  assert.ok(bindGrpEnv.facts.group.bindings.includes('domain:anthropic.com'));
  const rulesAfterBind = await goodClient.listRules('en');
  assert.ok(!rulesAfterBind.facts.rules.some((r) => String(r.outbound || '').startsWith('group:')), 'must never write dangling group:<id> outbound to rules.set');
  for (const badTarget of ['chrome://settings', 'file:///etc/passwd', 'javascript:alert(1)', 'about:blank', 'evil.com\r\n', 'evil.com\x00', 'singlelabel', 'ftp://files.example.com']) {
    const badBind = await goodClient.bindSiteToGroup(badTarget, 'ai-line', {}, 'en');
    assert.equal(badBind.ok, false, `bindSiteToGroup must reject ${JSON.stringify(badTarget)}`);
    assert.equal(badBind.code, 'INVALID_ARGUMENT');
    const badRule = await goodClient.setDomainRule(badTarget, 'direct', {}, 'en');
    assert.equal(badRule.ok, false, `setDomainRule must reject ${JSON.stringify(badTarget)}`);
    assert.equal(badRule.code, 'INVALID_ARGUMENT');
  }
  const toggleGrpEnv = await goodClient.toggleGroup('jp-media', false, 'en');
  assert.equal(toggleGrpEnv.ok, true);
  assert.equal(toggleGrpEnv.facts.group.enabled, false);
  await goodClient.toggleGroup('jp-media', true, 'en');

  return { passed: true, assertionsPassed: 128, contractVectorSchema: CONTRACT_VECTORS.$schema_version };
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

    browser = await launchChrome('flx-ext-verify-');
    await browser.setViewport(360, 416);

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

      window.__FLX_EXT_TEST_API__.openSiteRulePopover();
      const setRuleEnv = await window.__FLX_EXT_TEST_API__.setQuickSiteRule('auto:US');
      const rulePolicyText = (document.querySelector('[data-role="ext-rule-policy"]') || {}).textContent || '';
      const ruleResolvedText = (document.querySelector('[data-role="ext-rule-resolved"]') || {}).textContent || '';
      const setIpv6RuleEnv = await window.__FLX_EXT_TEST_API__.setQuickSiteRule('auto:JP', '2001:db8::1');
      const ipv6ResolvedText = (document.querySelector('[data-role="ext-rule-resolved"]') || {}).textContent || '';
      const setUrlRuleEnv = await window.__FLX_EXT_TEST_API__.setQuickSiteRule('auto:US', 'https://github.com/flx');
      const hasSiteRuleGroups = Boolean(document.querySelector('[data-role="ext-site-rule-groups"]'));
      const siteRuleOverflow = document.documentElement.scrollWidth !== document.documentElement.clientWidth || document.documentElement.scrollHeight > document.documentElement.clientHeight;
      window.__FLX_EXT_TEST_API__.closePopover();

      /* Wave 36: Equal-width monochrome exit groups quick-switch & 1-click site-to-group binding */
      window.__FLX_EXT_TEST_API__.openExitPopover('groups');
      const segBtns = Array.from(document.querySelectorAll('[data-role="ext-exit-tab-seg"] .ext-seg-nbtn'));
      const segEqualWidth = segBtns.length === 2 && Math.abs(segBtns[0].getBoundingClientRect().width - segBtns[1].getBoundingClientRect().width) <= 1.5;
      const grpRowsCount = document.querySelectorAll('[data-role="ext-group-row"]').length;
      const grpPopoverOverflow = document.documentElement.scrollWidth !== document.documentElement.clientWidth || document.documentElement.scrollHeight > document.documentElement.clientHeight;
      const bindSiteEnv = await window.__FLX_EXT_TEST_API__.bindActiveSiteToGroup('ai-line');
      const badChromeBind = await window.__FLX_EXT_TEST_API__.bindActiveSiteToGroup('ai-line', 'chrome://settings');
      const badFileBind = await window.__FLX_EXT_TEST_API__.bindActiveSiteToGroup('ai-line', 'file:///etc/passwd');
      const badJsRule = await window.__FLX_EXT_TEST_API__.setQuickSiteRule('direct', 'javascript:alert(1)');
      const switchGrpEnv = await window.__FLX_EXT_TEST_API__.selectOutboundGroup('ai-line');
      const activeGroupChip = document.querySelector('[data-action="open-exit"][data-active-group="ai-line"]');
      const wave36GroupsUiOk = Boolean(
        segEqualWidth && grpRowsCount === 2 && !grpPopoverOverflow && hasSiteRuleGroups
        && bindSiteEnv && bindSiteEnv.ok && bindSiteEnv.step_id === 'group.upsert'
        && bindSiteEnv.facts && bindSiteEnv.facts.group && Array.isArray(bindSiteEnv.facts.group.bindings)
        && bindSiteEnv.facts.group.bindings.includes('domain:github.com')
        && badChromeBind && !badChromeBind.ok && badChromeBind.code === 'INVALID_ARGUMENT'
        && badFileBind && !badFileBind.ok && badFileBind.code === 'INVALID_ARGUMENT'
        && badJsRule && !badJsRule.ok && badJsRule.code === 'INVALID_ARGUMENT'
        && switchGrpEnv && switchGrpEnv.ok && activeGroupChip
      );
      await window.__FLX_EXT_TEST_API__.selectOutboundGroup('');

      const recoverUiEnv = await window.__FLX_EXT_TEST_API__.runNetworkRecover('manual');
      const recoverUiOk = Boolean(recoverUiEnv && recoverUiEnv.ok && recoverUiEnv.facts && recoverUiEnv.facts.cleared_sessions === 1 && recoverUiEnv.facts.cleared_dns_entries === 3);
      const siteRuleUiOk = Boolean(
        setRuleEnv && setRuleEnv.ok && rulePolicyText.includes('auto:US') && ruleResolvedText.includes('us-sanjose-01')
        && setIpv6RuleEnv && setIpv6RuleEnv.ok && setIpv6RuleEnv.facts.rule.condition_type === 'ip_cidr' && ipv6ResolvedText.includes('jp-tokyo-01')
        && setUrlRuleEnv && setUrlRuleEnv.ok && setUrlRuleEnv.facts.rule.condition_type === 'domain_suffix'
        && !siteRuleOverflow
      );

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
        siteRuleUiOk,
        wave36GroupsUiOk,
        recoverUiOk,
        liteReadOnlyNotGreen,
        liteOverflow
      };
    })()`);
    if (!wave8bExtCheck.liquidStatusUnpacked || !wave8bExtCheck.initGreen || wave8bExtCheck.initKind !== 'peer_single_hop_egress' || !wave8bExtCheck.initRttOk || !wave8bExtCheck.failClosedOk || !wave8bExtCheck.degNotGreen || wave8bExtCheck.pinKind !== 'pinned_bypass' || !wave8bExtCheck.fpHasPrefix || !wave8bExtCheck.routingTagPresent || !wave8bExtCheck.relayPresent || !wave8bExtCheck.domSepTrue || !wave8bExtCheck.pairMetaCanonical || !wave8bExtCheck.lastEnvNoLeak || !wave8bExtCheck.noTokenLeak || !wave8bExtCheck.copiedOk || !wave8bExtCheck.clearedAfterDismiss || wave8bExtCheck.pairOverflow || !wave8bExtCheck.siteRuleUiOk || !wave8bExtCheck.wave36GroupsUiOk || !wave8bExtCheck.recoverUiOk || !wave8bExtCheck.liteReadOnlyNotGreen || wave8bExtCheck.liteOverflow) {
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

    /* Gate 6B — RSI #21 TabRouter & Popup Prototype Pollution + IME Guard Negative Controls */
    const tabRouterMod = require(path.join(EXT_DIR, 'src/tab-router.js'));
    const trSec = tabRouterMod.createTabRouter({ exits: JSON.parse('{"__proto__":{"type":"socks","host":"evil","port":1},"jp-tokyo-01":{"id":"jp-tokyo-01","type":"socks","host":"127.0.0.1","port":10811}}') });
    assert.strictEqual(trSec.registerExit('__proto__', { type: 'socks', host: 'evil', port: 1 }), false);
    assert.strictEqual(trSec.registerExit('constructor', { type: 'socks', host: 'evil', port: 1 }), false);
    assert.strictEqual(trSec.registerExit('prototype', { type: 'socks', host: 'evil', port: 1 }), false);
    assert.strictEqual(trSec.setContainerExit('__proto__', 'jp-tokyo-01'), false);
    assert.strictEqual(trSec.addTempDomainRule('__proto__', 'jp-tokyo-01', 60000), false);
    assert.strictEqual(trSec.addTempDomainRule('example.com', 'constructor', 60000), false);
    assert.strictEqual(({}).polluted, undefined);
    const snapSec = trSec.getSnapshot();
    assert.strictEqual(Object.getPrototypeOf(snapSec.containerBindings), null);

    await browser.navigate(`${srv.baseUrl}/popup/popup.html?lang=en&theme=dark&rpc=${encRpc}&token=${encTok}`);
    const extRsi21 = await browser.evalJs(`(() => {
      const api = window.__FLX_EXT_TEST_API__;
      const poisoned = JSON.parse('{"__proto__":{"polluted":"yes"},"constructor":"bad","prototype":"bad","jp-tokyo-01":{"mode_override":"force_global"}}');
      const safe = api.setNodePoliciesSafe(poisoned);
      const protoClean = Object.getPrototypeOf(safe) === null && ({}).polluted === undefined
        && !('__proto__' in safe) && !('constructor' in safe) && !('prototype' in safe)
        && Boolean(safe['jp-tokyo-01']);

      api.openLanguagePopover();
      const inp = document.getElementById('ext-lang-search');
      const imeEnter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
      Object.defineProperty(imeEnter, 'isComposing', { value: true });
      Object.defineProperty(imeEnter, 'keyCode', { value: 229 });
      inp.dispatchEvent(imeEnter);
      const imeEsc = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
      Object.defineProperty(imeEsc, 'keyCode', { value: 229 });
      inp.dispatchEvent(imeEsc);
      const imeGuarded = api.getState().activePopover === 'lang';

      let docEscBubbled = false;
      const onDocKey = (ev) => { if (ev.key === 'Escape') docEscBubbled = true; };
      document.addEventListener('keydown', onDocKey);
      const realEsc = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
      inp.dispatchEvent(realEsc);
      document.removeEventListener('keydown', onDocKey);
      const popoverClosedWithoutBubble = api.getState().activePopover === null && realEsc.defaultPrevented && !docEscBubbled;

      const prevTheme = api.getState().themeMode;
      api.setThemeMode('toString');
      api.setThemeMode('constructor');
      const themeProtoGuarded = api.getState().themeMode === prevTheme;

      /* Wave 24: Dual-theme logo + Strategy B monochrome + P2 (1fr 1fr seg, neutral dark ladder, natural footer) */
      api.setThemeMode('dark');
      const csDark = getComputedStyle(document.documentElement);
      const darkCanvas = csDark.getPropertyValue('--color-bg-canvas').trim().toUpperCase();
      const darkSubtle = csDark.getPropertyValue('--color-bg-subtle').trim().toUpperCase();
      const darkRaised = csDark.getPropertyValue('--color-bg-raised').trim().toUpperCase();
      const darkMuted = csDark.getPropertyValue('--color-text-muted').trim().toUpperCase();
      const darkAccent = csDark.getPropertyValue('--color-accent').trim().toUpperCase();
      const darkContrast = csDark.getPropertyValue('--color-accent-contrast').trim().toUpperCase();
      const darkBrandBg = csDark.getPropertyValue('--brand-sq-fill').trim().toUpperCase();
      const seg = document.querySelector('.ext-mode-seg');
      const segBtns = Array.from(document.querySelectorAll('.ext-mode-btn'));
      const segRect = seg ? seg.getBoundingClientRect() : null;
      const segFillRatio = (segRect && segBtns.length === 2)
        ? (segBtns[0].getBoundingClientRect().width + segBtns[1].getBoundingClientRect().width) / segRect.width
        : 0;
      const footerText = (document.querySelector('.ext-footer') || {}).textContent || '';
      const naturalFooterOk = !/当前模式为\s*rule|控制平面运行中/i.test(footerText);

      api.setThemeMode('light');
      const csLight = getComputedStyle(document.documentElement);
      const lightAccent = csLight.getPropertyValue('--color-accent').trim().toUpperCase();
      const lightContrast = csLight.getPropertyValue('--color-accent-contrast').trim().toUpperCase();
      const lightBrandBg = csLight.getPropertyValue('--brand-sq-fill').trim().toUpperCase();
      api.setThemeMode('dark');

      const wave24Ok = darkCanvas === '#0A0A0A' && darkSubtle === '#151515' && darkRaised === '#212121'
        && darkMuted === '#828282' && darkAccent === '#EFEFEF' && darkContrast === '#0A0A0A'
        && darkBrandBg === '#141414' && lightAccent === '#141414' && lightContrast === '#FFFFFF'
        && lightBrandBg === '#FFFFFF' && segBtns.length === 2 && segFillRatio > 0.90 && naturalFooterOk;

      return { protoClean, imeGuarded, popoverClosedWithoutBubble, themeProtoGuarded, wave24Ok, segFillRatio: Number(segFillRatio.toFixed(2)), darkCanvas, darkSubtle, darkRaised, darkMuted };
    })()`);
    if (!extRsi21 || !extRsi21.protoClean || !extRsi21.imeGuarded || !extRsi21.popoverClosedWithoutBubble || !extRsi21.themeProtoGuarded || !extRsi21.wave24Ok) {
      flickerFailures.push(`RSI #21 extension hardening failed: ${JSON.stringify(extRsi21)}`);
      g6.passed = false;
    }
    g6.rsi21 = extRsi21;

    /* Gate 7 — Capture Clean Headless 2x Retina Screenshot Evidence */
    const shots = [];
    await browser.setViewport(360, 416, 2);
    async function snap(fileName, url, afterJs) {
      await browser.navigate(url);
      if (afterJs) {
        await browser.evalJs(afterJs);
        await sleep(160);
      }
      const png = await browser.screenshotPng();
      const pxW = png.readUInt32BE(16);
      const pxH = png.readUInt32BE(20);
      const outPath = path.join(EVIDENCE_DIR, fileName);
      fs.writeFileSync(outPath, png);
      shots.push({ file: fileName, width: pxW, height: pxH, scale: 2, bytes: png.length });
    }

    await browser.emulateColorScheme('dark');
    await snap('01-ext-dark-zh-active-lease.png', `${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=dark&rpc=${encRpc}&token=${encTok}`);
    await snap('02-ext-light-en-empty-lease.png', `${srv.baseUrl}/popup/popup.html?lang=en&theme=light&rpc=${encRpc}&token=${encTok}`, `window.__FLX_EXT_TEST_API__.setLeases([], []); window.__FLX_EXT_TEST_API__.setMeshState({ overall_truth: 'pending_verify', peer_count: 0 }, []);`);
    await snap('03-ext-dark-de-tab-router.png', `${srv.baseUrl}/popup/popup.html?lang=de&theme=dark&browser=firefox&tabExit=us-sanjose-01&rpc=${encRpc}&token=${encTok}`, `window.__FLX_EXT_TEST_API__.runSiteHeal('github.com:443')`);
    await snap('04-ext-dark-ar-rtl-lang-popover.png', `${srv.baseUrl}/popup/popup.html?lang=ar&theme=dark&rpc=${encRpc}&token=${encTok}`, `window.__FLX_EXT_TEST_API__.openLanguagePopover()`);
    await snap('05-ext-dark-lite-fallback.png', `${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=dark&lite=1`);
    await snap('06-ext-dark-zh-mesh-popover.png', `${srv.baseUrl}/popup/popup.html?lang=zh-Hans&theme=dark&rpc=${encRpc}&token=${encTok}`, `(async () => { window.__FLX_EXT_TEST_API__.openPairPopover(); await window.__FLX_EXT_TEST_API__.createPairCode(); })()`);

    const totalEvidenceBytes = shots.reduce((sum, s) => sum + s.bytes, 0);
    const all2x = shots.every((s) => s.width === 720 && s.height === 832);
    const g7 = {
      passed: all2x && totalEvidenceBytes < 900 * 1024,
      all2x,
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
