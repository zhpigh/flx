/*
 * flx Mock Kernel Engine
 * Emits authentic Dual-Layer Envelopes (code + facts + active_locale + message/next_action triplets)
 * for route diagnostics and AI temporary lease governance.
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (global) {
  'use strict';

  var NODES = [
    {
      id: 'jp-tyo-01',
      iso: 'JP',
      cityKey: 'city.tokyo',
      rtt: 38,
      protocol: 'VLESS Reality',
      capKey: 'cap.ai4k',
      throughput: '142.4 MB/s',
      loss: '0.0%'
    },
    {
      id: 'sg-sin-02',
      iso: 'SG',
      cityKey: 'city.singapore',
      rtt: 46,
      protocol: 'Hysteria2',
      capKey: 'cap.lowJitter',
      throughput: '118.6 MB/s',
      loss: '0.0%'
    },
    {
      id: 'us-sjc-01',
      iso: 'US',
      cityKey: 'city.sanjose',
      rtt: 134,
      protocol: 'VLESS Reality',
      capKey: 'cap.aiDirect',
      throughput: '96.2 MB/s',
      loss: '0.0%'
    },
    {
      id: 'de-fra-03',
      iso: 'DE',
      cityKey: 'city.frankfurt',
      rtt: 168,
      protocol: 'WireGuard',
      capKey: 'cap.euCore',
      throughput: '84.5 MB/s',
      loss: '0.0%'
    },
    {
      id: 'hk-hkg-01',
      iso: 'HK',
      cityKey: 'city.hongkong',
      rtt: 24,
      protocol: 'Hysteria2',
      capKey: 'cap.lowJitter',
      throughput: '164.0 MB/s',
      loss: '0.0%'
    },
    {
      id: 'nl-ams-02',
      iso: 'NL',
      cityKey: 'city.amsterdam',
      rtt: 176,
      protocol: 'WireGuard',
      capKey: 'cap.euCore',
      throughput: '79.1 MB/s',
      loss: '0.0%'
    }
  ];

  function getNodeById(id) {
    var i;
    for (i = 0; i < NODES.length; i += 1) {
      if (NODES[i].id === id) return NODES[i];
    }
    return NODES[0];
  }

  function formatNodeLabel(node, locale) {
    return node.iso + ' ' + global.FlxI18n.t(locale, node.cityKey);
  }

  function makeTriplet(locale, key, params) {
    return {
      key: key,
      params: params || {},
      localized: global.FlxI18n.t(locale, key, params || {})
    };
  }

  function createInitialLeases(locale) {
    var resolved = global.FlxI18n.resolveCatalogLocale(locale);
    var usNode = getNodeById('us-sjc-01');
    var jpNode = getNodeById('jp-tyo-01');
    return [
      {
        id: 'lease-01',
        agent: 'claude-code-agent',
        port: '127.0.0.1:10809',
        nodeId: 'us-sjc-01',
        scope: 'api.anthropic.com, github.com',
        ttlText: '14m 20s',
        envelope: {
          code: 'lease.active',
          facts: {
            agent: 'claude-code-agent',
            port: '127.0.0.1:10809',
            node_id: 'us-sjc-01',
            ttl_sec: 860
          },
          active_locale: resolved,
          message: makeTriplet(resolved, 'lease.activeMsg', {
            agent: 'claude-code-agent',
            port: '127.0.0.1:10809',
            node: formatNodeLabel(usNode, resolved)
          }),
          next_action: makeTriplet(resolved, 'lease.activeAction', {})
        }
      },
      {
        id: 'lease-02',
        agent: 'doc-research-worker',
        port: '127.0.0.1:10812',
        nodeId: 'jp-tyo-01',
        scope: 'docs.rs, crates.io',
        ttlText: '06m 45s',
        envelope: {
          code: 'lease.active',
          facts: {
            agent: 'doc-research-worker',
            port: '127.0.0.1:10812',
            node_id: 'jp-tyo-01',
            ttl_sec: 405
          },
          active_locale: resolved,
          message: makeTriplet(resolved, 'lease.activeMsg', {
            agent: 'doc-research-worker',
            port: '127.0.0.1:10812',
            node: formatNodeLabel(jpNode, resolved)
          }),
          next_action: makeTriplet(resolved, 'lease.activeAction', {})
        }
      }
    ];
  }

  function runRouteDiagnostics(host, mode, nodeId, profile, locale) {
    var resolved = global.FlxI18n.resolveCatalogLocale(locale);
    var cleanHost = String(host || 'api.anthropic.com').replace(/^https?:\/\//, '').split('/')[0] || 'api.anthropic.com';
    var node = getNodeById(nodeId);
    var nodeLabel = formatNodeLabel(node, resolved);
    var isDirect = mode === 'direct' || (mode === 'smart' && cleanHost.indexOf('.cn') !== -1);
    var dnsMs = 4;
    var ruleMs = 1;
    var nodeMs = isDirect ? 0 : Math.max(8, Math.round(node.rtt * 0.45));
    var handshakeMs = isDirect ? 14 : Math.max(12, node.rtt - nodeMs);
    var totalRtt = dnsMs + ruleMs + nodeMs + handshakeMs;
    var resolvedIp = isDirect ? '114.114.114.114' : '198.18.0.42';
    var ruleName = isDirect ? 'DIRECT_BYPASS' : (profile === 'ai-port' ? 'AI_LEASE_SCOPED' : 'SMART_AI_PROXY');

    var stages = [
      {
        id: 'dns',
        stageKey: 'route.stage.dns',
        ms: dnsMs,
        status: 'ok',
        techBadge: resolvedIp,
        detail: makeTriplet(resolved, 'stage.dnsDetail', { ip: resolvedIp })
      },
      {
        id: 'rule',
        stageKey: 'route.stage.rule',
        ms: ruleMs,
        status: 'ok',
        techBadge: ruleName,
        detail: makeTriplet(resolved, 'stage.ruleDetail', { rule: ruleName })
      },
      {
        id: 'node',
        stageKey: 'route.stage.node',
        ms: nodeMs,
        status: 'ok',
        techBadge: isDirect ? 'DIRECT' : node.iso + ' ' + node.protocol,
        detail: makeTriplet(resolved, 'stage.nodeDetail', {
          node: isDirect ? 'DIRECT' : nodeLabel,
          proto: isDirect ? 'LOCAL' : node.protocol
        })
      },
      {
        id: 'handshake',
        stageKey: 'route.stage.handshake',
        ms: handshakeMs,
        status: 'ok',
        techBadge: 'TLS 1.3',
        detail: makeTriplet(resolved, 'stage.handshakeDetail', { rtt: totalRtt })
      }
    ];

    var envelope = {
      code: isDirect ? 'route.direct' : 'route.verified',
      facts: {
        host: cleanHost,
        exit_iso: isDirect ? 'LOCAL' : node.iso,
        rtt_ms: totalRtt,
        protocol: isDirect ? 'DIRECT' : node.protocol,
        profile: profile || 'default'
      },
      active_locale: resolved,
      message: makeTriplet(
        resolved,
        isDirect ? 'diag.verdict.direct' : 'diag.verdict.ok',
        { host: cleanHost, node: nodeLabel, rtt: totalRtt }
      ),
      next_action: makeTriplet(
        resolved,
        isDirect ? 'diag.action.review' : 'diag.action.healthy',
        {}
      )
    };

    return {
      host: cleanHost,
      profile: profile || 'default',
      totalRtt: totalRtt,
      stages: stages,
      envelope: envelope
    };
  }

  function createPreemptReceipt(lease, locale) {
    var resolved = global.FlxI18n.resolveCatalogLocale(locale);
    return {
      code: 'lease.preempted',
      facts: {
        lease_id: lease.id,
        agent: lease.agent,
        port: lease.port,
        rolled_back: true
      },
      active_locale: resolved,
      message: makeTriplet(resolved, 'lease.preempted', {
        agent: lease.agent,
        port: lease.port
      }),
      next_action: makeTriplet(resolved, 'lease.preemptedAction', {})
    };
  }

  global.FlxKernel = {
    NODES: NODES,
    getNodeById: getNodeById,
    formatNodeLabel: formatNodeLabel,
    createInitialLeases: createInitialLeases,
    runRouteDiagnostics: runRouteDiagnostics,
    createPreemptReceipt: createPreemptReceipt
  };
})(window);
