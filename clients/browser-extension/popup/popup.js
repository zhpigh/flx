/*
 * flx Browser Extension Popup Controller (360x520)
 * - Deterministic renderSignature -> 0 DOM mutations on equivalent state updates
 * - Atomic tri-state theme switching (System / Light / Dark) preserving focus & scroll
 * - Anti-lost searchable language popover with native endonyms & Follow System pinned #1
 * - Dual-Layer Kernel Envelope verbatim rendering + Standalone Lite fallback
 * - Firefox per-tab independent exit selector
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  var Icons = root.FlxExtIcons;
  var I18n = root.FlxExtI18n;
  var RpcMod = root.FlxExtRpc;

  var VALID_THEMES = Object.assign(Object.create(null), {
    system: 1,
    light: 1,
    dark: 1,
    midnight: 1,
    'warm-paper': 1,
    'high-contrast': 1
  });
  var THEME_MODES = ['system', 'light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];

  var DEFAULT_NODES = [
    { name: 'jp-tokyo-01', iso: 'JP', cityKey: 'city.tokyo', protocol: 'vless', rttMs: 38 },
    { name: 'us-sanjose-01', iso: 'US', cityKey: 'city.sanjose', protocol: 'hysteria2', rttMs: 112 },
    { name: 'sg-edge-01', iso: 'SG', cityKey: 'city.singapore', protocol: 'vless', rttMs: 49 },
    { name: 'de-fra-01', iso: 'DE', cityKey: 'city.frankfurt', protocol: 'wireguard', rttMs: 146 },
    { name: 'hk-core-01', iso: 'HK', cityKey: 'city.hongkong', protocol: 'trojan', rttMs: 26 }
  ];

  var PROTOCOL_LABELS = Object.assign(Object.create(null), {
    vless: 'VLESS Reality',
    hysteria2: 'Hysteria2',
    wireguard: 'WireGuard',
    trojan: 'Trojan',
    shadowsocks: 'Shadowsocks',
    shadowsocks_2022: 'SS-2022',
    socks5: 'SOCKS5',
    http_connect: 'HTTP',
    direct: 'Direct',
    reject: 'Reject'
  });

  function normalizeTruth(raw) {
    if (!raw) return 'pending_verify';
    return String(raw).replace(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase();
  }

  function healTruthTone(raw) {
    var st = normalizeTruth(raw);
    if (st === 'healthy_verified') return 'success';
    if (st === 'captive_portal_auth' || st === 'degraded') return 'amber';
    if (st === 'failed') return 'danger';
    return 'neutral';
  }

  function meshTruthTone(raw) {
    var tr = normalizeTruth(raw);
    if (tr === 'direct_verified') return 'success';
    if (tr === 'relayed_verified') return 'accent';
    if (tr === 'degraded') return 'amber';
    if (tr === 'offline') return 'danger';
    return 'neutral';
  }

  function liquidTruthTone(raw) {
    var tr = normalizeTruth(raw);
    if (tr === 'verified') return 'success';
    if (tr === 'degraded') return 'amber';
    if (tr === 'unreachable') return 'danger';
    return 'neutral';
  }

  function normalizeLiquidKind(raw) {
    if (!raw) return 'unreachable';
    var k = normalizeTruth(raw);
    if (k === 'local_direct' || k === 'peer_single_hop_egress' || k === 'peer_multi_hop_cascade' || k === 'upstream_proxy' || k === 'pinned_bypass' || k === 'unreachable') {
      return k;
    }
    return 'unreachable';
  }

  function redactEnvelopeForState(env) {
    if (!env || typeof env !== 'object') return env;
    if (!env.facts || typeof env.facts !== 'object' || !Object.prototype.hasOwnProperty.call(env.facts, 'uri')) {
      return env;
    }
    var cleanFacts = Object.assign({}, env.facts);
    delete cleanFacts.uri;
    return Object.assign({}, env, { facts: cleanFacts });
  }

  function toneDotClass(tone) {
    if (tone === 'success') return ' is-connected';
    if (tone === 'accent') return ' is-accent';
    if (tone === 'amber') return ' is-lite';
    if (tone === 'danger') return ' is-danger';
    return '';
  }

  function tonePillClass(tone) {
    if (tone === 'success') return ' is-success';
    if (tone === 'accent') return ' is-accent';
    if (tone === 'amber') return ' is-amber';
    if (tone === 'danger') return ' is-danger';
    return '';
  }

  function isSafeMapKey(key) {
    if (typeof key !== 'string' || !key) return false;
    return key !== '__proto__' && key !== 'constructor' && key !== 'prototype';
  }

  function toSafeMap(src) {
    var out = Object.create(null);
    if (!src || typeof src !== 'object') return out;
    var keys = Object.keys(src);
    var i;
    for (i = 0; i < keys.length; i += 1) {
      var k = keys[i];
      if (isSafeMapKey(k)) out[k] = src[k];
    }
    return out;
  }

  function parseQueryParams() {
    var out = Object.create(null);
    try {
      var qs = (root.location && root.location.search ? root.location.search : '').replace(/^\?/, '').split('&');
      var i;
      for (i = 0; i < qs.length; i += 1) {
        if (!qs[i]) continue;
        var pair = qs[i].split('=');
        var key = decodeURIComponent(pair[0]);
        if (isSafeMapKey(key)) {
          out[key] = decodeURIComponent(pair[1] || '');
        }
      }
    } catch (e) {}
    return out;
  }

  var HTML_ESC_MAP = {
    '&': '&amp;',
    '<': '&lt;',
    '>': '&gt;',
    '"': '&quot;',
    '\'': '&#39;'
  };

  function escapeHtml(str) {
    return String(str === undefined || str === null ? '' : str).replace(/[&<>"']/g, function (ch) {
      return HTML_ESC_MAP[ch] || ch;
    });
  }

  function extractIsoFromNodeName(name) {
    var upper = String(name || '').toUpperCase();
    var m = upper.match(/^(JP|US|SG|DE|HK|NL|GB|KR|TW|FR|CA|AU)\b/);
    if (m) return m[1];
    if (upper === 'DIRECT') return 'LO';
    return 'GL';
  }

  function cityKeyForIso(iso, name) {
    if (iso === 'JP') return 'city.tokyo';
    if (iso === 'US') return 'city.sanjose';
    if (iso === 'SG') return 'city.singapore';
    if (iso === 'DE') return 'city.frankfurt';
    if (iso === 'HK') return 'city.hongkong';
    if (name === 'direct') return 'city.direct';
    return '';
  }

  function isInfoPlaceholderNode(rawNode) {
    if (!rawNode || !rawNode.name) return false;
    if (rawNode.is_info_node === true || rawNode.isInfoNode === true) return true;
    var srv = String(rawNode.server || '').trim().toLowerCase();
    if (srv === '127.0.0.53' || srv === '127.0.0.1' || srv === '0.0.0.0' || srv.indexOf('198.18.') === 0) return true;
    var nm = String(rawNode.name || '').toLowerCase();
    return nm.indexOf('traffic reset') !== -1 || nm.indexOf('expire date') !== -1 || nm.indexOf('剩余流量') !== -1 || nm.indexOf('套餐到期') !== -1;
  }

  function formatLatencyMs(rttMs) {
    if (RpcMod && typeof RpcMod.formatLatencyMs === 'function') {
      return RpcMod.formatLatencyMs(rttMs);
    }
    return (typeof rttMs === 'number' && isFinite(rttMs) && rttMs > 0) ? (Math.round(rttMs) + ' ms') : '—';
  }

  function enrichNode(rawNode) {
    if (!rawNode || !rawNode.name) return null;
    if (rawNode.name === 'direct' || rawNode.name === 'reject') return null;
    if (isInfoPlaceholderNode(rawNode)) return null;
    var iso = rawNode.iso || extractIsoFromNodeName(rawNode.name);
    var existing = null;
    var i;
    for (i = 0; i < DEFAULT_NODES.length; i += 1) {
      if (DEFAULT_NODES[i].name === rawNode.name) {
        existing = DEFAULT_NODES[i];
        break;
      }
    }
    var rawRtt = typeof rawNode.rttMs === 'number'
      ? rawNode.rttMs
      : (rawNode.transport_options && rawNode.transport_options.rtt_ms !== undefined && rawNode.transport_options.rtt_ms !== ''
        ? Number(rawNode.transport_options.rtt_ms)
        : (existing ? existing.rttMs : NaN));
    var rtt = (isFinite(rawRtt) && rawRtt > 0) ? Math.round(rawRtt) : null;
    return {
      name: rawNode.name,
      iso: iso,
      cityKey: rawNode.cityKey || (existing ? existing.cityKey : cityKeyForIso(iso, rawNode.name)),
      protocol: rawNode.protocol || (existing ? existing.protocol : 'vless'),
      rttMs: rtt
    };
  }

  function createPopupController() {
    var qs = parseQueryParams();
    var savedTheme = 'system';
    var savedLocale = 'system';
    try {
      var st = root.localStorage.getItem('flx.themeMode');
      if (st && VALID_THEMES[st]) savedTheme = st;
      var sl = root.localStorage.getItem('flx.locale');
      if (sl) savedLocale = sl;
    } catch (e) {}

    var state = {
      themeMode: (qs.theme && VALID_THEMES[qs.theme]) ? qs.theme : savedTheme,
      localePref: qs.lang || savedLocale || 'zh-Hans',
      explicitDir: qs.dir || null,
      connectionMode: qs.lite === '1' ? 'lite' : 'linked',
      enabled: true,
      routingMode: 'rule',
      selectedOutbound: 'jp-tokyo-01',
      nodes: DEFAULT_NODES.slice(),
      leases: [],
      isolatedProxies: [],
      stateVersion: 0,
      activeTabHost: qs.tabHost || 'github.com',
      activeTabExit: qs.tabExit || 'global',
      firefoxTabRouting: qs.browser === 'firefox' || Boolean(typeof browser !== 'undefined' && browser.proxy && browser.proxy.onRequest),
      standaloneProxy: {
        scheme: 'socks5',
        host: '127.0.0.1',
        port: 7891
      },
      healReport: null,
      meshStatus: {
        network_name: 'flx-default',
        magic_dns_suffix: 'flx-default.flx.mesh',
        local_node_id: '',
        local_pubkey_fingerprint: '',
        local_virtual_ip: '',
        overall_truth: 'pending_verify',
        peer_count: 0,
        exit_node: null
      },
      meshPeers: [],
      activeTabMeshPeer: null,
      liquidStatus: null,
      liquidRoute: null,
      l1Summary: null,
      siteRuleTest: null,
      siteRuleTarget: '',
      nodePolicies: Object.create(null),
      recoverReport: null,
      pairMeta: null,
      lastEnvelope: null,
      activePopover: null,
      langSearch: '',
      outboundGroups: [],
      activeExitGroupId: '',
      exitPopoverTab: 'default'
    };

    /* L-014: ephemeral flx://pair URI lives strictly in closure memory (never persisted, never logged, never in DOM) */
    var ephemeralPairUri = '';

    var rpc = RpcMod.createRpcClient({
      rpcUrl: qs.rpc || RpcMod.DEFAULT_RPC_URL,
      token: qs.token || 'flx-dev-capability-token',
      locale: I18n.resolveCatalogLocale(state.localePref),
      transport: qs.rpc ? 'http' : 'auto'
    });

    var lastMainSignature = '';
    var lastPopoverSignature = '';
    var rootEl = document.getElementById('flx-ext-root');
    var popoverEl = document.getElementById('flx-ext-popover');
    var mqDark = root.matchMedia ? root.matchMedia('(prefers-color-scheme: dark)') : null;

    function activeLocale() {
      return I18n.resolveCatalogLocale(state.localePref);
    }

    function tr(key, params) {
      return I18n.t(state.localePref, key, params);
    }

    function resolveTheme() {
      if (state.themeMode && state.themeMode !== 'system' && VALID_THEMES[state.themeMode]) {
        return state.themeMode;
      }
      return (mqDark && mqDark.matches) ? 'dark' : 'light';
    }

    function resolveColorScheme(resolved) {
      return (resolved === 'light' || resolved === 'warm-paper') ? 'light' : 'dark';
    }

    function applyThemeAtomic() {
      var resolved = resolveTheme();
      var scheme = resolveColorScheme(resolved);
      var html = document.documentElement;
      if (html.getAttribute('data-theme-mode') !== state.themeMode) {
        html.setAttribute('data-theme-mode', state.themeMode);
      }
      if (html.getAttribute('data-theme') !== resolved) {
        html.setAttribute('data-theme', resolved);
      }
      if (html.style.colorScheme !== scheme) {
        html.style.colorScheme = scheme;
      }
    }

    function applyLocaleRootAttributes() {
      var html = document.documentElement;
      var loc = activeLocale();
      var dir = I18n.resolveDirection(state.localePref, state.explicitDir);
      if (html.getAttribute('lang') !== loc) html.setAttribute('lang', loc);
      if (html.getAttribute('dir') !== dir) html.setAttribute('dir', dir);
    }

    function getSelectedNodeObj() {
      var i;
      for (i = 0; i < state.nodes.length; i += 1) {
        if (state.nodes[i].name === state.selectedOutbound) return state.nodes[i];
      }
      return state.nodes[0] || DEFAULT_NODES[0];
    }

    function formatNodeDisplay(node) {
      if (!node) return 'JP ' + tr('city.tokyo');
      var city = node.cityKey ? tr(node.cityKey) : node.name;
      return node.iso + ' ' + city;
    }

    function formatNodeCity(node) {
      if (!node) return tr('city.tokyo');
      return node.cityKey ? tr(node.cityKey) : node.name;
    }

    function formatFriendlyNodeName(rawName) {
      var nm = String(rawName || '');
      if (!nm) return nm;
      var m = nm.match(/^([a-z]{2})-[a-z0-9]+-(\d+)$/i);
      if (!m) return nm;
      var iso = m[1].toUpperCase();
      var num = m[2];
      var ck = cityKeyForIso(iso, nm);
      var city = ck ? tr(ck) : '';
      var country = tr('country.' + iso);
      if (country === 'country.' + iso) country = '';
      if (country && city && country !== city) return country + ' ' + city + ' ' + num;
      if (city) return city + ' ' + num;
      return nm;
    }

    function humanizeSlugsInText(text) {
      return String(text || '').replace(/\b(jp|sg|us|de|hk)-[a-z0-9]+-\d+\b/gi, function (slug) {
        return formatFriendlyNodeName(slug);
      });
    }

    function getPrimaryIsolatedPort() {
      if (state.isolatedProxies.length > 0 && state.isolatedProxies[0].listen_addr) {
        var addr = String(state.isolatedProxies[0].listen_addr);
        var parts = addr.split(':');
        return parts[parts.length - 1] || '10809';
      }
      return '';
    }

    function hasRawDevModeJargon(msg) {
      if (!msg) return false;
      return /控制平面运行中|当前模式为\s*(rule|global|direct)|路由模式为\s*(rule|global|direct)|im Modus\s+(rule|global|direct)|in\s+(rule|global|direct)\s+mode|\u0648\u0636\u0639\s+(rule|global|direct)/i.test(msg);
    }

    function computeFooterText() {
      if (state.connectionMode === 'lite') {
        return tr('err.daemon_unreachable');
      }
      if (state.lastEnvelope) {
        var rendered = I18n.renderEnvelopeMessage(state.lastEnvelope, state.localePref);
        if (rendered && !hasRawDevModeJargon(rendered)) return humanizeSlugsInText(rendered);
        if (state.lastEnvelope.message_key === 'audit.mode_switch_confirmed') {
          return tr('audit.mode_switch_confirmed', {
            mode: tr('mode.' + state.routingMode)
          });
        }
      }
      return tr('status.running', {
        mode: tr('mode.' + state.routingMode),
        outbound: formatFriendlyNodeName(state.selectedOutbound) || formatNodeDisplay(getSelectedNodeObj())
      });
    }

    function computeMainSignature() {
      return JSON.stringify({
        l: state.localePref,
        d: state.explicitDir,
        cm: state.connectionMode,
        en: state.enabled,
        rm: state.routingMode,
        so: state.selectedOutbound,
        th: state.activeTabHost,
        te: state.activeTabExit,
        ff: state.firefoxTabRouting,
        sp: state.standaloneProxy,
        lc: state.leases.length,
        px: state.isolatedProxies.map(function (p) { return p.proxy_id + '@' + p.listen_addr; }),
        hr: state.healReport,
        ms: state.meshStatus,
        mp: state.meshPeers.length,
        amp: state.activeTabMeshPeer,
        ls: state.liquidStatus ? (state.liquidStatus.share_egress + ':' + state.liquidStatus.end_state_truth) : null,
        lr: state.liquidRoute,
        srt: state.siteRuleTarget,
        rr: state.recoverReport ? state.recoverReport.state_version : null,
        pm: state.pairMeta ? state.pairMeta.token_fingerprint_sha256 : null,
        ft: computeFooterText(),
        ns: state.nodes.map(function (n) { return n.name + ':' + n.rttMs; }),
        ag: state.activeExitGroupId,
        og: state.outboundGroups.map(function (g) { return g.group_id + ':' + (g.enabled ? '1' : '0'); })
      });
    }

    function getActiveExitGroup() {
      if (!state.activeExitGroupId) return null;
      var i;
      for (i = 0; i < state.outboundGroups.length; i += 1) {
        if (state.outboundGroups[i].group_id === state.activeExitGroupId) return state.outboundGroups[i];
      }
      return null;
    }

    function renderMain() {
      applyLocaleRootAttributes();
      var sig = computeMainSignature();
      if (sig === lastMainSignature) {
        return false;
      }
      lastMainSignature = sig;

      var node = getSelectedNodeObj();
      var protoLabel = PROTOCOL_LABELS[node.protocol] || String(node.protocol || 'VLESS').toUpperCase();
      var isLite = state.connectionMode === 'lite';
      var totalAiActive = state.isolatedProxies.length + state.leases.length;
      var firstProxy = state.isolatedProxies[0] || null;
      var primaryPort = getPrimaryIsolatedPort();
      var statusDotClass = !state.enabled ? '' : (isLite ? ' is-lite' : ' is-connected');
      var statusLabel = !state.enabled
        ? tr('status.standby')
        : (isLite ? tr('status.lite') : tr('status.connected'));

      var tabExitLabel;
      if (state.activeTabExit === 'global') {
        tabExitLabel = tr('tab.followGlobal');
      } else if (state.activeTabExit === 'direct') {
        tabExitLabel = tr('tab.directSite');
      } else {
        var tabNode = null;
        var tIdx;
        for (tIdx = 0; tIdx < state.nodes.length; tIdx += 1) {
          if (state.nodes[tIdx].name === state.activeTabExit) {
            tabNode = state.nodes[tIdx];
            break;
          }
        }
        tabExitLabel = tabNode ? formatNodeDisplay(tabNode) : state.activeTabExit;
      }

      var leaseValueHtml;
      var proxyHoverTitle = (firstProxy && firstProxy.listen_addr)
        ? (' title="' + escapeHtml(firstProxy.listen_addr) + '"')
        : '';
      if (totalAiActive === 0) {
        leaseValueHtml = '<span class="ext-row-text ext-row-muted">' + escapeHtml(tr('leases.none')) + '</span>';
      } else {
        leaseValueHtml =
          '<span class="ext-row-text ext-row-amber"' + proxyHoverTitle + '>' +
          escapeHtml(tr('leases.inUse')) +
          '</span>';
      }

      var preemptHtml = '';
      if (!isLite && totalAiActive > 0) {
        var preemptTitle = (firstProxy && firstProxy.listen_addr)
          ? firstProxy.listen_addr
          : (primaryPort ? ('127.0.0.1:' + primaryPort) : tr('leases.preemptShort'));
        preemptHtml =
          '<button type="button" class="ext-preempt-pill" data-action="preempt" title="' + escapeHtml(preemptTitle) + '">' +
          escapeHtml(tr('leases.inUse')) +
          '</button>';
      }

      var liteBannerHtml = '';
      if (isLite) {
        liteBannerHtml =
          '<div class="ext-lite-strip">' +
            '<span class="ext-lite-copy">' + escapeHtml(tr('lite.banner')) + '</span>' +
            '<button type="button" class="ext-lite-action" data-action="reconnect">' +
              escapeHtml(tr('lite.connect')) +
            '</button>' +
          '</div>';
      }

      var middleRowHtml;
      if (isLite) {
        var spText = state.standaloneProxy.scheme.toUpperCase() + ' ' +
          state.standaloneProxy.host + ':' + state.standaloneProxy.port;
        middleRowHtml =
          '<div class="ext-row">' +
            '<span class="ext-row-label">' + escapeHtml(tr('row.standaloneProxy')) + '</span>' +
            '<div class="ext-row-value">' +
              '<button type="button" class="ext-trigger-chip" data-action="open-lite">' +
                '<span class="ext-trigger-chip-text mono tech-ltr" data-tech-field="1" dir="ltr">' +
                  escapeHtml(spText) +
                '</span>' +
                Icons.svgMarkup('chevronDown', 14) +
              '</button>' +
            '</div>' +
          '</div>';
      } else {
        var activeGrp = getActiveExitGroup();
        var exitChipText = activeGrp
          ? (activeGrp.name + ' · ' + tr('exit.groupNodes', { count: (activeGrp.node_ids || []).length }))
          : (formatNodeDisplay(node) + ' · ' + formatLatencyMs(node.rttMs));
        middleRowHtml =
          '<div class="ext-row">' +
            '<span class="ext-row-label">' + escapeHtml(tr('row.exit')) + '</span>' +
            '<div class="ext-row-value">' +
              '<button type="button" class="ext-trigger-chip" data-action="open-exit" data-active-group="' + escapeHtml(activeGrp ? activeGrp.group_id : '') + '">' +
                '<span class="ext-trigger-chip-text tabular-nums">' +
                  escapeHtml(exitChipText) +
                '</span>' +
                Icons.svgMarkup('chevronDown', 14) +
              '</button>' +
            '</div>' +
          '</div>';
      }

      var siteRuleBtnHtml = !isLite
        ? '<button type="button" class="ext-heal-btn" data-action="open-site-rule" title="' + escapeHtml(tr('siteRule.popoverTitle')) + '">' +
            Icons.svgMarkup('sliders', 12) +
            '<span>' + escapeHtml(tr('siteRule.btn')) + '</span>' +
          '</button>'
        : '';

      var healBtnHtml = !isLite
        ? '<button type="button" class="ext-heal-btn" data-action="run-site-heal" title="' + escapeHtml(tr('heal.btnTitle')) + '">' +
            Icons.svgMarkup('heal', 13) +
            '<span>' + escapeHtml(tr('heal.btn')) + '</span>' +
          '</button>'
        : '';

      var tabRowRightHtml = state.firefoxTabRouting && !isLite
        ? '<button type="button" class="ext-trigger-chip" data-action="open-tab-exit">' +
            '<span class="ext-trigger-chip-text">' + escapeHtml(tabExitLabel) + '</span>' +
            Icons.svgMarkup('chevronDown', 14) +
          '</button>' + siteRuleBtnHtml + healBtnHtml
        : '<span class="ext-row-text mono tech-ltr" data-tech-field="1" dir="ltr">' +
            escapeHtml(state.activeTabHost) +
          '</span>' + siteRuleBtnHtml + healBtnHtml;

      var tabRowLabel = state.firefoxTabRouting && !isLite
        ? tr('row.tabExit')
        : tr('row.currentTab');

      var meshPeers = Array.isArray(state.meshPeers) ? state.meshPeers : [];
      var activeMeshCount = 0;
      var mPeerIdx;
      for (mPeerIdx = 0; mPeerIdx < meshPeers.length; mPeerIdx += 1) {
        var mpTruth = normalizeTruth(meshPeers[mPeerIdx].link_truth);
        if (mpTruth === 'direct_verified' || mpTruth === 'relayed_verified') {
          activeMeshCount += 1;
        }
      }
      var meshTruth = normalizeTruth(state.meshStatus && state.meshStatus.overall_truth);
      var meshTone = meshTruthTone(meshTruth);
      var meshRowHtml;
      if (isLite || meshPeers.length === 0) {
        meshRowHtml =
          '<div class="ext-row" data-role="ext-mesh-row" data-mesh-empty="1">' +
            '<span class="ext-row-label">' + escapeHtml(tr('mesh.rowLabel')) + '</span>' +
            '<div class="ext-row-value">' +
              '<span class="ext-row-text ext-row-muted" data-mesh-truth="pending_verify" data-truth-green="false">' + escapeHtml(tr('mesh.empty')) + '</span>' +
            '</div>' +
          '</div>';
      } else {
        var meshChipLabel = state.activeTabMeshPeer
          ? state.activeTabMeshPeer.hostname
          : (tr('mesh.truth.' + meshTruth) + ' · ' + (activeMeshCount > 0 ? activeMeshCount : meshPeers.length));
        meshRowHtml =
          '<div class="ext-row" data-role="ext-mesh-row">' +
            '<span class="ext-row-label">' + escapeHtml(tr('mesh.rowLabel')) + '</span>' +
            '<div class="ext-row-value">' +
              '<button type="button" class="ext-trigger-chip" data-action="open-mesh" data-mesh-truth="' + escapeHtml(meshTruth) + '" data-truth-green="' + (meshTone === 'success' ? 'true' : 'false') + '">' +
                '<span class="ext-status-dot' + toneDotClass(meshTone) + '" aria-hidden="true"></span>' +
                '<span class="ext-trigger-chip-text tabular-nums">' + escapeHtml(meshChipLabel) + '</span>' +
                Icons.svgMarkup('chevronDown', 14) +
              '</button>' +
            '</div>' +
          '</div>';
      }

      var healStripHtml = '';
      if (!isLite && state.healReport) {
        var hs = normalizeTruth(state.healReport.state);
        var hTone = healTruthTone(hs);
        var hDetail = '';
        if (state.healReport.winning_candidate) {
          hDetail = formatFriendlyNodeName(state.healReport.winning_candidate) + (typeof state.healReport.verified_rtt_ms === 'number' ? ' · ' + state.healReport.verified_rtt_ms + ' ms' : '');
        } else if (state.healReport.captive_portal_allowed_domain) {
          hDetail = state.healReport.captive_portal_allowed_domain;
        } else {
          hDetail = state.healReport.target || state.activeTabHost;
        }
        healStripHtml =
          '<div class="ext-heal-strip" data-role="ext-heal-strip" data-heal-truth="' + escapeHtml(hs) + '" data-truth-green="' + (hTone === 'success' ? 'true' : 'false') + '">' +
            '<div class="ext-heal-strip-main">' +
              '<span class="ext-truth-pill' + tonePillClass(hTone) + '" data-role="ext-heal-truth" data-heal-truth="' + escapeHtml(hs) + '" data-truth-green="' + (hTone === 'success' ? 'true' : 'false') + '">' + escapeHtml(tr('heal.state.' + hs)) + '</span>' +
              '<span class="ext-row-text mono tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(hDetail) + '</span>' +
            '</div>' +
            '<button type="button" class="ext-icon-btn" data-action="dismiss-heal" aria-label="Dismiss">' + Icons.svgMarkup('close', 13) + '</button>' +
          '</div>';
      }

      var liquidRowHtml;
      if (isLite) {
        liquidRowHtml =
          '<div class="ext-row" data-role="ext-liquid-row" data-liquid-lite="1">' +
            '<span class="ext-row-label">' + escapeHtml(tr('liquid.rowLabel')) + '</span>' +
            '<div class="ext-row-value">' +
              '<span class="ext-row-text ext-row-muted" data-role="ext-liquid-truth" data-liquid-truth="lite" data-truth-green="false">' +
                escapeHtml(tr('liquid.liteFallback')) +
              '</span>' +
            '</div>' +
          '</div>';
      } else {
        var lr = state.liquidRoute;
        var lKind = lr ? normalizeLiquidKind(lr.selected_kind) : 'unreachable';
        var lTruth = lr ? normalizeTruth(lr.end_state_truth) : 'unreachable';
        var lTone = (lr && lKind !== 'unreachable') ? liquidTruthTone(lTruth) : (lr ? 'danger' : 'neutral');
        var lRtt = (lr && typeof lr.estimated_rtt_ms === 'number' && lr.estimated_rtt_ms > 0) ? formatLatencyMs(lr.estimated_rtt_ms) : '';
        var lJitterAttr = (lr && typeof lr.estimated_jitter_ms === 'number') ? String(lr.estimated_jitter_ms) : '';
        var lHopsAttr = (lr && Array.isArray(lr.hops)) ? String(lr.hops.length) : '0';
        var lBadgeText = lr ? tr('liquid.truth.' + lTruth) : tr('mesh.truth.pending_verify');
        var lKindText = lr ? tr('liquid.kind.' + lKind) : tr('mesh.truth.pending_verify');
        liquidRowHtml =
          '<div class="ext-row" data-role="ext-liquid-row">' +
            '<span class="ext-row-label">' + escapeHtml(tr('liquid.rowLabel')) + '</span>' +
            '<div class="ext-row-value">' +
              '<span class="ext-truth-pill' + tonePillClass(lTone) + '" data-role="ext-liquid-truth" data-liquid-kind="' + escapeHtml(lKind) + '" data-liquid-truth="' + escapeHtml(lTruth) + '" data-liquid-hops="' + escapeHtml(lHopsAttr) + '" data-liquid-jitter-ms="' + escapeHtml(lJitterAttr) + '" data-truth-green="' + (lTone === 'success' ? 'true' : 'false') + '">' +
                escapeHtml(lKindText) +
              '</span>' +
              (lRtt
                ? '<span class="ext-row-text mono tabular-nums tech-ltr" data-role="ext-liquid-rtt" data-tech-field="1" dir="ltr">' + escapeHtml(lRtt) + '</span>'
                : '<span class="ext-row-text ext-row-muted">' + escapeHtml(lBadgeText) + '</span>') +
              '<button type="button" class="ext-pair-btn" data-action="open-pair" title="' + escapeHtml(tr('pair.popoverTitle')) + '">' +
                Icons.svgMarkup('qr', 12) +
                '<span>' + escapeHtml(tr('liquid.pairBtn')) + '</span>' +
              '</button>' +
            '</div>' +
          '</div>';
      }

      var thirdRowHtml = isLite
        ? '<div class="ext-row">' +
            '<span class="ext-row-label">' + escapeHtml(tr('row.leases')) + '</span>' +
            '<div class="ext-row-value"><span class="ext-row-text ext-row-muted">' + escapeHtml(tr('leases.none')) + '</span></div>' +
          '</div>'
        : '<div class="ext-row">' +
            '<span class="ext-row-label">' + escapeHtml(tr('row.leases')) + '</span>' +
            '<div class="ext-row-value">' + leaseValueHtml + '</div>' +
          '</div>';

      var heroTitle = isLite
        ? (state.standaloneProxy.scheme.toUpperCase() + ' ' + state.standaloneProxy.port)
        : formatNodeCity(node);
      var heroMeta = isLite
        ? '<span class="mono tech-ltr" data-tech-field="1" dir="ltr">' +
            escapeHtml(state.standaloneProxy.host + ':' + state.standaloneProxy.port) +
          '</span>'
        : '<span class="tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(formatLatencyMs(node.rttMs)) + '</span>' +
          '<span>·</span>' +
          '<span class="tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(protoLabel) + '</span>';

      var modes = ['rule', 'global'];
      var segBtns = '';
      var mIdx;
      for (mIdx = 0; mIdx < modes.length; mIdx += 1) {
        var m = modes[mIdx];
        var activeCls = state.routingMode === m ? ' is-active' : '';
        segBtns +=
          '<button type="button" class="ext-mode-btn' + activeCls + '" data-action="set-mode" data-mode="' + m + '" aria-pressed="' + (state.routingMode === m ? 'true' : 'false') + '">' +
            escapeHtml(tr('mode.' + m)) +
          '</button>';
      }

      rootEl.innerHTML =
        '<header class="ext-topbar">' +
          '<div class="ext-brand-group">' +
            '<button type="button" class="ext-brand-mark flx-brand-trigger" data-action="play-brand-motion" aria-label="flx">' + Icons.svgMarkup('brand', 22) + '<span>flx</span></button>' +
            '<span class="ext-status-dot' + statusDotClass + '" aria-hidden="true"></span>' +
            '<span class="ext-status-text">' + escapeHtml(statusLabel) + '</span>' +
          '</div>' +
          '<div class="ext-utility-group">' +
            preemptHtml +
            (!isLite
              ? '<button type="button" class="ext-icon-btn" data-action="hot-recover" aria-label="' + escapeHtml(tr('recover.btnTitle')) + '" title="' + escapeHtml(tr('recover.btnTitle')) + '">' +
                  Icons.svgMarkup('refresh', 15) +
                '</button>'
              : '') +
            '<button type="button" class="ext-icon-btn" data-action="open-lang" aria-label="' + escapeHtml(tr('lang.label')) + '">' +
              Icons.svgMarkup('languages', 16) +
            '</button>' +
            '<button type="button" class="ext-icon-btn" data-action="open-theme" aria-label="' + escapeHtml(tr('theme.label')) + '">' +
              Icons.svgMarkup(resolveColorScheme(resolveTheme()) === 'dark' ? 'moon' : 'sun', 16) +
            '</button>' +
          '</div>' +
        '</header>' +
        '<section class="ext-primary-stage">' +
          '<div class="ext-hero-row">' +
            '<div class="ext-hero-info">' +
              '<div class="ext-hero-title-line">' +
                '<span class="ext-iso-pill tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(isLite ? 'PRX' : node.iso) + '</span>' +
                '<h1 class="ext-hero-title">' + escapeHtml(heroTitle) + '</h1>' +
              '</div>' +
              '<div class="ext-hero-meta">' + heroMeta + '</div>' +
            '</div>' +
            '<button type="button" class="ext-power-cta' + (state.enabled ? ' is-on' : '') + '" data-action="toggle-power" aria-label="' + escapeHtml(state.enabled ? tr('cta.disconnect') : tr('cta.connect')) + '">' +
              Icons.svgMarkup('power', 20) +
            '</button>' +
          '</div>' +
          '<div class="ext-mode-seg" role="group" aria-label="' + escapeHtml(tr('mode.rule')) + '">' +
            segBtns +
          '</div>' +
          liteBannerHtml +
          healStripHtml +
        '</section>' +
        '<section class="ext-rows">' +
          '<div class="ext-row">' +
            '<span class="ext-row-label">' + escapeHtml(tabRowLabel) + '</span>' +
            '<div class="ext-row-value">' + tabRowRightHtml + '</div>' +
          '</div>' +
          middleRowHtml +
          liquidRowHtml +
          meshRowHtml +
          thirdRowHtml +
        '</section>' +
        '<footer class="ext-footer" data-role="envelope-verdict">' +
          escapeHtml(computeFooterText()) +
        '</footer>';

      return true;
    }

    function renderPopover() {
      var sig = JSON.stringify({
        p: state.activePopover,
        l: state.localePref,
        q: state.langSearch,
        tm: state.themeMode,
        so: state.selectedOutbound,
        te: state.activeTabExit,
        amp: state.activeTabMeshPeer,
        mp: state.meshPeers.length,
        sp: state.standaloneProxy,
        pm: state.pairMeta,
        st: state.siteRuleTest,
        srt: state.siteRuleTarget,
        cm: state.connectionMode,
        et: state.exitPopoverTab,
        ag: state.activeExitGroupId,
        og: state.outboundGroups.length
      });
      if (sig === lastPopoverSignature) {
        return false;
      }
      lastPopoverSignature = sig;

      if (!state.activePopover) {
        popoverEl.hidden = true;
        popoverEl.innerHTML = '';
        return true;
      }

      popoverEl.hidden = false;
      var bodyHtml = '';
      var title = '';
      var searchHtml = '';

      if (state.activePopover === 'lang') {
        title = tr('lang.label');
        searchHtml =
          '<div class="ext-popover-search-wrap">' +
            Icons.svgMarkup('search', 15) +
            '<input type="text" class="ext-popover-search" id="ext-lang-search" value="' + escapeHtml(state.langSearch) + '" placeholder="' + escapeHtml(tr('lang.searchPlaceholder')) + '" autocomplete="off">' +
          '</div>';

        var sysCode = I18n.detectSystemLocale();
        var sysEntry = I18n.findLanguageEntry(sysCode);
        var sysEndonym = sysEntry ? sysEntry.endonym : 'English';
        var sysSelected = state.localePref === 'system' ? ' is-selected' : '';
        bodyHtml +=
          '<button type="button" class="ext-popover-opt' + sysSelected + '" data-action="pick-lang" data-opt-id="system">' +
            '<span class="ext-popover-opt-main"><span class="ext-popover-opt-title">' +
              escapeHtml(tr('lang.followSystem', { detected: sysEndonym })) +
            '</span></span>' +
            (state.localePref === 'system' ? Icons.svgMarkup('check', 15) : '') +
          '</button>';

        var matches = I18n.searchLanguages(state.langSearch);
        var i;
        for (i = 0; i < matches.length; i += 1) {
          var item = matches[i];
          var isSel = state.localePref === item.code ? ' is-selected' : '';
          bodyHtml +=
            '<button type="button" class="ext-popover-opt' + isSel + '" data-action="pick-lang" data-opt-id="' + escapeHtml(item.code) + '">' +
              '<span class="ext-popover-opt-main">' +
                '<span class="ext-popover-opt-title" dir="' + item.dir + '">' + escapeHtml(item.endonym) + '</span>' +
              '</span>' +
              '<span class="ext-popover-opt-sub">' + escapeHtml(item.builtin ? tr('lang.builtinTag') : item.englishName) + '</span>' +
            '</button>';
        }
      } else if (state.activePopover === 'theme') {
        title = tr('theme.label');
        bodyHtml = '<div class="ext-theme-grid">';
        var j;
        for (j = 0; j < THEME_MODES.length; j += 1) {
          var tmId = THEME_MODES[j];
          var tSel = state.themeMode === tmId ? ' is-selected' : '';
          var swatchHtml = tmId === 'system'
            ? Icons.svgMarkup('monitor', 18)
            : '<span class="ext-theme-swatch is-' + tmId + '" aria-hidden="true"><span class="ext-theme-swatch-dot"></span></span>';
          bodyHtml +=
            '<button type="button" class="ext-theme-opt' + tSel + '" data-action="pick-theme" data-theme-id="' + tmId + '">' +
              swatchHtml +
              '<span class="ext-theme-opt-label">' + escapeHtml(tr('theme.' + tmId)) + '</span>' +
            '</button>';
        }
        bodyHtml += '</div>';
      } else if (state.activePopover === 'exit') {
        title = tr('exit.popoverTitle');
        var curExitTab = state.exitPopoverTab === 'groups' ? 'groups' : 'default';
        bodyHtml +=
          '<div class="ext-seg-neutral" role="group" data-role="ext-exit-tab-seg">' +
            '<button type="button" class="ext-seg-nbtn' + (curExitTab === 'default' ? ' is-selected' : '') + '" data-action="set-exit-tab" data-exit-tab="default" aria-pressed="' + (curExitTab === 'default' ? 'true' : 'false') + '">' +
              escapeHtml(tr('exit.tabDefault')) +
            '</button>' +
            '<button type="button" class="ext-seg-nbtn' + (curExitTab === 'groups' ? ' is-selected' : '') + '" data-action="set-exit-tab" data-exit-tab="groups" aria-pressed="' + (curExitTab === 'groups' ? 'true' : 'false') + '">' +
              escapeHtml(tr('exit.tabGroups')) +
            '</button>' +
          '</div>';
        if (curExitTab === 'groups') {
          if (state.outboundGroups.length === 0) {
            bodyHtml += '<div class="ext-popover-hint">' + escapeHtml(tr('exit.groupsEmpty')) + '</div>';
          } else {
            var gi;
            for (gi = 0; gi < state.outboundGroups.length; gi += 1) {
              var grp = state.outboundGroups[gi];
              var gSel = state.activeExitGroupId === grp.group_id ? ' is-selected' : '';
              var gBound = state.siteRuleTarget === ('group:' + grp.group_id) ? ' is-bound' : '';
              var gNodesLen = Array.isArray(grp.node_ids) ? grp.node_ids.length : 0;
              var gSub = tr('exit.groupNodes', { count: gNodesLen }) + (grp.outage_policy === 'strict_hold' ? ' · ' + tr('exit.strictHold') : '');
              bodyHtml +=
                '<div class="ext-grp-row" data-role="ext-group-row" data-group-id="' + escapeHtml(grp.group_id) + '">' +
                  '<button type="button" class="ext-popover-opt' + gSel + '" data-action="pick-exit-group" data-group-id="' + escapeHtml(grp.group_id) + '">' +
                    '<span class="ext-popover-opt-main">' +
                      '<span class="ext-status-dot' + (grp.enabled ? ' is-connected' : '') + '" aria-hidden="true"></span>' +
                      '<span class="ext-popover-opt-title">' + escapeHtml(grp.name || grp.group_id) + '</span>' +
                    '</span>' +
                    '<span class="ext-popover-opt-sub tabular-nums">' + escapeHtml(gSub) + '</span>' +
                  '</button>' +
                  '<button type="button" class="ext-grp-bind-btn' + gBound + '" data-action="bind-site-group" data-group-id="' + escapeHtml(grp.group_id) + '">' +
                    escapeHtml(tr('exit.bindSite')) +
                  '</button>' +
                '</div>';
            }
          }
        } else {
          var k;
          for (k = 0; k < state.nodes.length; k += 1) {
            var n = state.nodes[k];
            var nSel = (!state.activeExitGroupId && state.selectedOutbound === n.name) ? ' is-selected' : '';
            bodyHtml +=
              '<button type="button" class="ext-popover-opt' + nSel + '" data-action="pick-exit" data-node="' + escapeHtml(n.name) + '">' +
                '<span class="ext-popover-opt-main">' +
                  '<span class="ext-iso-pill tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(n.iso) + '</span>' +
                  '<span class="ext-popover-opt-title">' + escapeHtml(formatNodeCity(n)) + '</span>' +
                '</span>' +
                '<span class="ext-popover-opt-sub mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(formatLatencyMs(n.rttMs)) + '</span>' +
              '</button>';
          }
        }
      } else if (state.activePopover === 'tab-exit') {
        title = tr('tabExit.popoverTitle');
        bodyHtml += '<div class="ext-popover-hint">' + escapeHtml(tr('tabExit.hint')) + '</div>';
        var baseOpts = [
          { id: 'global', iso: 'GL', label: tr('tab.followGlobal') },
          { id: 'direct', iso: 'LO', label: tr('tab.directSite') }
        ];
        var bIdx;
        for (bIdx = 0; bIdx < baseOpts.length; bIdx += 1) {
          var bo = baseOpts[bIdx];
          var bSel = state.activeTabExit === bo.id ? ' is-selected' : '';
          bodyHtml +=
            '<button type="button" class="ext-popover-opt' + bSel + '" data-action="pick-tab-exit" data-node="' + bo.id + '">' +
              '<span class="ext-popover-opt-main">' +
                '<span class="ext-iso-pill tech-ltr" data-tech-field="1" dir="ltr">' + bo.iso + '</span>' +
                '<span class="ext-popover-opt-title">' + escapeHtml(bo.label) + '</span>' +
              '</span>' +
              (state.activeTabExit === bo.id ? Icons.svgMarkup('check', 15) : '') +
            '</button>';
        }
        var cIdx;
        for (cIdx = 0; cIdx < state.nodes.length; cIdx += 1) {
          var cn = state.nodes[cIdx];
          var cSel = state.activeTabExit === cn.name ? ' is-selected' : '';
          bodyHtml +=
            '<button type="button" class="ext-popover-opt' + cSel + '" data-action="pick-tab-exit" data-node="' + escapeHtml(cn.name) + '">' +
              '<span class="ext-popover-opt-main">' +
                '<span class="ext-iso-pill tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(cn.iso) + '</span>' +
                '<span class="ext-popover-opt-title">' + escapeHtml(formatNodeCity(cn)) + '</span>' +
              '</span>' +
              '<span class="ext-popover-opt-sub mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(formatLatencyMs(cn.rttMs)) + '</span>' +
            '</button>';
        }
      } else if (state.activePopover === 'mesh') {
        title = tr('mesh.popoverTitle');
        bodyHtml += '<div class="ext-popover-hint">' + escapeHtml(tr('mesh.popoverHint')) + '</div>';
        var glSel = !state.activeTabMeshPeer ? ' is-selected' : '';
        bodyHtml +=
          '<button type="button" class="ext-popover-opt' + glSel + '" data-action="pick-mesh-peer" data-peer-id="">' +
            '<span class="ext-popover-opt-main">' +
              '<span class="ext-iso-pill tech-ltr" data-tech-field="1" dir="ltr">GL</span>' +
              '<span class="ext-popover-opt-title">' + escapeHtml(tr('tab.followGlobal')) + '</span>' +
            '</span>' +
            (!state.activeTabMeshPeer ? Icons.svgMarkup('check', 15) : '') +
          '</button>';
        var exitPeerId = (state.meshStatus && state.meshStatus.exit_node && state.meshStatus.exit_node.peer_id) || '';
        var pIdx;
        for (pIdx = 0; pIdx < state.meshPeers.length; pIdx += 1) {
          var peer = state.meshPeers[pIdx];
          var pident = peer.identity || {};
          var pid = pident.node_id || '';
          var phost = pident.hostname || pid;
          var pTruth = normalizeTruth(peer.link_truth);
          var pTone = meshTruthTone(pTruth);
          var isExit = Boolean(exitPeerId && exitPeerId === pid);
          var pSel = (state.activeTabMeshPeer && state.activeTabMeshPeer.node_id === pid) ? ' is-selected' : '';
          bodyHtml +=
            '<button type="button" class="ext-popover-opt' + pSel + '" data-action="pick-mesh-peer" data-peer-id="' + escapeHtml(pid) + '" data-peer-host="' + escapeHtml(phost) + '">' +
              '<span class="ext-popover-opt-main">' +
                '<span class="ext-status-dot' + toneDotClass(pTone) + '" aria-hidden="true"></span>' +
                '<span class="ext-popover-opt-title">' + escapeHtml(phost) + (isExit ? ' · ' + escapeHtml(tr('mesh.exitTag')) : '') + '</span>' +
              '</span>' +
              '<span class="ext-popover-opt-sub mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' +
                escapeHtml(tr('mesh.truth.' + pTruth) + (typeof peer.last_rtt_ms === 'number' ? ' · ' + peer.last_rtt_ms + ' ms' : '')) +
              '</span>' +
            '</button>';
        }
      } else if (state.activePopover === 'lite') {
        title = tr('row.standaloneProxy');
        bodyHtml =
          '<div class="ext-lite-form">' +
            '<div class="ext-field">' +
              '<span class="ext-field-label">' + escapeHtml(tr('lite.scheme')) + '</span>' +
              '<div class="ext-scheme-seg">' +
                '<button type="button" class="ext-scheme-btn' + (state.standaloneProxy.scheme === 'socks5' ? ' is-selected' : '') + '" data-action="set-lite-scheme" data-scheme="socks5">SOCKS5</button>' +
                '<button type="button" class="ext-scheme-btn' + (state.standaloneProxy.scheme === 'http' ? ' is-selected' : '') + '" data-action="set-lite-scheme" data-scheme="http">HTTP</button>' +
              '</div>' +
            '</div>' +
            '<div class="ext-field-row">' +
              '<label class="ext-field">' +
                '<span class="ext-field-label">' + escapeHtml(tr('lite.host')) + '</span>' +
                '<input type="text" class="ext-input mono tech-ltr" data-tech-field="1" dir="ltr" id="ext-lite-host" value="' + escapeHtml(state.standaloneProxy.host) + '">' +
              '</label>' +
              '<label class="ext-field">' +
                '<span class="ext-field-label">' + escapeHtml(tr('lite.port')) + '</span>' +
                '<input type="text" class="ext-input mono tech-ltr" data-tech-field="1" dir="ltr" id="ext-lite-port" value="' + escapeHtml(state.standaloneProxy.port) + '">' +
              '</label>' +
            '</div>' +
            '<div class="ext-popover-hint">' + escapeHtml(tr('lite.autoSave')) + '</div>' +
          '</div>';
      } else if (state.activePopover === 'pair') {
        title = tr('pair.popoverTitle');
        if (state.connectionMode === 'lite') {
          bodyHtml =
            '<div class="ext-pair-panel">' +
              '<div class="ext-popover-hint">' + escapeHtml(tr('pair.liteUnavailable')) + '</div>' +
              '<button type="button" class="ext-pair-secondary" data-action="reconnect">' +
                escapeHtml(tr('lite.connect')) +
              '</button>' +
            '</div>';
        } else if (state.pairMeta) {
          var fpFull = String(state.pairMeta.token_fingerprint_sha256 || '');
          var fpShort = fpFull ? ('fp:' + fpFull.slice(0, 16)) : 'fp:—';
          var routingTag = String(state.pairMeta.routing_tag || '');
          var routingTagShort = routingTag ? routingTag.slice(0, 16) : '—';
          var relayText = String(state.pairMeta.relay_url || '');
          var nowSecs = Math.floor(Date.now() / 1000);
          var expSecs = typeof state.pairMeta.expires_at === 'number' ? state.pairMeta.expires_at : 0;
          var ttlFallback = typeof state.pairMeta.ttl_secs === 'number' ? state.pairMeta.ttl_secs : 300;
          var remSecs = expSecs > nowSecs ? (expSecs - nowSecs) : ttlFallback;
          var ttlLabel = remSecs + 's';
          var domainSepPillCls = state.pairMeta.auth_domain_separated ? ' is-success' : ' is-amber';
          bodyHtml =
            '<div class="ext-pair-panel" data-role="ext-pair-panel">' +
              '<div class="ext-popover-hint">' + escapeHtml(tr('pair.hint')) + '</div>' +
              '<div class="ext-pair-card">' +
                '<div class="ext-pair-meta-row">' +
                  '<span class="ext-truth-pill' + domainSepPillCls + '" data-role="ext-pair-domain-sep" data-auth-domain-separated="' + (state.pairMeta.auth_domain_separated ? 'true' : 'false') + '">' + escapeHtml(tr('pair.ready')) + '</span>' +
                  '<span class="mono tabular-nums tech-ltr" data-role="ext-pair-ttl" data-expires-at="' + escapeHtml(String(expSecs)) + '" data-tech-field="1" dir="ltr">' + escapeHtml(ttlLabel) + '</span>' +
                '</div>' +
                '<div class="ext-pair-meta-row">' +
                  '<span class="ext-row-label">' + escapeHtml(tr('pair.fingerprint')) + '</span>' +
                  '<span class="mono tech-ltr" data-role="ext-pair-fp" data-tech-field="1" dir="ltr">' + escapeHtml(fpShort) + '</span>' +
                '</div>' +
                '<div class="ext-pair-meta-row">' +
                  '<span class="ext-row-label">' + escapeHtml(tr('pair.routingTag')) + '</span>' +
                  '<span class="mono tech-ltr" data-role="ext-pair-routing-tag" data-tech-field="1" dir="ltr">' + escapeHtml(routingTagShort) + '</span>' +
                '</div>' +
                '<div class="ext-pair-meta-row">' +
                  '<span class="ext-row-label">' + escapeHtml(tr('pair.relay')) + '</span>' +
                  '<span class="mono tech-ltr" data-role="ext-pair-relay" data-tech-field="1" dir="ltr">' + escapeHtml(relayText) + '</span>' +
                '</div>' +
              '</div>' +
              '<div class="ext-pair-actions">' +
                '<button type="button" class="ext-pair-cta" data-action="copy-pair">' +
                  Icons.svgMarkup('copy', 13) +
                  '<span>' + escapeHtml(state.pairMeta.copied ? tr('pair.copied') : tr('pair.copy')) + '</span>' +
                '</button>' +
                '<button type="button" class="ext-pair-secondary" data-action="create-pair">' +
                  escapeHtml(tr('pair.regenerate')) +
                '</button>' +
              '</div>' +
            '</div>';
        } else {
          bodyHtml =
            '<div class="ext-pair-panel" data-role="ext-pair-panel">' +
              '<div class="ext-popover-hint">' + escapeHtml(tr('pair.hint')) + '</div>' +
              '<button type="button" class="ext-pair-cta" data-action="create-pair">' +
                Icons.svgMarkup('qr', 14) +
                '<span>' + escapeHtml(tr('pair.generate')) + '</span>' +
              '</button>' +
            '</div>';
        }
      } else if (state.activePopover === 'site-rule') {
        title = tr('siteRule.popoverTitle');
        var quickTargets = [
          { outbound: 'auto:US', label: tr('siteRule.us') },
          { outbound: 'auto:JP', label: tr('siteRule.jp') },
          { outbound: 'auto:HK', label: tr('siteRule.hk') },
          { outbound: 'direct', label: tr('siteRule.direct') }
        ];
        var qBtns = '';
        var qi;
        for (qi = 0; qi < quickTargets.length; qi += 1) {
          var qt = quickTargets[qi];
          var isCur = state.siteRuleTarget === qt.outbound ? ' is-active' : '';
          qBtns +=
            '<button type="button" class="ext-quick-rule-btn' + isCur + '" data-action="quick-site-rule" data-outbound="' + escapeHtml(qt.outbound) + '">' +
              escapeHtml(qt.label) +
            '</button>';
        }
        var testCardHtml = '';
        if (state.siteRuleTest) {
          var rt = state.siteRuleTest;
          var rtTone = rt.fail_closed ? ' is-amber' : ' is-success';
          var layerCode = rt.matched_layer || 'global_default';
          var layerTone = layerCode === 'anti_self_lockout' ? ' is-amber'
            : (layerCode === 'node_policy' ? ' is-accent'
              : (layerCode === 'user_rule' ? ' is-success' : ''));
          testCardHtml =
            '<div class="ext-pair-card" data-role="ext-rule-test-card">' +
              '<div class="ext-pair-meta-row">' +
                '<span class="ext-row-label">' + escapeHtml(tr('siteRule.layerLabel')) + '</span>' +
                '<span class="ext-truth-pill' + layerTone + '" data-role="ext-rule-layer" data-matched-layer="' + escapeHtml(layerCode) + '">' + escapeHtml(tr('siteRule.layer.' + layerCode)) + '</span>' +
              '</div>' +
              '<div class="ext-pair-meta-row">' +
                '<span class="ext-row-label">' + escapeHtml(tr('siteRule.matched')) + '</span>' +
                '<span class="ext-truth-pill' + rtTone + '" data-role="ext-rule-policy">' + escapeHtml(rt.fail_closed ? tr('siteRule.failClosed') : (rt.target_policy || 'direct')) + '</span>' +
              '</div>' +
              '<div class="ext-pair-meta-row">' +
                '<span class="ext-row-label">' + escapeHtml(tr('siteRule.resolved')) + '</span>' +
                '<span class="mono tech-ltr" data-role="ext-rule-resolved" data-tech-field="1" dir="ltr">' + escapeHtml(rt.resolved_outbound || rt.target_policy || 'direct') + '</span>' +
              '</div>' +
            '</div>';
        }
        var customGrpBtns = '';
        if (state.outboundGroups.length > 0) {
          var cgi;
          var cgItems = '';
          for (cgi = 0; cgi < state.outboundGroups.length; cgi += 1) {
            var cg = state.outboundGroups[cgi];
            var cgAct = state.siteRuleTarget === ('group:' + cg.group_id) ? ' is-active' : '';
            cgItems +=
              '<button type="button" class="ext-quick-rule-btn' + cgAct + '" data-action="bind-site-group" data-group-id="' + escapeHtml(cg.group_id) + '">' +
                escapeHtml(cg.name || cg.group_id) +
              '</button>';
          }
          customGrpBtns =
            '<div class="ext-popover-hint">' + escapeHtml(tr('siteRule.customGroups')) + '</div>' +
            '<div class="ext-quick-rule-grid" data-role="ext-site-rule-groups">' + cgItems + '</div>';
        }
        bodyHtml =
          '<div class="ext-pair-panel" data-role="ext-site-rule-panel">' +
            '<div class="ext-popover-hint">' + escapeHtml(tr('siteRule.hint')) + '</div>' +
            '<div class="ext-pair-meta-row">' +
              '<span class="ext-row-label">' + escapeHtml(tr('row.currentTab')) + '</span>' +
              '<span class="mono tech-ltr" data-tech-field="1" dir="ltr">' + escapeHtml(state.activeTabHost) + '</span>' +
            '</div>' +
            '<div class="ext-quick-rule-grid">' + qBtns + '</div>' +
            customGrpBtns +
            testCardHtml +
            '<div class="ext-pair-actions">' +
              '<button type="button" class="ext-pair-secondary" data-action="test-site-rule">' + escapeHtml(tr('siteRule.testBtn')) + '</button>' +
              '<button type="button" class="ext-pair-secondary" data-action="hot-recover">' + Icons.svgMarkup('refresh', 13) + '<span>' + escapeHtml(tr('recover.btn')) + '</span></button>' +
            '</div>' +
          '</div>';
      }

      popoverEl.innerHTML =
        '<div class="ext-popover-panel" role="dialog" aria-label="' + escapeHtml(title) + '">' +
          '<div class="ext-popover-head">' +
            '<span class="ext-popover-title">' + escapeHtml(title) + '</span>' +
            '<button type="button" class="ext-icon-btn" data-action="close-popover" aria-label="Close">' +
              Icons.svgMarkup('close', 15) +
            '</button>' +
          '</div>' +
          searchHtml +
          '<div class="ext-popover-body">' + bodyHtml + '</div>' +
        '</div>';

      return true;
    }

    function renderAll() {
      applyThemeAtomic();
      renderMain();
      renderPopover();
    }

    function syncFromDaemon(forceDetails) {
      var loc = activeLocale();
      return rpc.getStatus(loc).then(function (statusEnv) {
        if (!statusEnv.ok && statusEnv.code === 'DAEMON_UNREACHABLE') {
          state.connectionMode = 'lite';
          state.liquidRoute = null;
          state.pairMeta = null;
          ephemeralPairUri = '';
          state.lastEnvelope = statusEnv;
          renderAll();
          return statusEnv;
        }
        state.connectionMode = 'linked';
        state.lastEnvelope = statusEnv;
        var facts = statusEnv.facts || {};
        var prevVersion = state.stateVersion;
        if (typeof facts.state_version === 'number') state.stateVersion = facts.state_version;
        if (facts.mode === 'rule' || facts.mode === 'global' || facts.mode === 'direct') {
          state.routingMode = facts.mode;
        }
        if (typeof facts.selected_outbound === 'string' && facts.selected_outbound && facts.selected_outbound !== 'direct') {
          state.selectedOutbound = facts.selected_outbound;
        }
        if (RpcMod && typeof RpcMod.normalizeL1Summary === 'function' && (facts.l1_summary || facts.l1_observability || facts.multipath_dtn || facts.capture_har || facts.protocol_ladder)) {
          state.l1Summary = RpcMod.normalizeL1Summary(facts);
        }

        if (!forceDetails && prevVersion > 0 && state.stateVersion === prevVersion) {
          renderAll();
          return statusEnv;
        }

        return Promise.all([
          rpc.listNodes(loc),
          rpc.listLeases(loc),
          rpc.listIsolatedProxies(loc),
          rpc.getMeshStatus(loc),
          rpc.listMeshPeers(loc),
          rpc.getLiquidStatus(loc),
          rpc.probeLiquidRoute(state.activeTabHost || 'github.com', 'ControlTunnel', loc),
          rpc.listGroups(loc).catch(function () { return null; })
        ]).then(function (results) {
          var nodesEnv = results[0];
          var leasesEnv = results[1];
          var proxiesEnv = results[2];
          var meshStatusEnv = results[3];
          var meshPeersEnv = results[4];
          var liquidStatusEnv = results[5];
          var liquidRouteEnv = results[6];
          var groupsEnv = results[7];

          if (nodesEnv.ok && nodesEnv.facts && Array.isArray(nodesEnv.facts.nodes)) {
            var enriched = [];
            var i;
            for (i = 0; i < nodesEnv.facts.nodes.length; i += 1) {
              var en = enrichNode(nodesEnv.facts.nodes[i], i);
              if (en) enriched.push(en);
            }
            if (enriched.length > 0) state.nodes = enriched;
          }
          if (leasesEnv.ok && leasesEnv.facts && Array.isArray(leasesEnv.facts.leases)) {
            state.leases = leasesEnv.facts.leases;
          }
          if (proxiesEnv.ok && proxiesEnv.facts && Array.isArray(proxiesEnv.facts.proxies)) {
            state.isolatedProxies = proxiesEnv.facts.proxies;
          }
          if (meshStatusEnv && meshStatusEnv.ok && meshStatusEnv.facts && meshStatusEnv.facts.mesh) {
            state.meshStatus = meshStatusEnv.facts.mesh;
          }
          if (meshPeersEnv && meshPeersEnv.ok && meshPeersEnv.facts && Array.isArray(meshPeersEnv.facts.peers)) {
            state.meshPeers = meshPeersEnv.facts.peers;
          }
          if (liquidStatusEnv && liquidStatusEnv.ok && liquidStatusEnv.facts && liquidStatusEnv.facts.liquid) {
            state.liquidStatus = liquidStatusEnv.facts.liquid;
          }
          if (liquidRouteEnv && liquidRouteEnv.ok && liquidRouteEnv.facts && liquidRouteEnv.facts.decision) {
            state.liquidRoute = liquidRouteEnv.facts.decision;
          }
          if (groupsEnv && groupsEnv.ok && groupsEnv.facts && Array.isArray(groupsEnv.facts.groups)) {
            state.outboundGroups = groupsEnv.facts.groups;
          }
          renderAll();
          return statusEnv;
        });
      });
    }

    function runSiteHeal(customTarget) {
      var targetHost = customTarget || (state.activeTabHost ? (state.activeTabHost.indexOf(':') !== -1 ? state.activeTabHost : state.activeTabHost + ':443') : 'github.com:443');
      return rpc.runHeal(targetHost, { reason: 'popup site self-heal' }, activeLocale()).then(function (env) {
        state.lastEnvelope = redactEnvelopeForState(env);
        if (env.ok && env.facts && env.facts.report) {
          state.healReport = env.facts.report;
        }
        renderMain();
        return env;
      });
    }

    function testActiveSiteRule(customTarget) {
      if (state.connectionMode === 'lite') {
        state.siteRuleTest = null;
        renderPopover();
        return Promise.resolve(null);
      }
      var rawTarget = customTarget || state.activeTabHost || 'github.com';
      var target = RpcMod.formatRuleTestTarget(rawTarget);
      return rpc.testRule(target, null, activeLocale()).then(function (env) {
        state.lastEnvelope = redactEnvelopeForState(env);
        if (env.ok && env.facts) {
          state.siteRuleTest = env.facts;
          state.siteRuleTarget = env.facts.target_policy || '';
        }
        renderAll();
        return env;
      });
    }

    function setQuickSiteRule(outbound, customHost) {
      if (state.connectionMode === 'lite') {
        return Promise.resolve(null);
      }
      var host = String(customHost !== undefined && customHost !== null ? customHost : (state.activeTabHost || 'github.com'));
      var validated = RpcMod.validateBindableSiteTarget(host);
      if (!validated.ok) {
        var invEnv = {
          ok: false,
          code: 'INVALID_ARGUMENT',
          step_id: 'rules.set',
          retryable: false,
          facts: { field: 'domain', reason: validated.reason },
          active_locale: activeLocale(),
          message_key: 'err.invalid_argument',
          params: { field: 'domain' },
          message: validated.error,
          next_action: null,
          diagnostic: validated.error
        };
        state.lastEnvelope = redactEnvelopeForState(invEnv);
        renderAll();
        return Promise.resolve(invEnv);
      }
      var targetOutbound = String(outbound || 'direct').trim();
      return rpc.setDomainRule(host, targetOutbound, {
        reason: 'browser extension 1s quick rule'
      }, activeLocale()).then(function (env) {
        state.lastEnvelope = redactEnvelopeForState(env);
        if (env.ok) {
          if (env.facts && env.facts.node_policies && typeof env.facts.node_policies === 'object') {
            state.nodePolicies = toSafeMap(env.facts.node_policies);
          }
          state.siteRuleTarget = targetOutbound;
          return testActiveSiteRule(host).then(function () { return env; });
        }
        renderAll();
        return env;
      });
    }

    function selectOutboundGroup(groupId) {
      var gid = String(groupId || '').trim();
      var targetGrp = null;
      var i;
      for (i = 0; i < state.outboundGroups.length; i += 1) {
        if (state.outboundGroups[i].group_id === gid) { targetGrp = state.outboundGroups[i]; break; }
      }
      if (!targetGrp) {
        state.activeExitGroupId = '';
        state.activePopover = null;
        renderAll();
        return Promise.resolve(null);
      }
      state.activeExitGroupId = gid;
      state.activePopover = null;
      renderAll();
      if (state.connectionMode !== 'linked') return Promise.resolve(null);
      var primaryNode = (Array.isArray(targetGrp.node_ids) && targetGrp.node_ids[0]) ? targetGrp.node_ids[0] : '';
      var ensureEnabled = targetGrp.enabled ? Promise.resolve(null) : rpc.toggleGroup(gid, true, activeLocale());
      return ensureEnabled.then(function () {
        if (primaryNode) {
          return rpc.selectNode(primaryNode, 'popup outbound group switch', activeLocale());
        }
        return null;
      }).then(function (env) {
        if (env) state.lastEnvelope = redactEnvelopeForState(env);
        renderAll();
        return env;
      });
    }

    function bindActiveSiteToGroup(groupId, customHost) {
      if (state.connectionMode === 'lite') return Promise.resolve(null);
      var gid = String(groupId || '').trim();
      if (!gid) return Promise.resolve(null);
      var host = String(customHost !== undefined && customHost !== null ? customHost : (state.activeTabHost || 'github.com'));
      var validated = RpcMod.validateBindableSiteTarget(host);
      if (!validated.ok) {
        var invEnv = {
          ok: false,
          code: 'INVALID_ARGUMENT',
          step_id: 'group.upsert',
          retryable: false,
          facts: { field: 'domain', reason: validated.reason },
          active_locale: activeLocale(),
          message_key: 'err.invalid_argument',
          params: { field: 'domain' },
          message: validated.error,
          next_action: null,
          diagnostic: validated.error
        };
        state.lastEnvelope = redactEnvelopeForState(invEnv);
        renderAll();
        return Promise.resolve(invEnv);
      }
      var targetGrp = null;
      var i;
      for (i = 0; i < state.outboundGroups.length; i += 1) {
        if (state.outboundGroups[i].group_id === gid) { targetGrp = state.outboundGroups[i]; break; }
      }
      return rpc.bindSiteToGroup(host, gid, targetGrp ? { group: targetGrp } : {}, activeLocale()).then(function (env) {
        state.lastEnvelope = redactEnvelopeForState(env);
        if (env.ok) {
          if (env.facts && env.facts.group) {
            var updated = env.facts.group;
            var replaced = false;
            var j;
            for (j = 0; j < state.outboundGroups.length; j += 1) {
              if (state.outboundGroups[j].group_id === updated.group_id) {
                state.outboundGroups[j] = updated;
                replaced = true;
                break;
              }
            }
            if (!replaced) state.outboundGroups.push(updated);
          }
          state.siteRuleTarget = 'group:' + gid;
          renderAll();
          return env;
        }
        renderAll();
        return env;
      });
    }

    function runNetworkRecover(reason) {
      if (state.connectionMode === 'lite') {
        return Promise.resolve(null);
      }
      var r = String(reason || 'manual').trim() || 'manual';
      return rpc.recoverNetwork(r, activeLocale()).then(function (env) {
        state.lastEnvelope = redactEnvelopeForState(env);
        if (env.ok && env.facts) {
          state.recoverReport = env.facts;
        }
        renderAll();
        return env;
      });
    }

    function probeLiquidRoute(customTarget, qosClass) {
      if (state.connectionMode === 'lite') {
        state.liquidRoute = null;
        renderMain();
        return Promise.resolve(null);
      }
      var targetHost = customTarget || state.activeTabHost || 'github.com';
      return rpc.probeLiquidRoute(targetHost, qosClass || 'ControlTunnel', activeLocale()).then(function (env) {
        state.lastEnvelope = env;
        if (env.ok && env.facts && env.facts.decision) {
          state.liquidRoute = env.facts.decision;
        }
        renderMain();
        return env;
      });
    }

    function clearPairCode() {
      ephemeralPairUri = '';
      state.pairMeta = null;
      state.lastEnvelope = redactEnvelopeForState(state.lastEnvelope);
      renderAll();
    }

    function createPairCode(relayUrl, ttlSecs) {
      if (state.connectionMode === 'lite') {
        ephemeralPairUri = '';
        state.pairMeta = null;
        renderPopover();
        return Promise.resolve(null);
      }
      var targetRelay = (typeof relayUrl === 'string' && relayUrl.trim())
        ? relayUrl.trim()
        : (RpcMod.DEFAULT_RELAY_URL || 'https://relay.flx.example');
      var targetTtl = typeof ttlSecs === 'number' ? ttlSecs : 300;
      return rpc.createPairUri(targetRelay, targetTtl, activeLocale()).then(function (env) {
        var safeEnv = redactEnvelopeForState(env);
        state.lastEnvelope = safeEnv;
        if (env.ok && env.facts && env.facts.uri) {
          /* L-014: store plaintext URI strictly in closure memory only */
          ephemeralPairUri = String(env.facts.uri);
          state.pairMeta = {
            relay_url: env.facts.relay_url || targetRelay,
            token_fingerprint_sha256: env.facts.token_fingerprint_sha256 || '',
            routing_tag: env.facts.routing_tag || '',
            expires_at: typeof env.facts.expires_at === 'number' ? env.facts.expires_at : 0,
            ttl_secs: typeof env.facts.ttl_secs === 'number' ? env.facts.ttl_secs : targetTtl,
            auth_domain_separated: Boolean(env.facts.auth_domain_separated),
            copied: false
          };
        } else {
          ephemeralPairUri = '';
          state.pairMeta = null;
        }
        renderAll();
        return safeEnv;
      });
    }

    function copyEphemeralPairUri() {
      if (!ephemeralPairUri || !state.pairMeta) return false;
      if (root.navigator && root.navigator.clipboard && typeof root.navigator.clipboard.writeText === 'function') {
        try { root.navigator.clipboard.writeText(ephemeralPairUri); } catch (e) {}
      }
      state.pairMeta = Object.assign({}, state.pairMeta, { copied: true });
      renderPopover();
      return true;
    }

    function selectMeshPeer(peerId, peerHost) {
      if (!peerId) {
        state.activeTabMeshPeer = null;
        state.activePopover = null;
        renderAll();
        return Promise.resolve(null);
      }
      var label = peerHost || peerId;
      state.activeTabMeshPeer = { node_id: peerId, hostname: label };
      state.activePopover = null;
      renderAll();
      if (state.connectionMode === 'linked') {
        return rpc.addTempDomainRule(
          state.activeTabHost || 'github.com',
          'mesh:' + peerId,
          900,
          'route active tab via mesh peer',
          activeLocale()
        ).then(function (env) {
          state.lastEnvelope = env;
          renderMain();
          return env;
        });
      }
      return Promise.resolve(null);
    }

    function setThemeMode(mode) {
      if (!mode || !VALID_THEMES[mode]) return;
      state.themeMode = mode;
      try { root.localStorage.setItem('flx.themeMode', mode); } catch (e) {}
      applyThemeAtomic();
      /* Re-render popover selection only when theme popover is open; preserve focus/scroll otherwise */
      if (state.activePopover === 'theme') {
        renderPopover();
      }
      if (state.connectionMode === 'linked' && qs.rpc) {
        rpc.setPreferences(mode, null, activeLocale());
      }
    }

    function setLocalePref(loc) {
      state.localePref = loc || 'system';
      try { root.localStorage.setItem('flx.locale', state.localePref); } catch (e) {}
      rpc.configure({ locale: activeLocale() });
      state.activePopover = null;
      state.langSearch = '';
      renderAll();
      if (state.connectionMode === 'linked' && qs.rpc) {
        rpc.setPreferences(null, state.localePref, activeLocale()).then(function () {
          return syncFromDaemon(false);
        });
      }
    }

    function bindEvents() {
      if (mqDark) {
        var onMq = function () {
          if (state.themeMode === 'system') applyThemeAtomic();
        };
        if (typeof mqDark.addEventListener === 'function') mqDark.addEventListener('change', onMq);
        else if (typeof mqDark.addListener === 'function') mqDark.addListener(onMq);
      }

      var lastBrandMotionAt = 0;
      var brandMotionTimer = null;
      function triggerBrandMotion(el) {
        if (!el) return;
        if (root.matchMedia && root.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
        var now = Date.now();
        if (now - lastBrandMotionAt < 1200) return;
        lastBrandMotionAt = now;
        el.classList.remove('is-playing');
        void el.offsetWidth;
        el.classList.add('is-playing');
        if (brandMotionTimer) clearTimeout(brandMotionTimer);
        brandMotionTimer = setTimeout(function () {
          el.classList.remove('is-playing');
          brandMotionTimer = null;
        }, 460);
      }

      rootEl.addEventListener('click', function (ev) {
        var btn = ev.target && ev.target.closest ? ev.target.closest('[data-action]') : null;
        if (!btn) return;
        var act = btn.getAttribute('data-action');
        if (act === 'play-brand-motion') {
          triggerBrandMotion(btn);
          return;
        }
        if (act === 'toggle-power') {
          state.enabled = !state.enabled;
          renderMain();
          return;
        }
        if (act === 'set-mode') {
          var nextMode = btn.getAttribute('data-mode');
          state.routingMode = nextMode;
          renderMain();
          if (state.connectionMode === 'linked') {
            rpc.setMode(nextMode, 'popup mode toggle', activeLocale()).then(function (env) {
              state.lastEnvelope = env;
              renderMain();
            });
          }
          return;
        }
        if (act === 'preempt') {
          rpc.humanPreempt('popup quick preempt', activeLocale()).then(function (env) {
            state.lastEnvelope = env;
            state.leases = [];
            state.isolatedProxies = [];
            renderMain();
          });
          return;
        }
        if (act === 'reconnect') {
          syncFromDaemon(true);
          return;
        }
        if (act === 'open-lang') {
          state.activePopover = 'lang';
          state.langSearch = '';
          renderPopover();
          var inp = document.getElementById('ext-lang-search');
          if (inp) inp.focus();
          return;
        }
        if (act === 'open-theme') {
          state.activePopover = 'theme';
          renderPopover();
          return;
        }
        if (act === 'open-exit') {
          state.exitPopoverTab = state.activeExitGroupId ? 'groups' : 'default';
          state.activePopover = 'exit';
          renderPopover();
          return;
        }
        if (act === 'open-tab-exit') {
          state.activePopover = 'tab-exit';
          renderPopover();
          return;
        }
        if (act === 'open-mesh') {
          state.activePopover = 'mesh';
          renderPopover();
          return;
        }
        if (act === 'open-pair') {
          state.activePopover = 'pair';
          renderPopover();
          return;
        }
        if (act === 'open-site-rule') {
          state.activePopover = 'site-rule';
          renderPopover();
          testActiveSiteRule();
          return;
        }
        if (act === 'hot-recover') {
          runNetworkRecover('manual');
          return;
        }
        if (act === 'run-site-heal') {
          runSiteHeal();
          return;
        }
        if (act === 'dismiss-heal') {
          state.healReport = null;
          renderMain();
          return;
        }
        if (act === 'open-lite') {
          state.activePopover = 'lite';
          renderPopover();
        }
      });

      popoverEl.addEventListener('click', function (ev) {
        if (ev.target === popoverEl) {
          var wasPair = state.activePopover === 'pair';
          state.activePopover = null;
          if (wasPair) {
            clearPairCode();
          } else {
            renderPopover();
          }
          return;
        }
        var btn = ev.target && ev.target.closest ? ev.target.closest('[data-action]') : null;
        if (!btn) return;
        var act = btn.getAttribute('data-action');
        if (act === 'close-popover') {
          var closingPair = state.activePopover === 'pair';
          state.activePopover = null;
          if (closingPair) {
            clearPairCode();
          } else {
            renderPopover();
          }
          return;
        }
        if (act === 'pick-lang') {
          setLocalePref(btn.getAttribute('data-opt-id'));
          return;
        }
        if (act === 'pick-theme') {
          setThemeMode(btn.getAttribute('data-theme-id'));
          state.activePopover = null;
          renderPopover();
          return;
        }
        if (act === 'pick-exit') {
          var nodeName = btn.getAttribute('data-node');
          state.activeExitGroupId = '';
          state.selectedOutbound = nodeName;
          state.activePopover = null;
          renderAll();
          if (state.connectionMode === 'linked') {
            rpc.selectNode(nodeName, 'popup exit select', activeLocale()).then(function (env) {
              state.lastEnvelope = env;
              renderMain();
            });
          }
          return;
        }
        if (act === 'set-exit-tab') {
          state.exitPopoverTab = btn.getAttribute('data-exit-tab') === 'groups' ? 'groups' : 'default';
          renderPopover();
          return;
        }
        if (act === 'pick-exit-group') {
          selectOutboundGroup(btn.getAttribute('data-group-id'));
          return;
        }
        if (act === 'bind-site-group') {
          bindActiveSiteToGroup(btn.getAttribute('data-group-id'));
          return;
        }
        if (act === 'pick-tab-exit') {
          state.activeTabExit = btn.getAttribute('data-node');
          state.activePopover = null;
          renderAll();
          return;
        }
        if (act === 'pick-mesh-peer') {
          selectMeshPeer(btn.getAttribute('data-peer-id'), btn.getAttribute('data-peer-host'));
          return;
        }
        if (act === 'set-lite-scheme') {
          state.standaloneProxy.scheme = btn.getAttribute('data-scheme');
          renderAll();
          return;
        }
        if (act === 'create-pair') {
          createPairCode();
          return;
        }
        if (act === 'copy-pair') {
          copyEphemeralPairUri();
          return;
        }
        if (act === 'quick-site-rule') {
          setQuickSiteRule(btn.getAttribute('data-outbound'));
          return;
        }
        if (act === 'test-site-rule') {
          testActiveSiteRule();
          return;
        }
        if (act === 'hot-recover') {
          runNetworkRecover('manual');
          return;
        }
        if (act === 'reconnect') {
          state.activePopover = null;
          syncFromDaemon(true);
        }
      });

      popoverEl.addEventListener('input', function (ev) {
        var target = ev.target;
        if (!target) return;
        if (target.id === 'ext-lang-search') {
          state.langSearch = target.value;
          var body = popoverEl.querySelector('.ext-popover-body');
          if (body) {
            var sysCode = I18n.detectSystemLocale();
            var sysEntry = I18n.findLanguageEntry(sysCode);
            var sysEndonym = sysEntry ? sysEntry.endonym : 'English';
            var html =
              '<button type="button" class="ext-popover-opt' + (state.localePref === 'system' ? ' is-selected' : '') + '" data-action="pick-lang" data-opt-id="system">' +
                '<span class="ext-popover-opt-main"><span class="ext-popover-opt-title">' +
                  escapeHtml(tr('lang.followSystem', { detected: sysEndonym })) +
                '</span></span>' +
              '</button>';
            var matches = I18n.searchLanguages(state.langSearch);
            var i;
            for (i = 0; i < matches.length; i += 1) {
              var item = matches[i];
              html +=
                '<button type="button" class="ext-popover-opt' + (state.localePref === item.code ? ' is-selected' : '') + '" data-action="pick-lang" data-opt-id="' + escapeHtml(item.code) + '">' +
                  '<span class="ext-popover-opt-main"><span class="ext-popover-opt-title" dir="' + item.dir + '">' + escapeHtml(item.endonym) + '</span></span>' +
                  '<span class="ext-popover-opt-sub">' + escapeHtml(item.builtin ? tr('lang.builtinTag') : item.englishName) + '</span>' +
                '</button>';
            }
            body.innerHTML = html;
          }
          return;
        }
        if (target.id === 'ext-lite-host') {
          state.standaloneProxy.host = target.value.trim() || '127.0.0.1';
          renderMain();
          return;
        }
        if (target.id === 'ext-lite-port') {
          var p = parseInt(target.value, 10);
          if (!isNaN(p) && p > 0 && p <= 65535) {
            state.standaloneProxy.port = p;
            renderMain();
          }
        }
      });

      popoverEl.addEventListener('keydown', function (e) {
        if (e.isComposing || e.keyCode === 229) return;
        if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          var wasPair = state.activePopover === 'pair';
          state.activePopover = null;
          if (wasPair) {
            clearPairCode();
          } else {
            renderPopover();
          }
          return;
        }
        if (e.key === 'Enter' && e.target && e.target.id === 'ext-lang-search') {
          var firstOpt = popoverEl.querySelector('.ext-popover-opt[data-opt-id]');
          if (firstOpt) {
            e.preventDefault();
            setLocalePref(firstOpt.getAttribute('data-opt-id'));
          }
        }
      });
    }

    function init() {
      bindEvents();
      renderAll();
      if (qs.rpc && qs.lite !== '1') {
        syncFromDaemon(true);
      } else if (qs.lite === '1') {
        state.connectionMode = 'lite';
        renderAll();
      }
    }

    root.__FLX_EXT_TEST_API__ = {
      setThemeMode: setThemeMode,
      setLocale: setLocalePref,
      openThemePopover: function () {
        state.activePopover = 'theme';
        renderPopover();
      },
      openLanguagePopover: function () {
        state.activePopover = 'lang';
        state.langSearch = '';
        renderPopover();
      },
      openLitePopover: function () {
        state.activePopover = 'lite';
        renderPopover();
      },
      openMeshPopover: function () {
        state.activePopover = 'mesh';
        renderPopover();
      },
      openPairPopover: function () {
        state.activePopover = 'pair';
        renderPopover();
      },
      openSiteRulePopover: function () {
        state.activePopover = 'site-rule';
        renderPopover();
      },
      openExitPopover: function (tab) {
        state.exitPopoverTab = tab === 'groups' ? 'groups' : 'default';
        state.activePopover = 'exit';
        renderPopover();
      },
      setOutboundGroups: function (groups) {
        state.outboundGroups = Array.isArray(groups) ? groups : [];
        renderAll();
      },
      selectOutboundGroup: selectOutboundGroup,
      bindActiveSiteToGroup: bindActiveSiteToGroup,
      closePopover: function () {
        var wasPair = state.activePopover === 'pair';
        state.activePopover = null;
        if (wasPair) {
          clearPairCode();
        } else {
          renderPopover();
        }
      },
      runSiteHeal: runSiteHeal,
      testActiveSiteRule: testActiveSiteRule,
      setQuickSiteRule: setQuickSiteRule,
      runNetworkRecover: runNetworkRecover,
      probeLiquidRoute: probeLiquidRoute,
      createPairCode: createPairCode,
      clearPairCode: clearPairCode,
      copyEphemeralPairUri: copyEphemeralPairUri,
      normalizeLiquidKind: normalizeLiquidKind,
      setLiquidRoute: function (decision) {
        state.liquidRoute = decision || null;
        renderMain();
      },
      setL1Summary: function (summary) {
        state.l1Summary = (summary && RpcMod && typeof RpcMod.normalizeL1Summary === 'function')
          ? RpcMod.normalizeL1Summary(summary)
          : null;
        renderMain();
      },
      formatLatencyMs: formatLatencyMs,
      selectMeshPeer: selectMeshPeer,
      setMeshState: function (meshStatus, peers) {
        if (meshStatus) state.meshStatus = meshStatus;
        if (Array.isArray(peers)) state.meshPeers = peers;
        renderAll();
      },
      ingestEnvelope: function (envelope) {
        state.connectionMode = 'linked';
        state.lastEnvelope = redactEnvelopeForState(RpcMod.parseEnvelope(envelope));
        renderMain();
      },
      setLeases: function (leases, proxies) {
        state.leases = Array.isArray(leases) ? leases : [];
        state.isolatedProxies = Array.isArray(proxies) ? proxies : [];
        renderMain();
      },
      setLiteMode: function (flag) {
        state.connectionMode = flag ? 'lite' : 'linked';
        renderAll();
      },
      syncFromDaemon: syncFromDaemon,
      rerenderSameState: function () {
        return renderMain();
      },
      isSafeMapKey: isSafeMapKey,
      toSafeMap: toSafeMap,
      setNodePoliciesSafe: function (rawMap) {
        state.nodePolicies = toSafeMap(rawMap);
        return state.nodePolicies;
      },
      getState: function () {
        return Object.assign({}, state);
      }
    };

    init();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', createPopupController);
  } else {
    createPopupController();
  }
})(window);
