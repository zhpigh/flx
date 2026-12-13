/*
 * flx Router 800px Lightweight Web Console Controller
 * - Exact flx-daemon JSON-RPC 2.0 + monotonic state_version incremental polling
 * - 3:1 primary-to-secondary visual weight ratio, zero card-in-card, zero Save button
 * - Atomic tri-state theme (System / Light / Dark) & Anti-Lost searchable Language Popover
 * - Single-URL diagnostics, subscription import, AI lease preemption, rollback, LAN/TV QR push
 * - Deterministic renderSignature -> 0 DOM mutations on equivalent state refreshes
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  var I18n = root.FlxRouterI18n;
  var RpcMod = root.FlxRouterRpc;
  var QrMod = root.FlxRouterQr;

  var ICON_PATHS = {
    brand: '<path d="M5 17L12 5l7 12" /><path d="M8.5 14h7" />',
    overview: '<circle cx="12" cy="12" r="8.5" /><path d="M12 7v5l3.5 2" />',
    nodes: '<circle cx="12" cy="12" r="8.5" /><path d="M3.8 12h16.4" /><path d="M12 3.5c2.4 2.5 3.6 5.3 3.6 8.5s-1.2 6-3.6 8.5c-2.4-2.5-3.6-5.3-3.6-8.5s1.2-6 3.6-8.5z" />',
    route: '<circle cx="5.5" cy="6.5" r="2" /><circle cx="18.5" cy="17.5" r="2" /><path d="M7.5 6.5h4.5a3 3 0 0 1 3 3v5a3 3 0 0 0 1.5 2.6" />',
    leases: '<rect x="7" y="7" width="10" height="10" rx="2" /><path d="M9.5 3.5v3.5M14.5 3.5v3.5M9.5 17v3.5M14.5 17v3.5M3.5 9.5H7M3.5 14.5H7M17 9.5h3.5M17 14.5h3.5" />',
    lan: '<rect x="3.5" y="5" width="17" height="11" rx="2" /><path d="M8 19.5h8M12 16v3.5" />',
    power: '<path d="M12 3v8" /><path d="M6.8 6.4a7.5 7.5 0 1 0 10.4 0" />',
    languages: '<path d="M4 6h9M8.5 4v2M11 6c-.8 3.6-3.1 6.7-6.5 8.5M6.5 9.5c1.3 1.7 3.1 3.2 5 4.2" /><path d="M13 19l3.2-8.5L19.5 19M14.2 16.2h4.1" />',
    sun: '<circle cx="12" cy="12" r="4" /><path d="M12 3v2M12 19v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M3 12h2M19 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />',
    moon: '<path d="M19 14.2A7.5 7.5 0 0 1 9.8 5a7.5 7.5 0 1 0 9.2 9.2z" />',
    monitor: '<rect x="3.5" y="4.5" width="17" height="11.5" rx="2" /><path d="M9 19.5h6M12 16v3.5" />',
    chevronDown: '<path d="M6.5 9.5l5.5 5 5.5-5" />',
    chevronRight: '<path d="M9.5 6.5l5 5.5-5 5.5" />',
    check: '<path d="M5.5 12.5l4.2 4.2L18.5 7.5" />',
    search: '<circle cx="10.8" cy="10.8" r="6.3" /><path d="M15.6 15.6L20 20" />',
    close: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11" />',
    undo: '<path d="M9 7H4.5v4.5" /><path d="M4.8 11.2a7.2 7.2 0 1 1 1.5 6.3" />'
  };

  function iconSvg(name, px) {
    var sz = px || 16;
    return (
      '<svg class="flx-icon" width="' + sz + '" height="' + sz + '" viewBox="0 0 24 24" ' +
      'fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
      (ICON_PATHS[name] || ICON_PATHS.nodes) + '</svg>'
    );
  }

  var VALID_THEMES = {
    system: 1,
    light: 1,
    dark: 1,
    midnight: 1,
    'warm-paper': 1,
    'high-contrast': 1
  };
  var THEME_MODES = ['system', 'light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];

  var PROTO_LABELS = {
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
  };

  function parseQuery() {
    var out = {};
    try {
      var qs = (root.location && root.location.search ? root.location.search : '').replace(/^\?/, '').split('&');
      var i;
      for (i = 0; i < qs.length; i += 1) {
        if (!qs[i]) continue;
        var p = qs[i].split('=');
        out[decodeURIComponent(p[0])] = decodeURIComponent(p[1] || '');
      }
    } catch (e) {}
    return out;
  }

  function esc(str) {
    return String(str === undefined || str === null ? '' : str)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function extractIso(name) {
    var up = String(name || '').toUpperCase();
    var m = up.match(/^(JP|US|SG|DE|HK|NL|GB|KR|TW|FR|CA|AU)\b/);
    return m ? m[1] : 'GL';
  }

  function cityKeyForIso(iso) {
    if (iso === 'JP') return 'city.tokyo';
    if (iso === 'US') return 'city.sanjose';
    if (iso === 'SG') return 'city.singapore';
    if (iso === 'DE') return 'city.frankfurt';
    if (iso === 'HK') return 'city.hongkong';
    return '';
  }

  function normalizeNodes(rawList) {
    var out = [];
    var i;
    for (i = 0; i < rawList.length; i += 1) {
      var n = rawList[i];
      if (!n || !n.name || n.name === 'direct' || n.name === 'reject') continue;
      var iso = extractIso(n.name);
      var rtt = (n.transport_options && n.transport_options.rtt_ms) ? Number(n.transport_options.rtt_ms) : (38 + i * 18);
      out.push({
        name: n.name,
        iso: iso,
        cityKey: cityKeyForIso(iso),
        protocol: n.protocol || 'vless',
        server: n.server || '',
        port: n.port || 443,
        rttMs: isNaN(rtt) ? 40 : rtt
      });
    }
    return out;
  }

  function createRouterConsole() {
    var qs = parseQuery();
    var savedTheme = 'system';
    var savedLocale = 'system';
    try {
      var st = root.localStorage.getItem('flx.themeMode');
      if (st && VALID_THEMES[st]) savedTheme = st;
      var sl = root.localStorage.getItem('flx.locale');
      if (sl) savedLocale = sl;
    } catch (e) {}

    var state = {
      tab: qs.tab || 'overview',
      themeMode: (qs.theme && VALID_THEMES[qs.theme]) ? qs.theme : savedTheme,
      localePref: qs.lang || savedLocale || 'zh-Hans',
      explicitDir: qs.dir || null,
      enabled: true,
      mode: 'rule',
      selectedOutbound: 'jp-tokyo-01',
      stateVersion: 0,
      fakeIp: true,
      sniffing: true,
      killSwitch: true,
      allowLan: true,
      lanGatewayIp: qs.lanIp || '192.168.1.1',
      throughputMbps: '142.4 MB/s',
      nodes: [
        { name: 'jp-tokyo-01', iso: 'JP', cityKey: 'city.tokyo', protocol: 'vless', server: 'jp.flx.example', port: 443, rttMs: 38 },
        { name: 'sg-edge-01', iso: 'SG', cityKey: 'city.singapore', protocol: 'vless', server: 'sg.flx.example', port: 443, rttMs: 49 },
        { name: 'us-sanjose-01', iso: 'US', cityKey: 'city.sanjose', protocol: 'hysteria2', server: 'us.flx.example', port: 443, rttMs: 112 },
        { name: 'de-fra-01', iso: 'DE', cityKey: 'city.frankfurt', protocol: 'wireguard', server: 'de.flx.example', port: 51820, rttMs: 146 }
      ],
      leases: [],
      proxies: [],
      audit: [],
      nodeFilter: '',
      showImport: false,
      showAdvanced: false,
      importText: '',
      importNotice: '',
      diagInput: 'https://api.anthropic.com/v1/messages',
      diagReport: null,
      lastEnvelope: null,
      copiedKey: '',
      activePopover: null,
      langSearch: ''
    };

    var rpc = RpcMod.createRouterRpc({
      rpcUrl: qs.rpc || '/rpc',
      token: qs.token || 'flx-router-cap-token',
      locale: I18n.resolveCatalogLocale(state.localePref)
    });

    var appEl = document.getElementById('flx-router-app');
    var popoverEl = document.getElementById('flx-router-popover');
    var mqDark = root.matchMedia ? root.matchMedia('(prefers-color-scheme: dark)') : null;
    var lastAppSig = '';
    var lastPopSig = '';

    function activeLocale() {
      return I18n.resolveCatalogLocale(state.localePref);
    }

    function tr(key, params) {
      return I18n.t(state.localePref, key, params);
    }

    function resolveTheme() {
      if (state.themeMode && state.themeMode !== 'system' && VALID_THEMES[state.themeMode]) return state.themeMode;
      return (mqDark && mqDark.matches) ? 'dark' : 'light';
    }

    function resolveColorScheme(res) {
      return (res === 'light' || res === 'warm-paper') ? 'light' : 'dark';
    }

    function applyThemeAtomic() {
      var res = resolveTheme();
      var scheme = resolveColorScheme(res);
      var html = document.documentElement;
      if (html.getAttribute('data-theme-mode') !== state.themeMode) html.setAttribute('data-theme-mode', state.themeMode);
      if (html.getAttribute('data-theme') !== res) html.setAttribute('data-theme', res);
      if (html.style.colorScheme !== scheme) html.style.colorScheme = scheme;
    }

    function applyLocaleAttrs() {
      var html = document.documentElement;
      var loc = activeLocale();
      var dir = I18n.resolveDirection(state.localePref, state.explicitDir);
      if (html.getAttribute('lang') !== loc) html.setAttribute('lang', loc);
      if (html.getAttribute('dir') !== dir) html.setAttribute('dir', dir);
    }

    function getActiveNode() {
      var i;
      for (i = 0; i < state.nodes.length; i += 1) {
        if (state.nodes[i].name === state.selectedOutbound) return state.nodes[i];
      }
      return state.nodes[0] || { name: state.selectedOutbound, iso: 'JP', cityKey: 'city.tokyo', protocol: 'vless', rttMs: 38 };
    }

    function nodeCity(node) {
      return node.cityKey ? tr(node.cityKey) : node.name;
    }

    function latestVerdictText() {
      if (state.lastEnvelope) {
        var msg = I18n.renderEnvelopeMessage(state.lastEnvelope, state.localePref);
        if (msg) return msg;
      }
      return tr('status.running', { mode: tr('mode.' + state.mode), outbound: state.selectedOutbound });
    }

    function latestActionText() {
      if (state.lastEnvelope) {
        return I18n.renderEnvelopeNextAction(state.lastEnvelope, state.localePref);
      }
      return '';
    }

    function computeAppSig() {
      return JSON.stringify({
        tab: state.tab,
        loc: state.localePref,
        dir: state.explicitDir,
        en: state.enabled,
        m: state.mode,
        so: state.selectedOutbound,
        sv: state.stateVersion,
        fi: state.fakeIp,
        sn: state.sniffing,
        ks: state.killSwitch,
        al: state.allowLan,
        nf: state.nodeFilter,
        si: state.showImport,
        sa: state.showAdvanced,
        inote: state.importNotice,
        di: state.diagInput,
        dr: state.diagReport,
        lv: latestVerdictText(),
        la: latestActionText(),
        ck: state.copiedKey,
        ns: state.nodes.map(function (n) { return n.name + ':' + n.rttMs; }),
        ls: state.leases.map(function (l) { return l.lease_id; }),
        px: state.proxies.map(function (p) { return p.proxy_id + '@' + p.listen_addr; }),
        au: state.audit.length
      });
    }

    function renderOverview() {
      var node = getActiveNode();
      var protoLabel = PROTO_LABELS[node.protocol] || String(node.protocol || 'VLESS').toUpperCase();
      var totalAi = state.leases.length + state.proxies.length;
      var firstProxy = state.proxies[0] || null;
      var firstLease = state.leases[0] || null;

      var modes = ['rule', 'global', 'direct'];
      var segHtml = '';
      var i;
      for (i = 0; i < modes.length; i += 1) {
        var m = modes[i];
        segHtml +=
          '<button type="button" class="mode-btn' + (state.mode === m ? ' is-active' : '') + '" data-action="set-mode" data-mode="' + m + '" aria-pressed="' + (state.mode === m ? 'true' : 'false') + '">' +
            esc(tr('mode.' + m)) +
          '</button>';
      }

      var aiRowHtml;
      if (totalAi === 0) {
        aiRowHtml =
          '<div class="hairline-row" data-role="ai-lease-empty">' +
            '<div class="row-lead">' +
              '<span class="status-dot" aria-hidden="true"></span>' +
              '<div class="row-body">' +
                '<span class="row-kicker">' + esc(tr('row.leases')) + '</span>' +
                '<div class="row-main"><span class="row-sub">' + esc(tr('leases.none')) + '</span></div>' +
              '</div>' +
            '</div>' +
            '<div class="row-actions">' +
              '<button type="button" class="btn-subtle" data-action="go-tab" data-tab="leases">' + esc(tr('row.inspect')) + '</button>' +
            '</div>' +
          '</div>';
      } else {
        var actorName = (firstProxy && firstProxy.actor_id) || (firstLease && firstLease.actor_id) || 'ai:agent';
        var addrPill = firstProxy && firstProxy.listen_addr
          ? '<span class="pill-amber mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(firstProxy.listen_addr) + '</span>'
          : '';
        aiRowHtml =
          '<div class="hairline-row" data-role="ai-lease-active">' +
            '<div class="row-lead">' +
              '<span class="status-dot is-amber" aria-hidden="true"></span>' +
              '<div class="row-body">' +
                '<span class="row-kicker">' + esc(tr('row.leases')) + '</span>' +
                '<div class="row-main">' +
                  '<span class="mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(actorName) + '</span>' +
                  addrPill +
                '</div>' +
              '</div>' +
            '</div>' +
            '<div class="row-actions">' +
              '<button type="button" class="btn-amber" data-action="preempt">' + esc(tr('leases.preemptShort')) + '</button>' +
              '<button type="button" class="btn-subtle" data-action="go-tab" data-tab="leases">' + esc(tr('row.inspect')) + '</button>' +
            '</div>' +
          '</div>';
      }

      var actionSub = latestActionText();
      return (
        '<section class="primary-stage">' +
          '<div class="status-eyebrow">' +
            '<span class="status-dot' + (state.enabled ? ' is-connected' : '') + '" aria-hidden="true"></span>' +
            '<span>' + esc(state.enabled ? tr('status.connected') : tr('status.standby')) + '</span>' +
            '<span>·</span>' +
            '<span class="mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(protoLabel) + '</span>' +
            '<span>·</span>' +
            '<span class="mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">0.0%</span>' +
          '</div>' +
          '<div class="hero-block">' +
            '<div class="status-ring' + (state.enabled ? ' is-on' : '') + '">' + iconSvg('power', 20) + '</div>' +
            '<div class="hero-copy">' +
              '<div class="hero-title-row">' +
                '<h1 class="hero-title">' + esc(nodeCity(node)) + '</h1>' +
                '<span class="iso-pill tech-ltr" data-tech-field="1" dir="ltr">' + esc(node.iso) + '</span>' +
              '</div>' +
              '<div class="hero-metrics">' +
                '<span class="mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + esc(node.rttMs + ' ms') + '</span>' +
                '<span>·</span>' +
                '<span class="mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + esc(state.throughputMbps) + '</span>' +
                '<span>·</span>' +
                '<span class="mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">v' + esc(state.stateVersion) + '</span>' +
              '</div>' +
            '</div>' +
          '</div>' +
          '<div class="controls-bar">' +
            '<button type="button" class="primary-cta' + (state.enabled ? '' : ' is-standby') + '" data-action="toggle-power">' +
              iconSvg('power', 16) +
              '<span>' + esc(state.enabled ? tr('cta.disconnect') : tr('cta.connect')) + '</span>' +
            '</button>' +
            '<div class="mode-seg" role="group">' + segHtml + '</div>' +
          '</div>' +
        '</section>' +
        '<section class="hairline-list">' +
          '<div class="hairline-row">' +
            '<div class="row-lead">' +
              '<span class="iso-pill tech-ltr" data-tech-field="1" dir="ltr">' + esc(node.iso) + '</span>' +
              '<div class="row-body">' +
                '<span class="row-kicker">' + esc(tr('row.exit')) + '</span>' +
                '<div class="row-main">' +
                  '<span>' + esc(nodeCity(node)) + '</span>' +
                  '<span class="pill-neutral mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + esc(node.rttMs + ' ms') + '</span>' +
                  '<span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(protoLabel) + '</span>' +
                '</div>' +
              '</div>' +
            '</div>' +
            '<div class="row-actions">' +
              '<button type="button" class="btn-subtle" data-action="go-tab" data-tab="nodes">' + esc(tr('row.switch')) + '</button>' +
            '</div>' +
          '</div>' +
          aiRowHtml +
          '<div class="hairline-row">' +
            '<div class="row-lead">' +
              iconSvg('route', 16) +
              '<div class="row-body">' +
                '<span class="row-kicker">' + esc(tr('row.routeVerdict')) + '</span>' +
                '<div class="row-main" data-role="envelope-verdict">' + esc(latestVerdictText()) + '</div>' +
                (actionSub ? '<div class="row-sub">' + esc(actionSub) + '</div>' : '') +
              '</div>' +
            '</div>' +
            '<div class="row-actions">' +
              '<button type="button" class="btn-subtle" data-action="go-tab" data-tab="route">' + esc(tr('row.diagnoseUrl')) + '</button>' +
            '</div>' +
          '</div>' +
          '<div class="hairline-row">' +
            '<div class="row-lead">' +
              iconSvg('lan', 16) +
              '<div class="row-body">' +
                '<span class="row-kicker">' + esc(tr('row.lanPush')) + '</span>' +
                '<div class="row-main"><span class="mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(state.lanGatewayIp + ':7890') + '</span></div>' +
              '</div>' +
            '</div>' +
            '<div class="row-actions">' +
              '<button type="button" class="btn-subtle" data-action="go-tab" data-tab="lan">' + esc(tr('row.openLan')) + '</button>' +
            '</div>' +
          '</div>' +
        '</section>'
      );
    }

    function renderNodes() {
      var q = state.nodeFilter.trim().toLowerCase();
      var rows = '';
      var i;
      for (i = 0; i < state.nodes.length; i += 1) {
        var n = state.nodes[i];
        var city = nodeCity(n);
        if (q && n.name.toLowerCase().indexOf(q) === -1 && n.iso.toLowerCase().indexOf(q) === -1 && city.toLowerCase().indexOf(q) === -1) {
          continue;
        }
        var sel = n.name === state.selectedOutbound;
        var proto = PROTO_LABELS[n.protocol] || String(n.protocol || '').toUpperCase();
        rows +=
          '<button type="button" class="node-row-btn' + (sel ? ' is-selected' : '') + '" data-action="select-node" data-node="' + esc(n.name) + '">' +
            '<span class="row-lead">' +
              '<span class="iso-pill tech-ltr" data-tech-field="1" dir="ltr">' + esc(n.iso) + '</span>' +
              '<span class="row-main"><span>' + esc(city) + '</span><span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(proto) + '</span></span>' +
            '</span>' +
            '<span class="row-actions">' +
              '<span class="mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + esc(n.rttMs + ' ms') + '</span>' +
              (sel ? iconSvg('check', 16) : '') +
            '</span>' +
          '</button>';
      }

      var importBlock = state.showImport
        ? '<div class="disclosure-content">' +
            '<label class="field-group">' +
              '<span class="field-label">' + esc(tr('nodes.importLabel')) + '</span>' +
              '<textarea class="text-area mono tech-ltr" data-tech-field="1" dir="ltr" id="router-import-input" placeholder="vless://... or hysteria2://...">' + esc(state.importText) + '</textarea>' +
            '</label>' +
            '<div class="row-actions">' +
              '<button type="button" class="btn-subtle" data-action="run-import">' + esc(tr('nodes.importBtn')) + '</button>' +
              (state.importNotice ? '<span class="row-sub">' + esc(state.importNotice) + '</span>' : '') +
            '</div>' +
          '</div>'
        : '';

      var advBlock = state.showAdvanced
        ? '<div class="disclosure-content">' +
            '<div class="hairline-list">' +
              '<div class="hairline-row"><span class="row-main">' + esc(tr('nodes.fakeIp')) + '</span><span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">198.18.0.0/15</span></div>' +
              '<div class="hairline-row"><span class="row-main">' + esc(tr('nodes.sniffing')) + '</span><span class="pill-success">' + (state.sniffing ? 'ON' : 'OFF') + '</span></div>' +
              '<div class="hairline-row"><span class="row-main">' + esc(tr('nodes.killSwitch')) + '</span><span class="pill-success">' + (state.killSwitch ? 'ON' : 'OFF') + '</span></div>' +
            '</div>' +
          '</div>'
        : '';

      return (
        '<div class="section-head">' +
          '<h1 class="section-title">' + esc(tr('nodes.title')) + '</h1>' +
          '<span class="section-hint">' + esc(tr('nodes.autoSave')) + '</span>' +
        '</div>' +
        '<input type="text" class="text-input" id="router-node-filter" value="' + esc(state.nodeFilter) + '" placeholder="' + esc(tr('nodes.filterPlaceholder')) + '" autocomplete="off">' +
        '<div class="hairline-list">' + rows + '</div>' +
        '<div class="disclosure-block">' +
          '<button type="button" class="disclosure-toggle" data-action="toggle-import">' +
            iconSvg(state.showImport ? 'chevronDown' : 'chevronRight', 15) +
            '<span>' + esc(tr('nodes.importToggle')) + '</span>' +
          '</button>' +
          importBlock +
        '</div>' +
        '<div class="disclosure-block">' +
          '<button type="button" class="disclosure-toggle" data-action="toggle-advanced">' +
            iconSvg(state.showAdvanced ? 'chevronDown' : 'chevronRight', 15) +
            '<span>' + esc(tr('nodes.advanced')) + '</span>' +
          '</button>' +
          advBlock +
        '</div>'
      );
    }

    function renderRoute() {
      var rep = state.diagReport;
      var bodyHtml = '';
      if (rep) {
        var outcomeCls = rep.outcome === 'HEALTHY' ? 'pill-success' : 'pill-danger';
        var verdictMsg = rep.advice
          ? I18n.renderTriplet(rep.advice, state.localePref, state.lastEnvelope ? state.lastEnvelope.active_locale : null)
          : latestVerdictText();
        var nextAct = latestActionText();
        var stepsHtml = '';
        var i;
        var steps = Array.isArray(rep.steps) ? rep.steps : [];
        for (i = 0; i < steps.length; i += 1) {
          var s = steps[i];
          var detailStr = I18n.renderTriplet(s.detail, state.localePref, state.lastEnvelope ? state.lastEnvelope.active_locale : null);
          stepsHtml +=
            '<div class="hairline-row">' +
              '<div class="row-lead">' +
                '<span class="status-dot ' + (s.ok ? 'is-connected' : 'is-amber') + '" aria-hidden="true"></span>' +
                '<div class="row-body">' +
                  '<span class="row-kicker">' + esc(tr('route.stage.' + s.step_id)) + '</span>' +
                  '<div class="row-main">' + esc(detailStr) + '</div>' +
                '</div>' +
              '</div>' +
              '<span class="' + (s.ok ? 'pill-success' : 'pill-danger') + '">' + (s.ok ? 'OK' : 'ERR') + '</span>' +
            '</div>';
        }
        bodyHtml =
          '<div class="diag-verdict-bar" data-role="envelope-verdict">' +
            '<div class="row-main">' +
              '<span class="' + outcomeCls + '">' + esc(tr('route.outcome.' + rep.outcome)) + '</span>' +
              '<span class="mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(rep.host + ':' + rep.port) + '</span>' +
              (typeof rep.latency_ms === 'number' ? '<span class="pill-neutral mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + esc(rep.latency_ms + ' ms') + '</span>' : '') +
            '</div>' +
            '<div class="diag-verdict-msg">' + esc(verdictMsg) + '</div>' +
            (nextAct ? '<div class="diag-verdict-action">' + esc(nextAct) + '</div>' : '') +
          '</div>' +
          '<div class="hairline-list">' + stepsHtml + '</div>';
      } else if (state.lastEnvelope) {
        bodyHtml =
          '<div class="diag-verdict-bar" data-role="envelope-verdict">' +
            '<div class="diag-verdict-msg">' + esc(latestVerdictText()) + '</div>' +
            (latestActionText() ? '<div class="diag-verdict-action">' + esc(latestActionText()) + '</div>' : '') +
          '</div>';
      }

      return (
        '<div class="section-head">' +
          '<h1 class="section-title">' + esc(tr('route.title')) + '</h1>' +
        '</div>' +
        '<div class="inline-form">' +
          '<label class="field-group">' +
            '<span class="field-label">' + esc(tr('route.urlLabel')) + '</span>' +
            '<input type="text" class="text-input mono tech-ltr" data-tech-field="1" dir="ltr" id="router-diag-url" value="' + esc(state.diagInput) + '">' +
          '</label>' +
          '<button type="button" class="primary-cta is-standby" data-action="run-diag">' + esc(tr('route.run')) + '</button>' +
        '</div>' +
        bodyHtml
      );
    }

    function renderLeases() {
      var total = state.leases.length + state.proxies.length;
      var listHtml = '';
      var i;
      if (total === 0) {
        listHtml =
          '<div class="hairline-row">' +
            '<div class="row-lead"><span class="status-dot"></span><span class="row-sub">' + esc(tr('leases.none')) + '</span></div>' +
          '</div>';
      } else {
        for (i = 0; i < state.proxies.length; i += 1) {
          var p = state.proxies[i];
          listHtml +=
            '<div class="hairline-row">' +
              '<div class="row-lead">' +
                '<span class="status-dot is-amber"></span>' +
                '<div class="row-body">' +
                  '<div class="row-main">' +
                    '<span class="mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(p.actor_id) + '</span>' +
                    '<span class="pill-amber mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(p.listen_addr) + '</span>' +
                    '<span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(p.outbound) + '</span>' +
                  '</div>' +
                  '<span class="row-sub">' + esc(p.reason || p.proxy_id) + '</span>' +
                '</div>' +
              '</div>' +
              '<button type="button" class="btn-subtle" data-action="revoke-proxy" data-id="' + esc(p.proxy_id) + '">' + esc(tr('leases.revoke')) + '</button>' +
            '</div>';
        }
        for (i = 0; i < state.leases.length; i += 1) {
          var l = state.leases[i];
          listHtml +=
            '<div class="hairline-row">' +
              '<div class="row-lead">' +
                '<span class="status-dot is-amber"></span>' +
                '<div class="row-body">' +
                  '<div class="row-main">' +
                    '<span class="mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(l.actor_id) + '</span>' +
                    '<span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(l.lease_id) + '</span>' +
                  '</div>' +
                  '<span class="row-sub">' + esc(l.reason || '') + '</span>' +
                '</div>' +
              '</div>' +
              '<button type="button" class="btn-subtle" data-action="revoke-lease" data-id="' + esc(l.lease_id) + '">' + esc(tr('leases.revoke')) + '</button>' +
            '</div>';
        }
      }

      var auditHtml = '';
      if (state.audit.length === 0) {
        auditHtml = '<div class="hairline-row"><span class="row-sub">' + esc(tr('leases.auditEmpty')) + '</span></div>';
      } else {
        var limit = Math.min(state.audit.length, 6);
        for (i = state.audit.length - 1; i >= state.audit.length - limit; i -= 1) {
          var a = state.audit[i];
          auditHtml +=
            '<div class="hairline-row">' +
              '<div class="row-body">' +
                '<div class="row-main">' +
                  '<span class="pill-neutral mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">v' + esc(a.state_version) + '</span>' +
                  '<span class="mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(a.stage) + '</span>' +
                  '<span class="row-sub mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(a.actor_id) + '</span>' +
                '</div>' +
                '<span class="row-sub">' + esc(a.reason || '') + '</span>' +
              '</div>' +
              '<span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(a.code) + '</span>' +
            '</div>';
        }
      }

      return (
        '<div class="section-head">' +
          '<h1 class="section-title">' + esc(tr('row.leases')) + '</h1>' +
          '<div class="row-actions">' +
            (total > 0 ? '<button type="button" class="btn-amber" data-action="preempt">' + esc(tr('leases.preempt')) + '</button>' : '') +
            '<button type="button" class="btn-subtle" data-action="rollback">' + iconSvg('undo', 14) + '<span>' + esc(tr('leases.rollback')) + '</span></button>' +
          '</div>' +
        '</div>' +
        '<div class="hairline-list">' + listHtml + '</div>' +
        '<div class="section-head"><h2 class="section-title">' + esc(tr('leases.auditTitle')) + '</h2></div>' +
        '<div class="hairline-list">' + auditHtml + '</div>'
      );
    }

    function renderLan() {
      var ip = state.lanGatewayIp;
      var httpUrl = 'http://' + ip + ':7890';
      var socksUrl = 'socks5://' + ip + ':7891';
      var pacUrl = 'http://' + ip + ':8080/proxy.pac';
      var pairUri = 'flx://pair?gw=' + ip + '&http=7890&socks=7891';
      var qrSvg = QrMod.renderQrSvg(pairUri, 148);

      function endpointRow(key, label, value) {
        return (
          '<div class="hairline-row">' +
            '<div class="row-body">' +
              '<span class="row-kicker">' + esc(label) + '</span>' +
              '<span class="row-main mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(value) + '</span>' +
            '</div>' +
            '<button type="button" class="btn-subtle" data-action="copy-text" data-copy-key="' + key + '" data-copy-val="' + esc(value) + '">' +
              esc(state.copiedKey === key ? tr('lan.copied') : tr('lan.copy')) +
            '</button>' +
          '</div>'
        );
      }

      return (
        '<div class="section-head">' +
          '<h1 class="section-title">' + esc(tr('lan.title')) + '</h1>' +
        '</div>' +
        '<div class="section-hint">' + esc(tr('lan.subtitle')) + '</div>' +
        '<div class="lan-grid">' +
          '<div class="lan-qr-box">' +
            '<div class="lan-qr-surface">' + qrSvg + '</div>' +
            '<span class="row-sub">' + esc(tr('lan.scanHint')) + '</span>' +
          '</div>' +
          '<div class="lan-endpoints hairline-list">' +
            '<div class="hairline-row">' +
              '<span class="row-main">' + esc(tr('lan.allowLan')) + '</span>' +
              '<button type="button" class="toggle-switch' + (state.allowLan ? ' is-on' : '') + '" data-action="toggle-lan" aria-pressed="' + (state.allowLan ? 'true' : 'false') + '"><span class="toggle-thumb"></span></button>' +
            '</div>' +
            endpointRow('http', tr('lan.httpProxy'), httpUrl) +
            endpointRow('socks', tr('lan.socksProxy'), socksUrl) +
            endpointRow('pac', tr('lan.pacUrl'), pacUrl) +
            endpointRow('pair', tr('lan.pairUri'), pairUri) +
          '</div>' +
        '</div>'
      );
    }

    function renderApp() {
      applyLocaleAttrs();
      var sig = computeAppSig();
      if (sig === lastAppSig) return false;
      lastAppSig = sig;

      var tabs = [
        { id: 'overview', icon: 'overview' },
        { id: 'nodes', icon: 'nodes' },
        { id: 'route', icon: 'route' },
        { id: 'leases', icon: 'leases' },
        { id: 'lan', icon: 'lan' }
      ];
      var navBtns = '';
      var i;
      for (i = 0; i < tabs.length; i += 1) {
        var tb = tabs[i];
        navBtns +=
          '<button type="button" class="nav-btn' + (state.tab === tb.id ? ' is-active' : '') + '" data-action="go-tab" data-tab="' + tb.id + '" aria-label="' + esc(tr('nav.' + tb.id)) + '">' +
            iconSvg(tb.icon, 18) +
            '<span class="nav-btn-label">' + esc(tr('nav.' + tb.id)) + '</span>' +
          '</button>';
      }

      var contentHtml;
      if (state.tab === 'nodes') contentHtml = renderNodes();
      else if (state.tab === 'route') contentHtml = renderRoute();
      else if (state.tab === 'leases') contentHtml = renderLeases();
      else if (state.tab === 'lan') contentHtml = renderLan();
      else contentHtml = renderOverview();

      appEl.innerHTML =
        '<nav class="router-nav" aria-label="Primary">' +
          '<div class="nav-brand">' + iconSvg('brand', 18) + '<span class="nav-brand-label">flx</span></div>' +
          '<div class="nav-items">' + navBtns + '</div>' +
          '<div class="nav-utilities">' +
            '<button type="button" class="util-btn" data-action="open-lang" aria-label="' + esc(tr('lang.label')) + '">' + iconSvg('languages', 17) + '</button>' +
            '<button type="button" class="util-btn" data-action="open-theme" aria-label="' + esc(tr('theme.label')) + '">' + iconSvg(resolveColorScheme(resolveTheme()) === 'dark' ? 'moon' : 'sun', 17) + '</button>' +
          '</div>' +
        '</nav>' +
        '<main class="router-main">' +
          '<div class="router-core" id="flx-router-core">' + contentHtml + '</div>' +
        '</main>';

      return true;
    }

    function renderPopover() {
      var sig = JSON.stringify({ p: state.activePopover, l: state.localePref, q: state.langSearch, tm: state.themeMode });
      if (sig === lastPopSig) return false;
      lastPopSig = sig;

      if (!state.activePopover) {
        popoverEl.hidden = true;
        popoverEl.innerHTML = '';
        return true;
      }

      popoverEl.hidden = false;
      var title = '';
      var searchHtml = '';
      var bodyHtml = '';

      if (state.activePopover === 'lang') {
        title = tr('lang.label');
        searchHtml =
          '<div class="popover-search-wrap">' +
            iconSvg('search', 15) +
            '<input type="text" class="popover-search" id="router-lang-search" value="' + esc(state.langSearch) + '" placeholder="' + esc(tr('lang.searchPlaceholder')) + '" autocomplete="off">' +
          '</div>';
        var sysCode = I18n.detectSystemLocale();
        var sysEntry = I18n.findLanguageEntry(sysCode);
        var sysEndonym = sysEntry ? sysEntry.endonym : 'English';
        bodyHtml +=
          '<button type="button" class="popover-opt' + (state.localePref === 'system' ? ' is-selected' : '') + '" data-action="pick-lang" data-opt-id="system">' +
            '<span class="popover-opt-title">' + esc(tr('lang.followSystem', { detected: sysEndonym })) + '</span>' +
            (state.localePref === 'system' ? iconSvg('check', 15) : '') +
          '</button>';
        var matches = I18n.searchLanguages(state.langSearch);
        var i;
        for (i = 0; i < matches.length; i += 1) {
          var item = matches[i];
          bodyHtml +=
            '<button type="button" class="popover-opt' + (state.localePref === item.code ? ' is-selected' : '') + '" data-action="pick-lang" data-opt-id="' + esc(item.code) + '">' +
              '<span class="popover-opt-title" dir="' + item.dir + '">' + esc(item.endonym) + '</span>' +
              '<span class="popover-opt-sub">' + esc(item.builtin ? tr('lang.builtinTag') : item.englishName) + '</span>' +
            '</button>';
        }
      } else if (state.activePopover === 'theme') {
        title = tr('theme.label');
        bodyHtml = '<div class="theme-grid">';
        var j;
        for (j = 0; j < THEME_MODES.length; j += 1) {
          var tmId = THEME_MODES[j];
          var swHtml = tmId === 'system'
            ? iconSvg('monitor', 18)
            : '<span class="theme-swatch is-' + tmId + '" aria-hidden="true"><span class="theme-swatch-dot"></span></span>';
          bodyHtml +=
            '<button type="button" class="theme-opt' + (state.themeMode === tmId ? ' is-selected' : '') + '" data-action="pick-theme" data-theme-id="' + tmId + '">' +
              swHtml +
              '<span class="theme-opt-label">' + esc(tr('theme.' + tmId)) + '</span>' +
            '</button>';
        }
        bodyHtml += '</div>';
      }

      popoverEl.innerHTML =
        '<div class="popover-panel" role="dialog" aria-label="' + esc(title) + '">' +
          '<div class="popover-head">' +
            '<span class="popover-title">' + esc(title) + '</span>' +
            '<button type="button" class="util-btn" data-action="close-popover" aria-label="Close">' + iconSvg('close', 15) + '</button>' +
          '</div>' +
          searchHtml +
          '<div class="popover-body">' + bodyHtml + '</div>' +
        '</div>';
      return true;
    }

    function applySyncResult(res) {
      if (!res || !res.statusEnv) return res;
      var stEnv = res.statusEnv;
      state.lastEnvelope = stEnv;
      if (stEnv.ok && stEnv.facts) {
        var f = stEnv.facts;
        if (typeof f.state_version === 'number') state.stateVersion = f.state_version;
        if (f.mode === 'rule' || f.mode === 'global' || f.mode === 'direct') state.mode = f.mode;
        if (typeof f.selected_outbound === 'string' && f.selected_outbound && f.selected_outbound !== 'direct') {
          state.selectedOutbound = f.selected_outbound;
        }
        if (typeof f.fake_ip === 'boolean') state.fakeIp = f.fake_ip;
        if (typeof f.sniffing === 'boolean') state.sniffing = f.sniffing;
        if (typeof f.kill_switch === 'boolean') state.killSwitch = f.kill_switch;
      }
      if (res.changed) {
        if (res.nodesEnv && res.nodesEnv.ok && Array.isArray(res.nodesEnv.facts.nodes)) {
          var norm = normalizeNodes(res.nodesEnv.facts.nodes);
          if (norm.length > 0) state.nodes = norm;
        }
        if (res.leasesEnv && res.leasesEnv.ok && Array.isArray(res.leasesEnv.facts.leases)) {
          state.leases = res.leasesEnv.facts.leases;
        }
        if (res.proxiesEnv && res.proxiesEnv.ok && Array.isArray(res.proxiesEnv.facts.proxies)) {
          state.proxies = res.proxiesEnv.facts.proxies;
        }
        if (res.auditEnv && res.auditEnv.ok && Array.isArray(res.auditEnv.facts.entries)) {
          state.audit = res.auditEnv.facts.entries;
        }
      }
      renderApp();
      return res;
    }

    function sync(forceFull) {
      return rpc.syncIncremental(Boolean(forceFull), activeLocale()).then(applySyncResult);
    }

    function setThemeMode(mode) {
      if (!mode || !VALID_THEMES[mode]) return;
      state.themeMode = mode;
      try { root.localStorage.setItem('flx.themeMode', mode); } catch (e) {}
      applyThemeAtomic();
      if (state.activePopover === 'theme') renderPopover();
      rpc.call('preferences.set', { theme: mode, actor_kind: 'human', actor_id: 'router-ui', reason: 'theme change' }, activeLocale()).catch(function () {});
    }

    function setLocalePref(loc) {
      state.localePref = loc || 'system';
      try { root.localStorage.setItem('flx.locale', state.localePref); } catch (e) {}
      rpc.setLocale(activeLocale());
      state.activePopover = null;
      state.langSearch = '';
      renderApp();
      renderPopover();
      rpc.call('preferences.set', { locale: state.localePref, actor_kind: 'human', actor_id: 'router-ui', reason: 'locale change' }, activeLocale())
        .then(function () { return sync(false); })
        .catch(function () {});
    }

    function runDiagnose(url) {
      var target = url || state.diagInput || 'https://api.anthropic.com';
      state.diagInput = target;
      return rpc.call('diagnose', { url: target, timeout_ms: 2000 }, activeLocale()).then(function (env) {
        state.lastEnvelope = env;
        if (env.ok && env.facts && env.facts.host) {
          state.diagReport = env.facts;
        }
        renderApp();
        return env;
      });
    }

    function bindEvents() {
      if (mqDark) {
        var onMq = function () { if (state.themeMode === 'system') applyThemeAtomic(); };
        if (typeof mqDark.addEventListener === 'function') mqDark.addEventListener('change', onMq);
        else if (typeof mqDark.addListener === 'function') mqDark.addListener(onMq);
      }

      appEl.addEventListener('click', function (ev) {
        var btn = ev.target && ev.target.closest ? ev.target.closest('[data-action]') : null;
        if (!btn) return;
        var act = btn.getAttribute('data-action');
        if (act === 'go-tab') {
          state.tab = btn.getAttribute('data-tab');
          renderApp();
          return;
        }
        if (act === 'toggle-power') {
          state.enabled = !state.enabled;
          renderApp();
          return;
        }
        if (act === 'set-mode') {
          var nextMode = btn.getAttribute('data-mode');
          state.mode = nextMode;
          renderApp();
          rpc.call('mode.set', { mode: nextMode, actor_kind: 'human', actor_id: 'router-ui', reason: 'router ui mode switch' }, activeLocale())
            .then(function (env) { state.lastEnvelope = env; return sync(false); });
          return;
        }
        if (act === 'select-node') {
          var out = btn.getAttribute('data-node');
          state.selectedOutbound = out;
          renderApp();
          rpc.call('node.select', { outbound: out, actor_kind: 'human', actor_id: 'router-ui', reason: 'router ui node select' }, activeLocale())
            .then(function (env) { state.lastEnvelope = env; return sync(false); });
          return;
        }
        if (act === 'toggle-import') {
          state.showImport = !state.showImport;
          renderApp();
          return;
        }
        if (act === 'toggle-advanced') {
          state.showAdvanced = !state.showAdvanced;
          renderApp();
          return;
        }
        if (act === 'run-import') {
          var ta = document.getElementById('router-import-input');
          var payload = ta ? ta.value : state.importText;
          state.importText = payload;
          rpc.call('nodes.import', { payload: payload, actor_kind: 'human', actor_id: 'router-ui', reason: 'router ui import' }, activeLocale())
            .then(function (env) {
              state.lastEnvelope = env;
              state.importNotice = I18n.renderEnvelopeMessage(env, state.localePref);
              return sync(true);
            });
          return;
        }
        if (act === 'run-diag') {
          var inp = document.getElementById('router-diag-url');
          runDiagnose(inp ? inp.value : state.diagInput);
          return;
        }
        if (act === 'preempt') {
          rpc.call('human.preempt', { actor_id: 'router-owner', reason: 'router ui preempt' }, activeLocale())
            .then(function (env) {
              state.lastEnvelope = env;
              state.leases = [];
              state.proxies = [];
              return sync(true);
            });
          return;
        }
        if (act === 'revoke-proxy') {
          rpc.call('isolated_proxy.revoke', { proxy_id: btn.getAttribute('data-id'), actor_kind: 'human', actor_id: 'router-ui', reason: 'router ui revoke proxy' }, activeLocale())
            .then(function (env) { state.lastEnvelope = env; return sync(true); });
          return;
        }
        if (act === 'revoke-lease') {
          rpc.call('lease.revoke', { lease_id: btn.getAttribute('data-id'), actor_kind: 'human', actor_id: 'router-ui', reason: 'router ui revoke lease' }, activeLocale())
            .then(function (env) { state.lastEnvelope = env; return sync(true); });
          return;
        }
        if (act === 'rollback') {
          rpc.call('rollback', { actor_kind: 'human', actor_id: 'router-ui', reason: 'router ui rollback' }, activeLocale())
            .then(function (env) { state.lastEnvelope = env; return sync(true); });
          return;
        }
        if (act === 'toggle-lan') {
          state.allowLan = !state.allowLan;
          renderApp();
          return;
        }
        if (act === 'copy-text') {
          var val = btn.getAttribute('data-copy-val') || '';
          var k = btn.getAttribute('data-copy-key') || '';
          if (root.navigator && root.navigator.clipboard && root.navigator.clipboard.writeText) {
            root.navigator.clipboard.writeText(val).catch(function () {});
          }
          state.copiedKey = k;
          renderApp();
          return;
        }
        if (act === 'open-lang') {
          state.activePopover = 'lang';
          state.langSearch = '';
          renderPopover();
          var sInp = document.getElementById('router-lang-search');
          if (sInp) sInp.focus();
          return;
        }
        if (act === 'open-theme') {
          state.activePopover = 'theme';
          renderPopover();
        }
      });

      appEl.addEventListener('input', function (ev) {
        var t = ev.target;
        if (!t) return;
        if (t.id === 'router-node-filter') {
          state.nodeFilter = t.value;
          var list = appEl.querySelector('.hairline-list');
          if (list) {
            var q = state.nodeFilter.trim().toLowerCase();
            var rows = '';
            var i;
            for (i = 0; i < state.nodes.length; i += 1) {
              var n = state.nodes[i];
              var city = nodeCity(n);
              if (q && n.name.toLowerCase().indexOf(q) === -1 && n.iso.toLowerCase().indexOf(q) === -1 && city.toLowerCase().indexOf(q) === -1) continue;
              var sel = n.name === state.selectedOutbound;
              var proto = PROTO_LABELS[n.protocol] || String(n.protocol || '').toUpperCase();
              rows +=
                '<button type="button" class="node-row-btn' + (sel ? ' is-selected' : '') + '" data-action="select-node" data-node="' + esc(n.name) + '">' +
                  '<span class="row-lead"><span class="iso-pill tech-ltr" data-tech-field="1" dir="ltr">' + esc(n.iso) + '</span>' +
                  '<span class="row-main"><span>' + esc(city) + '</span><span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(proto) + '</span></span></span>' +
                  '<span class="row-actions"><span class="mono tabular-nums tech-ltr" data-tech-field="1" dir="ltr">' + esc(n.rttMs + ' ms') + '</span>' + (sel ? iconSvg('check', 16) : '') + '</span>' +
                '</button>';
            }
            list.innerHTML = rows;
          }
          return;
        }
        if (t.id === 'router-diag-url') {
          state.diagInput = t.value;
        } else if (t.id === 'router-import-input') {
          state.importText = t.value;
        }
      });

      popoverEl.addEventListener('click', function (ev) {
        if (ev.target === popoverEl) {
          state.activePopover = null;
          renderPopover();
          return;
        }
        var btn = ev.target && ev.target.closest ? ev.target.closest('[data-action]') : null;
        if (!btn) return;
        var act = btn.getAttribute('data-action');
        if (act === 'close-popover') {
          state.activePopover = null;
          renderPopover();
        } else if (act === 'pick-lang') {
          setLocalePref(btn.getAttribute('data-opt-id'));
        } else if (act === 'pick-theme') {
          setThemeMode(btn.getAttribute('data-theme-id'));
          state.activePopover = null;
          renderPopover();
        }
      });

      popoverEl.addEventListener('input', function (ev) {
        if (ev.target && ev.target.id === 'router-lang-search') {
          state.langSearch = ev.target.value;
          var body = popoverEl.querySelector('.popover-body');
          if (body) {
            var sysCode = I18n.detectSystemLocale();
            var sysEntry = I18n.findLanguageEntry(sysCode);
            var sysEndonym = sysEntry ? sysEntry.endonym : 'English';
            var html =
              '<button type="button" class="popover-opt' + (state.localePref === 'system' ? ' is-selected' : '') + '" data-action="pick-lang" data-opt-id="system">' +
                '<span class="popover-opt-title">' + esc(tr('lang.followSystem', { detected: sysEndonym })) + '</span>' +
              '</button>';
            var matches = I18n.searchLanguages(state.langSearch);
            var i;
            for (i = 0; i < matches.length; i += 1) {
              var item = matches[i];
              html +=
                '<button type="button" class="popover-opt' + (state.localePref === item.code ? ' is-selected' : '') + '" data-action="pick-lang" data-opt-id="' + esc(item.code) + '">' +
                  '<span class="popover-opt-title" dir="' + item.dir + '">' + esc(item.endonym) + '</span>' +
                  '<span class="popover-opt-sub">' + esc(item.builtin ? tr('lang.builtinTag') : item.englishName) + '</span>' +
                '</button>';
            }
            body.innerHTML = html;
          }
        }
      });
    }

    function init() {
      bindEvents();
      applyThemeAtomic();
      renderApp();
      renderPopover();
      sync(true).catch(function () {});
    }

    root.__FLX_ROUTER_TEST_API__ = {
      setThemeMode: setThemeMode,
      setLocale: setLocalePref,
      setTab: function (tab) {
        state.tab = tab;
        renderApp();
      },
      openThemePopover: function () {
        state.activePopover = 'theme';
        renderPopover();
      },
      openLanguagePopover: function () {
        state.activePopover = 'lang';
        state.langSearch = '';
        renderPopover();
      },
      closePopover: function () {
        state.activePopover = null;
        renderPopover();
      },
      setLeases: function (leases, proxies) {
        state.leases = Array.isArray(leases) ? leases : [];
        state.proxies = Array.isArray(proxies) ? proxies : [];
        renderApp();
      },
      ingestEnvelope: function (env) {
        state.lastEnvelope = RpcMod.parseEnvelope(env);
        renderApp();
      },
      runDiagnose: runDiagnose,
      syncIncremental: function (force) {
        return sync(Boolean(force));
      },
      getRpcCallCounts: function () {
        return rpc.getCallCounts();
      },
      rerenderSameState: function () {
        return renderApp();
      },
      getState: function () {
        return Object.assign({}, state);
      }
    };

    init();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', createRouterConsole);
  } else {
    createRouterConsole();
  }
})(window);
