/*
 * flx Interactive Prototype Application Controller
 * Features:
 * - Tri-State Theme (System / Light / Dark) with live matchMedia & atomic zero-FOUC flip
 * - Global All-Language Anti-Lost Searchable Popover (zh-Hans, en, ja, de, ar live + global index)
 * - Deterministic renderSignature + Keyed In-Place DOM Reconciliation (0 mutations on equivalent frames)
 * - Dual-Layer Kernel Envelope / Triplet i18n Rendering
 * - Five Form Factors (desktop, mobile, tv, router-compact, extension) + TV D-Pad Keyboard Navigation
 * - Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (global) {
  'use strict';

  var Icons = global.FlxIcons;
  var I18n = global.FlxI18n;
  var Kernel = global.FlxKernel;

  var MODES = ['smart', 'global', 'direct'];
  var FORM_FACTORS = ['desktop', 'mobile', 'tv', 'router-compact', 'extension'];
  var THEME_MODES = ['system', 'light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];
  var VALID_THEMES = {
    system: 1,
    light: 1,
    dark: 1,
    midnight: 1,
    'warm-paper': 1,
    'high-contrast': 1
  };

  /* ---------- Idempotent DOM Helpers (Zero Spurious Mutations) ---------- */

  function setText(el, text) {
    var next = String(text === undefined || text === null ? '' : text);
    if (el.textContent !== next) {
      el.textContent = next;
    }
  }

  function setAttr(el, name, val) {
    var next = String(val);
    if (el.getAttribute(name) !== next) {
      el.setAttribute(name, next);
    }
  }

  function setClass(el, cls, active) {
    var want = Boolean(active);
    if (el.classList.contains(cls) !== want) {
      el.classList.toggle(cls, want);
    }
  }

  function setHidden(el, hidden) {
    var want = Boolean(hidden);
    if (el.hidden !== want) {
      el.hidden = want;
    }
  }

  function setStyle(el, prop, val) {
    if (el.style[prop] !== val) {
      el.style[prop] = val;
    }
  }

  function setIconHtml(el, iconName, size) {
    var sig = iconName + ':' + size;
    if (el.getAttribute('data-icon-sig') !== sig) {
      el.setAttribute('data-icon-sig', sig);
      el.innerHTML = Icons.svgMarkup(iconName, size);
    }
  }

  function reconcileKeyedList(container, items, getKey, createNode, updateNode) {
    var existingByKey = {};
    var i;
    for (i = 0; i < container.children.length; i += 1) {
      var child = container.children[i];
      var k = child.getAttribute('data-key');
      if (k !== null) {
        existingByKey[k] = child;
      }
    }

    var desiredKeys = {};
    var orderedNodes = [];
    for (i = 0; i < items.length; i += 1) {
      var item = items[i];
      var key = String(getKey(item, i));
      desiredKeys[key] = true;
      var node = existingByKey[key];
      if (!node) {
        node = createNode(item, i);
        node.setAttribute('data-key', key);
      }
      updateNode(node, item, i);
      orderedNodes.push(node);
    }

    for (i = container.children.length - 1; i >= 0; i -= 1) {
      var cur = container.children[i];
      var ck = cur.getAttribute('data-key');
      if (!desiredKeys[ck]) {
        container.removeChild(cur);
      }
    }

    for (i = 0; i < orderedNodes.length; i += 1) {
      var target = orderedNodes[i];
      if (container.children[i] !== target) {
        container.insertBefore(target, container.children[i] || null);
      }
    }
  }

  /* ---------- URL Query Bootstrap ---------- */

  function parseQuery() {
    var out = {};
    var raw = global.location.search.replace(/^\?/, '');
    if (!raw) return out;
    var parts = raw.split('&');
    var i;
    for (i = 0; i < parts.length; i += 1) {
      if (!parts[i]) continue;
      var kv = parts[i].split('=');
      out[decodeURIComponent(kv[0])] = decodeURIComponent(kv[1] || '');
    }
    return out;
  }

  /* ---------- Application State ---------- */

  var query = parseQuery();
  var rootEl = document.documentElement;
  var initialThemeMode = rootEl.getAttribute('data-theme-mode') || 'system';
  var initialLang = query.lang || 'zh-Hans';
  var initialDir = query.dir === 'rtl' ? 'rtl' : null;
  var initialFf = rootEl.getAttribute('data-form-factor') || 'desktop';
  var initialInspectorOpen = query.inspector === '1' || query.inspector === 'true';
  var initialInspectorTab = query.tab || 'nodes';
  if (initialInspectorTab !== 'nodes' && initialInspectorTab !== 'route' && initialInspectorTab !== 'leases') {
    initialInspectorTab = 'nodes';
  }
  var initialLeases = query.leases === '0' ? [] : Kernel.createInitialLeases(initialLang);

  var state = {
    connected: query.connected !== '0',
    mode: query.mode === 'global' || query.mode === 'direct' ? query.mode : 'smart',
    nodeId: query.node || 'jp-tyo-01',
    formFactor: initialFf,
    themeMode: initialThemeMode,
    resolvedTheme: rootEl.getAttribute('data-theme') || 'light',
    langPref: initialLang,
    explicitDir: initialDir,
    inspectorOpen: initialInspectorOpen,
    inspectorTab: initialInspectorTab,
    compactView: 'overview',
    nodeFilter: '',
    advancedOpen: false,
    mtu: '1420',
    dohEndpoint: 'https://dns.google/dns-query',
    fakeIpCidr: '198.18.0.0/15',
    multiplex: true,
    ipv6: true,
    dnsPolicy: 'auto',
    leasePolicy: '15m',
    launchAtLogin: true,
    allowLan: false,
    routeHost: 'api.anthropic.com',
    routeProfile: 'default',
    diagnostics: Kernel.runRouteDiagnostics('api.anthropic.com', 'smart', query.node || 'jp-tyo-01', 'default', initialLang),
    leases: initialLeases,
    leaseReceipt: null,
    activeTabDomain: 'github.com',
    tvFocusIndex: 0,
    modalOpen: false,
    popover: null,
    langSearch: ''
  };

  var lastRenderSignature = '';
  var domCache = {
    builtForFf: null,
    refs: {}
  };

  /* ---------- Six-Theme Engine (Atomic Root Attribute Flip, Zero FOUC) ---------- */

  var darkMediaQuery = global.matchMedia ? global.matchMedia('(prefers-color-scheme: dark)') : null;

  function resolveTheme(mode) {
    if (mode && mode !== 'system' && VALID_THEMES[mode]) return mode;
    return (darkMediaQuery && darkMediaQuery.matches) ? 'dark' : 'light';
  }

  function resolveColorScheme(resolved) {
    return (resolved === 'light' || resolved === 'warm-paper') ? 'light' : 'dark';
  }

  function applyThemeAtomic(mode, persist) {
    var nextMode = (mode && VALID_THEMES[mode]) ? mode : 'system';
    var nextResolved = resolveTheme(nextMode);
    var nextScheme = resolveColorScheme(nextResolved);
    state.themeMode = nextMode;
    state.resolvedTheme = nextResolved;
    setAttr(rootEl, 'data-theme-mode', nextMode);
    setAttr(rootEl, 'data-theme', nextResolved);
    if (rootEl.style.colorScheme !== nextScheme) {
      rootEl.style.colorScheme = nextScheme;
    }
    if (persist) {
      try {
        global.localStorage.setItem('flx.themeMode', nextMode);
      } catch (e) {}
    }
  }

  function makeThemeSwatch(themeId) {
    var sw = document.createElement('span');
    sw.className = 'theme-swatch is-' + themeId;
    sw.setAttribute('aria-hidden', 'true');
    if (themeId === 'system') {
      setIconHtml(sw, 'monitor', 11);
    } else {
      var dot = document.createElement('span');
      dot.className = 'theme-swatch-dot';
      sw.appendChild(dot);
    }
    return sw;
  }

  function updateThemeSwatch(sw, themeId, extraClass) {
    var cls = 'theme-swatch is-' + themeId + (extraClass ? ' ' + extraClass : '');
    if (sw.className !== cls) {
      sw.className = cls;
    }
    if (themeId === 'system') {
      setIconHtml(sw, 'monitor', 11);
    } else if (sw.getAttribute('data-icon-sig') || !sw.querySelector('.theme-swatch-dot')) {
      sw.removeAttribute('data-icon-sig');
      sw.innerHTML = '<span class="theme-swatch-dot"></span>';
    }
  }

  function handleSystemThemeChange() {
    if (state.themeMode === 'system') {
      applyThemeAtomic('system', false);
      render(false);
    }
  }

  if (darkMediaQuery) {
    if (typeof darkMediaQuery.addEventListener === 'function') {
      darkMediaQuery.addEventListener('change', handleSystemThemeChange);
    } else if (typeof darkMediaQuery.addListener === 'function') {
      darkMediaQuery.addListener(handleSystemThemeChange);
    }
  }

  /* ---------- Deterministic Render Signature ---------- */

  function computeRenderSignature(s) {
    var leaseSig = [];
    var i;
    for (i = 0; i < s.leases.length; i += 1) {
      leaseSig.push(s.leases[i].id + ':' + s.leases[i].port + ':' + s.leases[i].ttlText);
    }
    var receiptCode = s.leaseReceipt ? (s.leaseReceipt.code + ':' + I18n.renderEnvelopeMessage(s.leaseReceipt, s.langPref)) : '';
    var diagMsg = s.diagnostics && s.diagnostics.envelope
      ? (s.diagnostics.envelope.code + ':' + I18n.renderEnvelopeMessage(s.diagnostics.envelope, s.langPref) + ':' + I18n.renderEnvelopeNextAction(s.diagnostics.envelope, s.langPref))
      : '';
    var popSig = s.popover ? (s.popover.kind + ':' + s.langSearch) : '';
    return [
      s.connected ? '1' : '0',
      s.mode,
      s.nodeId,
      s.formFactor,
      s.themeMode,
      s.resolvedTheme,
      s.langPref,
      s.explicitDir || '',
      s.inspectorOpen ? '1' : '0',
      s.inspectorTab,
      s.compactView,
      s.nodeFilter,
      s.advancedOpen ? '1' : '0',
      s.multiplex ? '1' : '0',
      s.ipv6 ? '1' : '0',
      s.dnsPolicy,
      s.leasePolicy,
      s.launchAtLogin ? '1' : '0',
      s.allowLan ? '1' : '0',
      s.routeHost,
      s.routeProfile,
      diagMsg,
      leaseSig.join(','),
      receiptCode,
      s.activeTabDomain,
      String(s.tvFocusIndex),
      s.modalOpen ? '1' : '0',
      popSig
    ].join('|');
  }

  /* ---------- Language & Direction Helpers ---------- */

  function currentLocale() {
    return I18n.resolveCatalogLocale(state.langPref);
  }

  function currentDir() {
    return I18n.resolveDirection(state.langPref, state.explicitDir);
  }

  function tr(key, params) {
    return I18n.t(state.langPref, key, params);
  }

  function currentLangLabel() {
    if (state.langPref === 'system') {
      var sys = I18n.detectSystemLocale();
      var sysEntry = I18n.findLanguageEntry(sys);
      return tr('lang.followSystem', { detected: sysEntry ? sysEntry.endonym : sys });
    }
    var entry = I18n.findLanguageEntry(state.langPref);
    return entry ? entry.endonym : state.langPref;
  }

  /* ---------- Popover Controller (Custom Frosted-Glass, Zero Native <select>) ---------- */

  var popoverLayer = document.getElementById('flx-popover-layer');
  var modalLayer = document.getElementById('flx-modal-layer');

  function closePopover() {
    if (!state.popover) return;
    state.popover = null;
    state.langSearch = '';
    render(false);
  }

  function openPopover(kind, anchorEl) {
    var rect = anchorEl.getBoundingClientRect();
    state.popover = {
      kind: kind,
      rect: {
        top: rect.top,
        bottom: rect.bottom,
        left: rect.left,
        right: rect.right,
        width: rect.width
      }
    };
    state.langSearch = '';
    render(false);
    if (kind === 'language') {
      var searchInput = popoverLayer.querySelector('.popover-search-input');
      if (searchInput) {
        searchInput.focus();
      }
    }
  }

  popoverLayer.addEventListener('click', function (ev) {
    if (ev.target === popoverLayer) {
      closePopover();
    }
  });

  function renderPopover() {
    if (!state.popover) {
      setHidden(popoverLayer, true);
      return;
    }
    setHidden(popoverLayer, false);

    var panel = popoverLayer.querySelector('.popover-panel');
    if (!panel) {
      panel = document.createElement('div');
      panel.className = 'popover-panel';
      panel.setAttribute('role', 'listbox');

      var searchWrap = document.createElement('div');
      searchWrap.className = 'popover-search-wrap';
      var searchShell = document.createElement('div');
      searchShell.className = 'input-shell';
      var searchIcon = document.createElement('span');
      setIconHtml(searchIcon, 'search', 16);
      var searchInput = document.createElement('input');
      searchInput.type = 'text';
      searchInput.className = 'text-input popover-search-input';
      searchInput.addEventListener('input', function () {
        state.langSearch = searchInput.value;
        render(false);
      });
      searchShell.appendChild(searchIcon);
      searchShell.appendChild(searchInput);
      searchWrap.appendChild(searchShell);

      var list = document.createElement('div');
      list.className = 'popover-list';

      panel.appendChild(searchWrap);
      panel.appendChild(list);
      popoverLayer.appendChild(panel);
    }

    var searchWrapEl = panel.querySelector('.popover-search-wrap');
    var searchInputEl = panel.querySelector('.popover-search-input');
    var listEl = panel.querySelector('.popover-list');
    var kind = state.popover.kind;
    var isLang = kind === 'language';
    setHidden(searchWrapEl, !isLang);
    if (isLang) {
      setAttr(searchInputEl, 'placeholder', tr('lang.searchPlaceholder'));
      if (searchInputEl.value !== state.langSearch) {
        searchInputEl.value = state.langSearch;
      }
    }

    var options = [];
    var i;
    if (kind === 'formFactor') {
      for (i = 0; i < FORM_FACTORS.length; i += 1) {
        options.push({
          id: FORM_FACTORS[i],
          label: tr('ff.' + FORM_FACTORS[i]),
          sub: FORM_FACTORS[i],
          meta: '',
          selected: state.formFactor === FORM_FACTORS[i]
        });
      }
    } else if (kind === 'node') {
      for (i = 0; i < Kernel.NODES.length; i += 1) {
        var n = Kernel.NODES[i];
        options.push({
          id: n.id,
          label: n.iso + ' ' + tr(n.cityKey),
          sub: n.protocol + ' · ' + tr(n.capKey),
          meta: n.rtt + ' ms',
          selected: state.nodeId === n.id
        });
      }
    } else if (kind === 'probeProfile') {
      var profs = [
        { id: 'default', label: tr('route.profileDefault') },
        { id: 'bypass', label: tr('route.profileBypass') },
        { id: 'ai-port', label: tr('route.profileAiPort') }
      ];
      for (i = 0; i < profs.length; i += 1) {
        options.push({
          id: profs[i].id,
          label: profs[i].label,
          sub: '',
          meta: '',
          selected: state.routeProfile === profs[i].id
        });
      }
    } else if (kind === 'dnsPolicy') {
      options.push({ id: 'auto', label: tr('prefs.dnsAuto'), sub: '', meta: '', selected: state.dnsPolicy === 'auto' });
      options.push({ id: 'system', label: tr('prefs.dnsSystem'), sub: '', meta: '', selected: state.dnsPolicy === 'system' });
    } else if (kind === 'leasePolicy') {
      options.push({ id: '15m', label: tr('prefs.lease15'), sub: '', meta: '', selected: state.leasePolicy === '15m' });
      options.push({ id: '30m', label: tr('prefs.lease30'), sub: '', meta: '', selected: state.leasePolicy === '30m' });
      options.push({ id: 'strict', label: tr('prefs.leaseStrict'), sub: '', meta: '', selected: state.leasePolicy === 'strict' });
    } else if (kind === 'theme') {
      for (i = 0; i < THEME_MODES.length; i += 1) {
        var tmId = THEME_MODES[i];
        options.push({
          id: tmId,
          label: tr('theme.' + tmId),
          sub: tr('theme.desc.' + tmId),
          meta: '',
          swatch: tmId,
          selected: state.themeMode === tmId
        });
      }
    } else if (kind === 'language') {
      /* Anti-Lost Law: First item ALWAYS pinned to Follow System (<detected native endonym>) */
      var detectedCode = I18n.detectSystemLocale();
      var detectedEntry = I18n.findLanguageEntry(detectedCode);
      var detectedLabel = detectedEntry ? detectedEntry.endonym : detectedCode;
      if (!state.langSearch.trim()) {
        options.push({
          id: 'system',
          label: tr('lang.followSystem', { detected: detectedLabel }),
          sub: detectedCode,
          meta: 'AUTO',
          selected: state.langPref === 'system',
          endonymFixed: true
        });
      }
      var matches = I18n.searchLanguages(state.langSearch);
      for (i = 0; i < matches.length; i += 1) {
        var m = matches[i];
        options.push({
          id: m.code,
          /* Always native endonym, NEVER translated */
          label: m.endonym,
          sub: m.englishName + ' · ' + m.code,
          meta: (m.dir === 'rtl' ? 'RTL · ' : '') + (m.builtin ? tr('lang.builtinTag') : tr('lang.onDemandTag')),
          selected: state.langPref === m.code
        });
      }
    }

    reconcileKeyedList(
      listEl,
      options,
      function (opt) { return kind + ':' + opt.id; },
      function () {
        var btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'popover-option';
        btn.setAttribute('role', 'option');

        var lead = document.createElement('span');
        lead.className = 'popover-opt-lead';
        var swatchSlot = document.createElement('span');
        swatchSlot.className = 'theme-swatch popover-opt-swatch';
        swatchSlot.hidden = true;

        var main = document.createElement('span');
        main.className = 'popover-opt-main';
        var title = document.createElement('span');
        title.className = 'popover-opt-title';
        var sub = document.createElement('span');
        sub.className = 'popover-opt-sub';
        main.appendChild(title);
        main.appendChild(sub);
        lead.appendChild(swatchSlot);
        lead.appendChild(main);

        var right = document.createElement('span');
        right.className = 'popover-opt-meta tabular-nums';
        var metaText = document.createElement('span');
        metaText.className = 'popover-opt-meta-text';
        var checkSlot = document.createElement('span');
        checkSlot.className = 'popover-opt-check';
        right.appendChild(metaText);
        right.appendChild(checkSlot);

        btn.appendChild(lead);
        btn.appendChild(right);

        btn.addEventListener('click', function () {
          var chosenId = btn.getAttribute('data-opt-id');
          var chosenKind = btn.getAttribute('data-opt-kind');
          handlePopoverSelect(chosenKind, chosenId);
        });
        return btn;
      },
      function (btn, opt) {
        setAttr(btn, 'data-opt-id', opt.id);
        setAttr(btn, 'data-opt-kind', kind);
        setAttr(btn, 'aria-selected', opt.selected ? 'true' : 'false');
        setClass(btn, 'is-selected', opt.selected);
        var swEl = btn.querySelector('.popover-opt-swatch');
        if (opt.swatch) {
          setHidden(swEl, false);
          updateThemeSwatch(swEl, opt.swatch, 'popover-opt-swatch');
        } else {
          setHidden(swEl, true);
        }
        setText(btn.querySelector('.popover-opt-title'), opt.label);
        var subEl = btn.querySelector('.popover-opt-sub');
        setText(subEl, opt.sub);
        setHidden(subEl, !opt.sub);
        var metaEl = btn.querySelector('.popover-opt-meta-text');
        setText(metaEl, opt.meta);
        setHidden(metaEl, !opt.meta);
        var chk = btn.querySelector('.popover-opt-check');
        if (opt.selected) {
          setIconHtml(chk, 'check', 16);
          setHidden(chk, false);
        } else {
          setHidden(chk, true);
        }
      }
    );

    /* Position popover within viewport bounds */
    var r = state.popover.rect;
    var vw = global.innerWidth || 1280;
    var vh = global.innerHeight || 800;
    var topPos = r.bottom + 6;
    if (topPos + 280 > vh && r.top > 240) {
      topPos = Math.max(12, r.top - 280);
    }
    var panelW = Math.min(300, vw - 24);
    var startPos = currentDir() === 'rtl'
      ? Math.max(12, Math.min(vw - panelW - 12, vw - r.right))
      : Math.max(12, Math.min(vw - panelW - 12, r.left));

    setStyle(panel, 'insetBlockStart', Math.round(topPos) + 'px');
    setStyle(panel, 'insetInlineStart', Math.round(startPos) + 'px');
    setStyle(panel, 'inlineSize', Math.round(panelW) + 'px');
  }

  function handlePopoverSelect(kind, id) {
    if (kind === 'formFactor') {
      state.formFactor = id;
      setAttr(rootEl, 'data-form-factor', id);
    } else if (kind === 'node') {
      state.nodeId = id;
      state.diagnostics = Kernel.runRouteDiagnostics(state.routeHost, state.mode, state.nodeId, state.routeProfile, state.langPref);
    } else if (kind === 'probeProfile') {
      state.routeProfile = id;
      state.diagnostics = Kernel.runRouteDiagnostics(state.routeHost, state.mode, state.nodeId, state.routeProfile, state.langPref);
    } else if (kind === 'dnsPolicy') {
      state.dnsPolicy = id;
    } else if (kind === 'leasePolicy') {
      state.leasePolicy = id;
    } else if (kind === 'theme') {
      applyThemeAtomic(id, true);
    } else if (kind === 'language') {
      state.langPref = id;
      state.explicitDir = null;
      refreshKernelLocale();
    }
    state.popover = null;
    state.langSearch = '';
    render(false);
  }

  function refreshKernelLocale() {
    state.diagnostics = Kernel.runRouteDiagnostics(state.routeHost, state.mode, state.nodeId, state.routeProfile, state.langPref);
    if (state.leases.length > 0) {
      var preservedIds = {};
      var i;
      for (i = 0; i < state.leases.length; i += 1) {
        preservedIds[state.leases[i].id] = true;
      }
      var fresh = Kernel.createInitialLeases(state.langPref);
      var filtered = [];
      for (i = 0; i < fresh.length; i += 1) {
        if (preservedIds[fresh[i].id]) filtered.push(fresh[i]);
      }
      state.leases = filtered;
    }
  }

  /* ---------- Preferences Modal (Strict Flex Scroll Chain + Auto-Save) ---------- */

  modalLayer.addEventListener('click', function (ev) {
    if (ev.target === modalLayer) {
      state.modalOpen = false;
      render(false);
    }
  });

  function renderModal() {
    if (!state.modalOpen) {
      setHidden(modalLayer, true);
      return;
    }
    setHidden(modalLayer, false);

    var dialog = modalLayer.querySelector('.modal-dialog');
    if (!dialog) {
      dialog = document.createElement('div');
      dialog.className = 'modal-dialog';
      dialog.setAttribute('role', 'dialog');
      dialog.setAttribute('aria-modal', 'true');

      var header = document.createElement('div');
      header.className = 'modal-header';
      var titleCol = document.createElement('div');
      var h2 = document.createElement('h2');
      h2.className = 'modal-title';
      var sub = document.createElement('p');
      sub.className = 'modal-subtitle';
      titleCol.appendChild(h2);
      titleCol.appendChild(sub);
      var closeBtn = document.createElement('button');
      closeBtn.type = 'button';
      closeBtn.className = 'icon-btn modal-close-btn';
      setIconHtml(closeBtn, 'close', 18);
      closeBtn.addEventListener('click', function () {
        state.modalOpen = false;
        render(false);
      });
      header.appendChild(titleCol);
      header.appendChild(closeBtn);

      var body = document.createElement('div');
      body.className = 'modal-body';

      /* Row 1: Native 6-Theme Swatch Grid (Zero native <select>, instant auto-save) */
      var themeField = document.createElement('div');
      themeField.className = 'field-group';
      var themeLabel = document.createElement('label');
      themeLabel.className = 'field-label modal-theme-label';
      var themeGrid = document.createElement('div');
      themeGrid.className = 'theme-multi-grid';
      themeGrid.setAttribute('role', 'radiogroup');
      THEME_MODES.forEach(function (tm) {
        var b = document.createElement('button');
        b.type = 'button';
        b.className = 'theme-multi-btn';
        b.setAttribute('data-theme-choice', tm);
        var sw = makeThemeSwatch(tm);
        var lbl = document.createElement('span');
        lbl.className = 'theme-multi-label';
        b.appendChild(sw);
        b.appendChild(lbl);
        b.addEventListener('click', function () {
          applyThemeAtomic(tm, true);
          render(false);
        });
        themeGrid.appendChild(b);
      });
      themeField.appendChild(themeLabel);
      themeField.appendChild(themeGrid);

      /* Row 2: Anti-Lost Language Picker */
      var grid1 = document.createElement('div');
      grid1.className = 'form-grid is-single';

      var langField = document.createElement('div');
      langField.className = 'field-group';
      var langLabel = document.createElement('label');
      langLabel.className = 'field-label modal-lang-label';
      var langTrigger = document.createElement('button');
      langTrigger.type = 'button';
      langTrigger.className = 'popover-trigger is-full modal-lang-trigger';
      var langText = document.createElement('span');
      langText.className = 'modal-lang-text';
      var langCaret = document.createElement('span');
      setIconHtml(langCaret, 'chevronDown', 16);
      langTrigger.appendChild(langText);
      langTrigger.appendChild(langCaret);
      langTrigger.addEventListener('click', function () {
        openPopover('language', langTrigger);
      });
      langField.appendChild(langLabel);
      langField.appendChild(langTrigger);

      grid1.appendChild(langField);

      /* Row 2: DNS Policy + AI Lease Policy (Grid align-items: end, custom popovers) */
      var grid2 = document.createElement('div');
      grid2.className = 'form-grid';

      var dnsField = document.createElement('div');
      dnsField.className = 'field-group';
      var dnsLabel = document.createElement('label');
      dnsLabel.className = 'field-label modal-dns-label';
      var dnsTrigger = document.createElement('button');
      dnsTrigger.type = 'button';
      dnsTrigger.className = 'popover-trigger is-full modal-dns-trigger';
      var dnsText = document.createElement('span');
      dnsText.className = 'modal-dns-text';
      var dnsCaret = document.createElement('span');
      setIconHtml(dnsCaret, 'chevronDown', 16);
      dnsTrigger.appendChild(dnsText);
      dnsTrigger.appendChild(dnsCaret);
      dnsTrigger.addEventListener('click', function () {
        openPopover('dnsPolicy', dnsTrigger);
      });
      dnsField.appendChild(dnsLabel);
      dnsField.appendChild(dnsTrigger);

      var leasePolField = document.createElement('div');
      leasePolField.className = 'field-group';
      var leasePolLabel = document.createElement('label');
      leasePolLabel.className = 'field-label modal-lease-pol-label';
      var leasePolTrigger = document.createElement('button');
      leasePolTrigger.type = 'button';
      leasePolTrigger.className = 'popover-trigger is-full modal-lease-pol-trigger';
      var leasePolText = document.createElement('span');
      leasePolText.className = 'modal-lease-pol-text';
      var leasePolCaret = document.createElement('span');
      setIconHtml(leasePolCaret, 'chevronDown', 16);
      leasePolTrigger.appendChild(leasePolText);
      leasePolTrigger.appendChild(leasePolCaret);
      leasePolTrigger.addEventListener('click', function () {
        openPopover('leasePolicy', leasePolTrigger);
      });
      leasePolField.appendChild(leasePolLabel);
      leasePolField.appendChild(leasePolTrigger);

      grid2.appendChild(dnsField);
      grid2.appendChild(leasePolField);

      /* Instant Auto-Save Switches (No Save button!) */
      var switchesWrap = document.createElement('div');
      switchesWrap.className = 'secondary-rows';

      function makeSwitchRow(cls, onToggle) {
        var row = document.createElement('div');
        row.className = 'hairline-row';
        var lbl = document.createElement('span');
        lbl.className = 'hairline-value ' + cls + '-lbl';
        var sw = document.createElement('button');
        sw.type = 'button';
        sw.className = 'flx-switch ' + cls + '-sw';
        sw.setAttribute('role', 'switch');
        var knob = document.createElement('span');
        knob.className = 'flx-switch-knob';
        sw.appendChild(knob);
        sw.addEventListener('click', onToggle);
        row.appendChild(lbl);
        row.appendChild(sw);
        return row;
      }

      switchesWrap.appendChild(makeSwitchRow('pref-launch', function () {
        state.launchAtLogin = !state.launchAtLogin;
        render(false);
      }));
      switchesWrap.appendChild(makeSwitchRow('pref-lan', function () {
        state.allowLan = !state.allowLan;
        render(false);
      }));

      body.appendChild(themeField);
      body.appendChild(grid1);
      body.appendChild(grid2);
      body.appendChild(switchesWrap);

      dialog.appendChild(header);
      dialog.appendChild(body);
      modalLayer.appendChild(dialog);
    }

    setText(dialog.querySelector('.modal-title'), tr('prefs.title'));
    setText(dialog.querySelector('.modal-subtitle'), tr('prefs.subtitle'));
    setAttr(dialog.querySelector('.modal-close-btn'), 'aria-label', tr('prefs.close'));
    setText(dialog.querySelector('.modal-theme-label'), tr('theme.label'));
    setText(dialog.querySelector('.modal-lang-label'), tr('lang.label'));
    setText(dialog.querySelector('.modal-lang-text'), currentLangLabel());
    setText(dialog.querySelector('.modal-dns-label'), tr('prefs.dnsMode'));
    setText(dialog.querySelector('.modal-dns-text'), state.dnsPolicy === 'auto' ? tr('prefs.dnsAuto') : tr('prefs.dnsSystem'));
    setText(dialog.querySelector('.modal-lease-pol-label'), tr('prefs.leasePolicy'));
    var lpText = state.leasePolicy === '15m' ? tr('prefs.lease15') : (state.leasePolicy === '30m' ? tr('prefs.lease30') : tr('prefs.leaseStrict'));
    setText(dialog.querySelector('.modal-lease-pol-text'), lpText);

    var themeBtns = dialog.querySelectorAll('[data-theme-choice]');
    var i;
    for (i = 0; i < themeBtns.length; i += 1) {
      var tb = themeBtns[i];
      var choice = tb.getAttribute('data-theme-choice');
      setText(tb.querySelector('.theme-multi-label'), tr('theme.' + choice));
      setClass(tb, 'is-active', state.themeMode === choice);
      setAttr(tb, 'aria-checked', state.themeMode === choice ? 'true' : 'false');
    }

    setText(dialog.querySelector('.pref-launch-lbl'), tr('prefs.launchAtLogin'));
    setAttr(dialog.querySelector('.pref-launch-sw'), 'aria-checked', state.launchAtLogin ? 'true' : 'false');
    setText(dialog.querySelector('.pref-lan-lbl'), tr('prefs.allowLan'));
    setAttr(dialog.querySelector('.pref-lan-sw'), 'aria-checked', state.allowLan ? 'true' : 'false');
  }

  /* ---------- Studio Top Bar Renderer ---------- */

  function renderStudioBar() {
    var ffSlot = document.getElementById('studio-ff-trigger-slot');
    var themeSlot = document.getElementById('studio-theme-slot');
    var langSlot = document.getElementById('studio-lang-trigger-slot');
    var leaseToggle = document.getElementById('studio-lease-toggle');
    var rtlToggle = document.getElementById('studio-rtl-toggle');

    if (!ffSlot.firstChild) {
      var ffBtn = document.createElement('button');
      ffBtn.type = 'button';
      ffBtn.className = 'popover-trigger is-compact studio-ff-btn';
      var ffLbl = document.createElement('span');
      ffLbl.className = 'studio-ff-label';
      var ffCar = document.createElement('span');
      setIconHtml(ffCar, 'chevronDown', 16);
      ffBtn.appendChild(ffLbl);
      ffBtn.appendChild(ffCar);
      ffBtn.addEventListener('click', function () {
        openPopover('formFactor', ffBtn);
      });
      ffSlot.appendChild(ffBtn);
    }
    setText(ffSlot.querySelector('.studio-ff-label'), tr('ff.' + state.formFactor));

    if (!themeSlot.firstChild) {
      var wrap = document.createElement('div');
      wrap.className = 'studio-theme-wrap';

      var seg = document.createElement('div');
      seg.className = 'studio-theme-seg';
      seg.setAttribute('role', 'radiogroup');
      ['system', 'light', 'dark'].forEach(function (tm) {
        var b = document.createElement('button');
        b.type = 'button';
        b.className = 'studio-theme-btn';
        b.setAttribute('data-studio-theme', tm);
        b.addEventListener('click', function () {
          applyThemeAtomic(tm, true);
          render(false);
        });
        seg.appendChild(b);
      });

      var moreBtn = document.createElement('button');
      moreBtn.type = 'button';
      moreBtn.className = 'popover-trigger is-compact studio-theme-more-btn';
      var moreSw = makeThemeSwatch(state.themeMode);
      moreSw.classList.add('studio-theme-swatch');
      var moreLbl = document.createElement('span');
      moreLbl.className = 'studio-theme-more-label';
      var moreCar = document.createElement('span');
      setIconHtml(moreCar, 'chevronDown', 16);
      moreBtn.appendChild(moreSw);
      moreBtn.appendChild(moreLbl);
      moreBtn.appendChild(moreCar);
      moreBtn.addEventListener('click', function () {
        openPopover('theme', moreBtn);
      });

      wrap.appendChild(seg);
      wrap.appendChild(moreBtn);
      themeSlot.appendChild(wrap);
    }
    var stBtns = themeSlot.querySelectorAll('[data-studio-theme]');
    var i;
    for (i = 0; i < stBtns.length; i += 1) {
      var sb = stBtns[i];
      var tmVal = sb.getAttribute('data-studio-theme');
      setText(sb, tr('theme.' + tmVal));
      setClass(sb, 'is-active', state.themeMode === tmVal);
    }
    var studioSw = themeSlot.querySelector('.studio-theme-swatch');
    if (studioSw) {
      updateThemeSwatch(studioSw, state.themeMode, 'studio-theme-swatch');
    }
    setText(themeSlot.querySelector('.studio-theme-more-label'), tr('theme.' + state.themeMode));

    if (!langSlot.firstChild) {
      var lBtn = document.createElement('button');
      lBtn.type = 'button';
      lBtn.className = 'popover-trigger is-compact studio-lang-btn';
      var lIcon = document.createElement('span');
      setIconHtml(lIcon, 'languages', 16);
      var lText = document.createElement('span');
      lText.className = 'studio-lang-label';
      var lCar = document.createElement('span');
      setIconHtml(lCar, 'chevronDown', 16);
      lBtn.appendChild(lIcon);
      lBtn.appendChild(lText);
      lBtn.appendChild(lCar);
      lBtn.addEventListener('click', function () {
        openPopover('language', lBtn);
      });
      langSlot.appendChild(lBtn);
    }
    setText(langSlot.querySelector('.studio-lang-label'), currentLangLabel());

    if (!leaseToggle.getAttribute('data-bound')) {
      leaseToggle.setAttribute('data-bound', '1');
      leaseToggle.addEventListener('click', function () {
        if (state.leases.length > 0) {
          state.leases = [];
          state.leaseReceipt = null;
        } else {
          state.leases = Kernel.createInitialLeases(state.langPref);
          state.leaseReceipt = null;
        }
        render(false);
      });
    }
    setText(leaseToggle, state.leases.length > 0 ? tr('leases.clearDemo') : tr('leases.restoreDemo'));
    setClass(leaseToggle, 'is-active', state.leases.length > 0);

    if (!rtlToggle.getAttribute('data-bound')) {
      rtlToggle.setAttribute('data-bound', '1');
      rtlToggle.addEventListener('click', function () {
        var nowRtl = currentDir() === 'rtl';
        state.explicitDir = nowRtl ? 'ltr' : 'rtl';
        render(false);
      });
    }
    setClass(rtlToggle, 'is-active', currentDir() === 'rtl');
  }

  /* ---------- Actions ---------- */

  function toggleConnected() {
    state.connected = !state.connected;
    render(false);
  }

  function setMode(nextMode) {
    state.mode = nextMode;
    state.diagnostics = Kernel.runRouteDiagnostics(state.routeHost, state.mode, state.nodeId, state.routeProfile, state.langPref);
    render(false);
  }

  function selectNode(nodeId) {
    state.nodeId = nodeId;
    state.diagnostics = Kernel.runRouteDiagnostics(state.routeHost, state.mode, state.nodeId, state.routeProfile, state.langPref);
    render(false);
  }

  function preemptLease(leaseId) {
    var next = [];
    var target = null;
    var i;
    for (i = 0; i < state.leases.length; i += 1) {
      if (state.leases[i].id === leaseId) {
        target = state.leases[i];
      } else {
        next.push(state.leases[i]);
      }
    }
    if (target) {
      state.leases = next;
      state.leaseReceipt = Kernel.createPreemptReceipt(target, state.langPref);
      render(false);
    }
  }

  function openInspectorTo(tab) {
    if (state.formFactor === 'router-compact' || state.formFactor === 'mobile') {
      state.compactView = tab;
    } else {
      state.inspectorOpen = true;
      state.inspectorTab = tab;
    }
    render(false);
  }

  /* ---------- Shared Sub-Panels (Nodes / Route Diagnostics / AI Leases) ---------- */

  function createInspectorSubpanels() {
    var root = document.createElement('div');
    root.className = 'subpanels-host';

    /* 1. Nodes Panel */
    var nodesPanel = document.createElement('div');
    nodesPanel.className = 'subpanel subpanel-nodes';

    var filterShell = document.createElement('div');
    filterShell.className = 'input-shell';
    var fIcon = document.createElement('span');
    setIconHtml(fIcon, 'search', 16);
    var fInput = document.createElement('input');
    fInput.type = 'text';
    fInput.className = 'text-input node-filter-input';
    fInput.addEventListener('input', function () {
      state.nodeFilter = fInput.value;
      render(false);
    });
    filterShell.appendChild(fIcon);
    filterShell.appendChild(fInput);

    var nodeList = document.createElement('div');
    nodeList.className = 'node-list';

    var advWrap = document.createElement('div');
    advWrap.className = 'advanced-section';
    var advBtn = document.createElement('button');
    advBtn.type = 'button';
    advBtn.className = 'disclosure-btn';
    var advLbl = document.createElement('span');
    advLbl.className = 'adv-btn-label';
    var advCar = document.createElement('span');
    advCar.className = 'adv-btn-caret';
    setIconHtml(advCar, 'chevronRight', 16);
    advBtn.appendChild(advLbl);
    advBtn.appendChild(advCar);
    advBtn.addEventListener('click', function () {
      state.advancedOpen = !state.advancedOpen;
      render(false);
    });

    var advFields = document.createElement('div');
    advFields.className = 'advanced-fields';

    function makeTechRow(keyClass, valueText) {
      var row = document.createElement('div');
      row.className = 'setting-inline-row';
      var k = document.createElement('span');
      k.className = 'setting-inline-label ' + keyClass;
      var v = document.createElement('span');
      v.className = 'setting-inline-val mono tech-ltr ' + keyClass + '-val';
      v.setAttribute('dir', 'ltr');
      v.setAttribute('data-tech-field', '1');
      v.textContent = valueText;
      row.appendChild(k);
      row.appendChild(v);
      return row;
    }

    function makeAdvSwitch(keyClass, onClick) {
      var row = document.createElement('div');
      row.className = 'setting-inline-row';
      var k = document.createElement('span');
      k.className = 'setting-inline-label ' + keyClass;
      var sw = document.createElement('button');
      sw.type = 'button';
      sw.className = 'flx-switch ' + keyClass + '-sw';
      sw.setAttribute('role', 'switch');
      var knob = document.createElement('span');
      knob.className = 'flx-switch-knob';
      sw.appendChild(knob);
      sw.addEventListener('click', onClick);
      row.appendChild(k);
      row.appendChild(sw);
      return row;
    }

    var autoHint = document.createElement('span');
    autoHint.className = 'hairline-sub adv-autosave-hint';

    advFields.appendChild(makeTechRow('adv-mtu', state.mtu));
    advFields.appendChild(makeTechRow('adv-doh', state.dohEndpoint));
    advFields.appendChild(makeTechRow('adv-fakeip', state.fakeIpCidr));
    advFields.appendChild(makeAdvSwitch('adv-mux', function () {
      state.multiplex = !state.multiplex;
      render(false);
    }));
    advFields.appendChild(makeAdvSwitch('adv-ipv6', function () {
      state.ipv6 = !state.ipv6;
      render(false);
    }));
    advFields.appendChild(autoHint);

    advWrap.appendChild(advBtn);
    advWrap.appendChild(advFields);

    nodesPanel.appendChild(filterShell);
    nodesPanel.appendChild(nodeList);
    nodesPanel.appendChild(advWrap);

    /* 2. Route Diagnostics Panel */
    var routePanel = document.createElement('div');
    routePanel.className = 'subpanel subpanel-route';

    var routeForm = document.createElement('div');
    routeForm.className = 'form-grid is-single';

    var urlGroup = document.createElement('div');
    urlGroup.className = 'field-group';
    var urlLabel = document.createElement('label');
    urlLabel.className = 'field-label route-url-label';
    var urlShell = document.createElement('div');
    urlShell.className = 'input-shell';
    var urlInput = document.createElement('input');
    urlInput.type = 'text';
    urlInput.className = 'text-input mono tech-ltr route-url-input';
    urlInput.setAttribute('dir', 'ltr');
    urlInput.setAttribute('data-tech-field', '1');
    urlInput.value = state.routeHost;
    urlInput.addEventListener('input', function () {
      state.routeHost = urlInput.value;
    });
    urlInput.addEventListener('keydown', function (ev) {
      if (ev.key === 'Enter') {
        state.diagnostics = Kernel.runRouteDiagnostics(state.routeHost, state.mode, state.nodeId, state.routeProfile, state.langPref);
        render(false);
      }
    });
    urlShell.appendChild(urlInput);
    urlGroup.appendChild(urlLabel);
    urlGroup.appendChild(urlShell);

    var presetRow = document.createElement('div');
    presetRow.className = 'preset-row';
    ['api.anthropic.com', 'github.com', 'youtube.com'].forEach(function (host) {
      var chip = document.createElement('button');
      chip.type = 'button';
      chip.className = 'preset-chip mono tech-ltr';
      chip.setAttribute('dir', 'ltr');
      chip.setAttribute('data-tech-field', '1');
      chip.textContent = host;
      chip.addEventListener('click', function () {
        state.routeHost = host;
        state.diagnostics = Kernel.runRouteDiagnostics(host, state.mode, state.nodeId, state.routeProfile, state.langPref);
        render(false);
      });
      presetRow.appendChild(chip);
    });

    var profGrid = document.createElement('div');
    profGrid.className = 'form-grid';
    var profGroup = document.createElement('div');
    profGroup.className = 'field-group';
    var profLabel = document.createElement('label');
    profLabel.className = 'field-label route-prof-label';
    var profTrigger = document.createElement('button');
    profTrigger.type = 'button';
    profTrigger.className = 'popover-trigger is-full route-prof-trigger';
    var profText = document.createElement('span');
    profText.className = 'route-prof-text';
    var profCar = document.createElement('span');
    setIconHtml(profCar, 'chevronDown', 16);
    profTrigger.appendChild(profText);
    profTrigger.appendChild(profCar);
    profTrigger.addEventListener('click', function () {
      openPopover('probeProfile', profTrigger);
    });
    profGroup.appendChild(profLabel);
    profGroup.appendChild(profTrigger);

    var runBtn = document.createElement('button');
    runBtn.type = 'button';
    runBtn.className = 'btn-subtle route-run-btn';
    runBtn.style.minBlockSize = 'var(--ff-min-target)';
    runBtn.addEventListener('click', function () {
      state.diagnostics = Kernel.runRouteDiagnostics(state.routeHost, state.mode, state.nodeId, state.routeProfile, state.langPref);
      render(false);
    });

    profGrid.appendChild(profGroup);
    profGrid.appendChild(runBtn);

    routeForm.appendChild(urlGroup);
    routeForm.appendChild(presetRow);
    routeForm.appendChild(profGrid);

    var waterfall = document.createElement('div');
    waterfall.className = 'waterfall-list';

    var verdictBox = document.createElement('div');
    verdictBox.className = 'envelope-verdict';
    var verdictTop = document.createElement('div');
    verdictTop.className = 'envelope-code-row';
    var verdictCode = document.createElement('span');
    verdictCode.className = 'meta-pill mono tech-ltr verdict-code';
    verdictCode.setAttribute('dir', 'ltr');
    verdictCode.setAttribute('data-tech-field', '1');
    var verdictRtt = document.createElement('span');
    verdictRtt.className = 'mono tabular-nums tech-ltr verdict-rtt';
    verdictRtt.setAttribute('dir', 'ltr');
    verdictRtt.setAttribute('data-tech-field', '1');
    verdictRtt.style.fontSize = '12px';
    verdictTop.appendChild(verdictCode);
    verdictTop.appendChild(verdictRtt);
    var verdictMsg = document.createElement('div');
    verdictMsg.className = 'envelope-msg verdict-msg';
    var verdictAct = document.createElement('div');
    verdictAct.className = 'envelope-action verdict-action';
    verdictBox.appendChild(verdictTop);
    verdictBox.appendChild(verdictMsg);
    verdictBox.appendChild(verdictAct);

    routePanel.appendChild(routeForm);
    routePanel.appendChild(waterfall);
    routePanel.appendChild(verdictBox);

    /* 3. AI Leases Panel */
    var leasesPanel = document.createElement('div');
    leasesPanel.className = 'subpanel subpanel-leases';

    var leaseReceiptBox = document.createElement('div');
    leaseReceiptBox.className = 'envelope-verdict lease-receipt-box';
    var lrCode = document.createElement('span');
    lrCode.className = 'meta-pill is-success mono tech-ltr lr-code';
    lrCode.setAttribute('dir', 'ltr');
    lrCode.setAttribute('data-tech-field', '1');
    var lrMsg = document.createElement('div');
    lrMsg.className = 'envelope-msg lr-msg';
    var lrAct = document.createElement('div');
    lrAct.className = 'envelope-action lr-act';
    leaseReceiptBox.appendChild(lrCode);
    leaseReceiptBox.appendChild(lrMsg);
    leaseReceiptBox.appendChild(lrAct);

    var leaseList = document.createElement('div');
    leaseList.className = 'lease-list';

    var emptyLeaseRow = document.createElement('div');
    emptyLeaseRow.className = 'empty-hairline-row';
    var emptyLeaseText = document.createElement('span');
    emptyLeaseText.className = 'empty-lease-text';
    var restoreLeaseBtn = document.createElement('button');
    restoreLeaseBtn.type = 'button';
    restoreLeaseBtn.className = 'text-link-btn restore-lease-btn';
    restoreLeaseBtn.addEventListener('click', function () {
      state.leases = Kernel.createInitialLeases(state.langPref);
      state.leaseReceipt = null;
      render(false);
    });
    emptyLeaseRow.appendChild(emptyLeaseText);
    emptyLeaseRow.appendChild(restoreLeaseBtn);

    leasesPanel.appendChild(leaseReceiptBox);
    leasesPanel.appendChild(leaseList);
    leasesPanel.appendChild(emptyLeaseRow);

    root.appendChild(nodesPanel);
    root.appendChild(routePanel);
    root.appendChild(leasesPanel);

    return {
      root: root,
      nodesPanel: nodesPanel,
      routePanel: routePanel,
      leasesPanel: leasesPanel
    };
  }

  function updateInspectorSubpanels(host, activeTab) {
    var nodesPanel = host.nodesPanel;
    var routePanel = host.routePanel;
    var leasesPanel = host.leasesPanel;

    setHidden(nodesPanel, activeTab !== 'nodes');
    setHidden(routePanel, activeTab !== 'route');
    setHidden(leasesPanel, activeTab !== 'leases');

    /* Update Nodes */
    var filterInput = nodesPanel.querySelector('.node-filter-input');
    setAttr(filterInput, 'placeholder', tr('nodes.searchPlaceholder'));
    if (filterInput.value !== state.nodeFilter) {
      filterInput.value = state.nodeFilter;
    }

    var q = state.nodeFilter.trim().toLowerCase();
    var filteredNodes = [];
    var i;
    for (i = 0; i < Kernel.NODES.length; i += 1) {
      var n = Kernel.NODES[i];
      var city = tr(n.cityKey);
      if (!q || n.iso.toLowerCase().indexOf(q) !== -1 || city.toLowerCase().indexOf(q) !== -1 || n.protocol.toLowerCase().indexOf(q) !== -1) {
        filteredNodes.push(n);
      }
    }

    reconcileKeyedList(
      nodesPanel.querySelector('.node-list'),
      filteredNodes,
      function (item) { return item.id; },
      function () {
        var btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'node-row';
        var left = document.createElement('div');
        left.className = 'node-row-left';
        var iso = document.createElement('span');
        iso.className = 'iso-pill tech-ltr';
        iso.setAttribute('dir', 'ltr');
        iso.setAttribute('data-tech-field', '1');
        var info = document.createElement('div');
        var name = document.createElement('div');
        name.className = 'node-name';
        var meta = document.createElement('div');
        meta.className = 'node-meta';
        var cap = document.createElement('span');
        cap.className = 'node-cap';
        var proto = document.createElement('span');
        proto.className = 'meta-pill tech-ltr node-proto';
        proto.setAttribute('dir', 'ltr');
        proto.setAttribute('data-tech-field', '1');
        meta.appendChild(cap);
        meta.appendChild(proto);
        info.appendChild(name);
        info.appendChild(meta);
        left.appendChild(iso);
        left.appendChild(info);

        var rtt = document.createElement('span');
        rtt.className = 'node-rtt tech-ltr';
        rtt.setAttribute('dir', 'ltr');
        rtt.setAttribute('data-tech-field', '1');

        btn.appendChild(left);
        btn.appendChild(rtt);
        btn.addEventListener('click', function () {
          selectNode(btn.getAttribute('data-node-id'));
        });
        return btn;
      },
      function (btn, item) {
        setAttr(btn, 'data-node-id', item.id);
        setClass(btn, 'is-selected', state.nodeId === item.id);
        setText(btn.querySelector('.iso-pill'), item.iso);
        setText(btn.querySelector('.node-name'), tr(item.cityKey));
        setText(btn.querySelector('.node-cap'), tr(item.capKey));
        setText(btn.querySelector('.node-proto'), item.protocol);
        setText(btn.querySelector('.node-rtt'), item.rtt + ' ms');
      }
    );

    setText(nodesPanel.querySelector('.adv-btn-label'), tr('nodes.advanced'));
    setIconHtml(nodesPanel.querySelector('.adv-btn-caret'), state.advancedOpen ? 'chevronDown' : 'chevronRight', 16);
    setHidden(nodesPanel.querySelector('.advanced-fields'), !state.advancedOpen);
    setText(nodesPanel.querySelector('.adv-mtu'), tr('nodes.mtu'));
    setText(nodesPanel.querySelector('.adv-doh'), tr('nodes.doh'));
    setText(nodesPanel.querySelector('.adv-fakeip'), tr('nodes.fakeIp'));
    setText(nodesPanel.querySelector('.adv-mux'), tr('nodes.multiplex'));
    setAttr(nodesPanel.querySelector('.adv-mux-sw'), 'aria-checked', state.multiplex ? 'true' : 'false');
    setText(nodesPanel.querySelector('.adv-ipv6'), tr('nodes.ipv6'));
    setAttr(nodesPanel.querySelector('.adv-ipv6-sw'), 'aria-checked', state.ipv6 ? 'true' : 'false');
    setText(nodesPanel.querySelector('.adv-autosave-hint'), tr('nodes.autoSaveHint'));

    /* Update Route Diagnostics */
    setText(routePanel.querySelector('.route-url-label'), tr('route.urlLabel'));
    var urlInputEl = routePanel.querySelector('.route-url-input');
    if (document.activeElement !== urlInputEl && urlInputEl.value !== state.routeHost) {
      urlInputEl.value = state.routeHost;
    }
    setText(routePanel.querySelector('.route-prof-label'), tr('route.profileLabel'));
    var pLabel = state.routeProfile === 'bypass'
      ? tr('route.profileBypass')
      : (state.routeProfile === 'ai-port' ? tr('route.profileAiPort') : tr('route.profileDefault'));
    setText(routePanel.querySelector('.route-prof-text'), pLabel);
    setText(routePanel.querySelector('.route-run-btn'), tr('route.run'));

    var diag = state.diagnostics;
    reconcileKeyedList(
      routePanel.querySelector('.waterfall-list'),
      diag.stages,
      function (st) { return st.id; },
      function () {
        var row = document.createElement('div');
        row.className = 'waterfall-step';
        var left = document.createElement('div');
        left.className = 'waterfall-left';
        var idx = document.createElement('span');
        idx.className = 'waterfall-index';
        var txt = document.createElement('div');
        var title = document.createElement('div');
        title.className = 'waterfall-title';
        var detail = document.createElement('div');
        detail.className = 'waterfall-detail';
        txt.appendChild(title);
        txt.appendChild(detail);
        left.appendChild(idx);
        left.appendChild(txt);

        var right = document.createElement('div');
        right.className = 'waterfall-right';
        var ms = document.createElement('span');
        ms.className = 'node-rtt tech-ltr wf-ms';
        ms.setAttribute('dir', 'ltr');
        ms.setAttribute('data-tech-field', '1');
        var badge = document.createElement('span');
        badge.className = 'meta-pill mono tech-ltr wf-badge';
        badge.setAttribute('dir', 'ltr');
        badge.setAttribute('data-tech-field', '1');
        right.appendChild(ms);
        right.appendChild(badge);

        row.appendChild(left);
        row.appendChild(right);
        return row;
      },
      function (row, st, index) {
        setText(row.querySelector('.waterfall-index'), String(index + 1));
        setText(row.querySelector('.waterfall-title'), tr(st.stageKey));
        setText(row.querySelector('.waterfall-detail'), I18n.renderTriplet(st.detail, state.langPref, diag.envelope.active_locale));
        setText(row.querySelector('.wf-ms'), st.ms + ' ms');
        setText(row.querySelector('.wf-badge'), st.techBadge);
      }
    );

    setText(routePanel.querySelector('.verdict-code'), diag.envelope.code);
    setText(routePanel.querySelector('.verdict-rtt'), diag.totalRtt + ' ms');
    setText(routePanel.querySelector('.verdict-msg'), I18n.renderEnvelopeMessage(diag.envelope, state.langPref));
    setText(routePanel.querySelector('.verdict-action'), tr('route.nextAction') + ': ' + I18n.renderEnvelopeNextAction(diag.envelope, state.langPref));

    /* Update AI Leases */
    var receiptEl = leasesPanel.querySelector('.lease-receipt-box');
    setHidden(receiptEl, !state.leaseReceipt);
    if (state.leaseReceipt) {
      setText(receiptEl.querySelector('.lr-code'), state.leaseReceipt.code);
      setText(receiptEl.querySelector('.lr-msg'), I18n.renderEnvelopeMessage(state.leaseReceipt, state.langPref));
      setText(receiptEl.querySelector('.lr-act'), I18n.renderEnvelopeNextAction(state.leaseReceipt, state.langPref));
    }

    var leaseListEl = leasesPanel.querySelector('.lease-list');
    var emptyRowEl = leasesPanel.querySelector('.empty-hairline-row');
    setHidden(leaseListEl, state.leases.length === 0);
    setHidden(emptyRowEl, state.leases.length > 0);
    setText(leasesPanel.querySelector('.empty-lease-text'), tr('leases.none'));
    setText(leasesPanel.querySelector('.restore-lease-btn'), tr('leases.restoreDemo'));

    reconcileKeyedList(
      leaseListEl,
      state.leases,
      function (l) { return l.id; },
      function () {
        var row = document.createElement('div');
        row.className = 'lease-row';

        var top = document.createElement('div');
        top.className = 'lease-row-top';
        var agentWrap = document.createElement('div');
        agentWrap.className = 'lease-agent-wrap';
        var dot = document.createElement('span');
        dot.className = 'status-dot is-amber';
        var agentName = document.createElement('span');
        agentName.className = 'lease-agent mono tech-ltr';
        agentName.setAttribute('dir', 'ltr');
        agentName.setAttribute('data-tech-field', '1');
        agentWrap.appendChild(dot);
        agentWrap.appendChild(agentName);

        var preemptBtn = document.createElement('button');
        preemptBtn.type = 'button';
        preemptBtn.className = 'btn-amber lease-preempt-btn';
        preemptBtn.addEventListener('click', function () {
          preemptLease(preemptBtn.getAttribute('data-lease-id'));
        });

        top.appendChild(agentWrap);
        top.appendChild(preemptBtn);

        var grid = document.createElement('div');
        grid.className = 'lease-meta-grid';

        function kv(cls, isTech) {
          var box = document.createElement('div');
          box.className = 'lease-kv';
          var k = document.createElement('span');
          k.className = 'lease-k ' + cls + '-k';
          var v = document.createElement('span');
          v.className = 'lease-v ' + (isTech ? 'mono tech-ltr ' : 'tabular-nums ') + cls + '-v';
          if (isTech) {
            v.setAttribute('dir', 'ltr');
            v.setAttribute('data-tech-field', '1');
          }
          box.appendChild(k);
          box.appendChild(v);
          return box;
        }

        grid.appendChild(kv('lk-port', true));
        grid.appendChild(kv('lk-ttl', true));
        grid.appendChild(kv('lk-exit', false));
        grid.appendChild(kv('lk-scope', true));

        var envMsg = document.createElement('div');
        envMsg.className = 'hairline-sub lease-env-msg';

        row.appendChild(top);
        row.appendChild(grid);
        row.appendChild(envMsg);
        return row;
      },
      function (row, lease) {
        var boundNode = Kernel.getNodeById(lease.nodeId);
        setText(row.querySelector('.lease-agent'), lease.agent);
        var pBtn = row.querySelector('.lease-preempt-btn');
        setAttr(pBtn, 'data-lease-id', lease.id);
        setText(pBtn, tr('leases.preempt'));

        setText(row.querySelector('.lk-port-k'), tr('leases.portLabel'));
        setText(row.querySelector('.lk-port-v'), lease.port);
        setText(row.querySelector('.lk-ttl-k'), tr('leases.ttlLabel'));
        setText(row.querySelector('.lk-ttl-v'), lease.ttlText);
        setText(row.querySelector('.lk-exit-k'), tr('leases.boundExit'));
        setText(row.querySelector('.lk-exit-v'), boundNode.iso + ' ' + tr(boundNode.cityKey));
        setText(row.querySelector('.lk-scope-k'), tr('leases.scopeLabel'));
        setText(row.querySelector('.lk-scope-v'), lease.scope);
        setText(row.querySelector('.lease-env-msg'), I18n.renderEnvelopeMessage(lease.envelope, state.langPref));
      }
    );
  }

  /* ---------- Build & Update Primary Shell (Desktop / Router / Mobile) ---------- */

  function buildStandardShell(appEl) {
    appEl.innerHTML = '';

    /* Left Icon Rail (Desktop 68px) */
    var rail = document.createElement('aside');
    rail.className = 'app-rail';
    rail.setAttribute('aria-label', 'Primary Navigation');

    var railTop = document.createElement('div');
    railTop.className = 'rail-top';
    var railBrand = document.createElement('div');
    railBrand.className = 'rail-brand';
    setIconHtml(railBrand, 'brand', 20);
    railTop.appendChild(railBrand);

    function makeRailBtn(id, iconName, onClick) {
      var b = document.createElement('button');
      b.type = 'button';
      b.className = 'rail-btn rail-' + id;
      setIconHtml(b, iconName, 18);
      if (id === 'leases') {
        var dot = document.createElement('span');
        dot.className = 'rail-amber-dot';
        b.appendChild(dot);
      }
      b.addEventListener('click', onClick);
      return b;
    }

    railTop.appendChild(makeRailBtn('overview', 'shield', function () {
      state.inspectorOpen = false;
      render(false);
    }));
    railTop.appendChild(makeRailBtn('nodes', 'globe', function () {
      openInspectorTo('nodes');
    }));
    railTop.appendChild(makeRailBtn('route', 'route', function () {
      openInspectorTo('route');
    }));
    railTop.appendChild(makeRailBtn('leases', 'cpu', function () {
      openInspectorTo('leases');
    }));

    var railBottom = document.createElement('div');
    railBottom.className = 'rail-bottom';
    railBottom.appendChild(makeRailBtn('inspector', 'panelRight', function () {
      state.inspectorOpen = !state.inspectorOpen;
      render(false);
    }));
    railBottom.appendChild(makeRailBtn('prefs', 'sliders', function () {
      state.modalOpen = true;
      render(false);
    }));

    rail.appendChild(railTop);
    rail.appendChild(railBottom);

    /* Compact Top Bar (Router 800px + Mobile Header) */
    var topbar = document.createElement('header');
    topbar.className = 'app-topbar';

    var tbBrand = document.createElement('div');
    tbBrand.className = 'topbar-brand';
    var tbMark = document.createElement('span');
    setIconHtml(tbMark, 'brand', 18);
    var tbWord = document.createElement('span');
    tbWord.textContent = 'flx';
    tbBrand.appendChild(tbMark);
    tbBrand.appendChild(tbWord);

    var tbNav = document.createElement('nav');
    tbNav.className = 'topbar-nav';
    ['overview', 'nodes', 'route', 'leases'].forEach(function (v) {
      var nb = document.createElement('button');
      nb.type = 'button';
      nb.className = 'topbar-nav-btn tb-nav-' + v;
      nb.addEventListener('click', function () {
        state.compactView = v;
        render(false);
      });
      tbNav.appendChild(nb);
    });

    var tbActions = document.createElement('div');
    tbActions.className = 'topbar-actions';
    var tbThemeBtn = document.createElement('button');
    tbThemeBtn.type = 'button';
    tbThemeBtn.className = 'icon-btn tb-theme-btn';
    setIconHtml(tbThemeBtn, 'contrast', 18);
    tbThemeBtn.addEventListener('click', function () {
      openPopover('theme', tbThemeBtn);
    });
    var tbLangBtn = document.createElement('button');
    tbLangBtn.type = 'button';
    tbLangBtn.className = 'icon-btn tb-lang-btn';
    setIconHtml(tbLangBtn, 'languages', 18);
    tbLangBtn.addEventListener('click', function () {
      openPopover('language', tbLangBtn);
    });
    var tbPrefsBtn = document.createElement('button');
    tbPrefsBtn.type = 'button';
    tbPrefsBtn.className = 'icon-btn tb-prefs-btn';
    setIconHtml(tbPrefsBtn, 'sliders', 18);
    tbPrefsBtn.addEventListener('click', function () {
      state.modalOpen = true;
      render(false);
    });
    tbActions.appendChild(tbThemeBtn);
    tbActions.appendChild(tbLangBtn);
    tbActions.appendChild(tbPrefsBtn);

    topbar.appendChild(tbBrand);
    topbar.appendChild(tbNav);
    topbar.appendChild(tbActions);

    /* Main Stage */
    var main = document.createElement('section');
    main.className = 'app-main';

    var mainHeader = document.createElement('div');
    mainHeader.className = 'main-header';
    var mhBrand = document.createElement('div');
    mhBrand.className = 'main-header-brand';
    var mhWord = document.createElement('span');
    mhWord.className = 'brand-wordmark';
    mhWord.textContent = 'flx';
    var mhTag = document.createElement('span');
    mhTag.className = 'brand-tagline mh-tagline';
    mhBrand.appendChild(mhWord);
    mhBrand.appendChild(mhTag);

    var mhActions = document.createElement('div');
    mhActions.className = 'main-header-actions';
    var mhThemeBtn = document.createElement('button');
    mhThemeBtn.type = 'button';
    mhThemeBtn.className = 'kbd-hint mh-theme-btn';
    var mhThemeSwatch = makeThemeSwatch(state.themeMode);
    mhThemeSwatch.classList.add('mh-theme-swatch');
    var mhThemeText = document.createElement('span');
    mhThemeText.className = 'mh-theme-text';
    mhThemeBtn.appendChild(mhThemeSwatch);
    mhThemeBtn.appendChild(mhThemeText);
    mhThemeBtn.addEventListener('click', function () {
      openPopover('theme', mhThemeBtn);
    });

    var mhLangBtn = document.createElement('button');
    mhLangBtn.type = 'button';
    mhLangBtn.className = 'kbd-hint mh-lang-btn';
    var mhLangIcon = document.createElement('span');
    setIconHtml(mhLangIcon, 'languages', 16);
    var mhLangText = document.createElement('span');
    mhLangText.className = 'mh-lang-text';
    mhLangBtn.appendChild(mhLangIcon);
    mhLangBtn.appendChild(mhLangText);
    mhLangBtn.addEventListener('click', function () {
      openPopover('language', mhLangBtn);
    });

    var mhInspBtn = document.createElement('button');
    mhInspBtn.type = 'button';
    mhInspBtn.className = 'kbd-hint mh-insp-btn';
    var mhInspIcon = document.createElement('span');
    setIconHtml(mhInspIcon, 'panelRight', 16);
    var mhInspText = document.createElement('span');
    mhInspText.className = 'mh-insp-text';
    var mhInspKey = document.createElement('span');
    mhInspKey.className = 'mono tech-ltr';
    mhInspKey.setAttribute('dir', 'ltr');
    mhInspKey.setAttribute('data-tech-field', '1');
    mhInspKey.textContent = '\u2318\\';
    mhInspBtn.appendChild(mhInspIcon);
    mhInspBtn.appendChild(mhInspText);
    mhInspBtn.appendChild(mhInspKey);
    mhInspBtn.addEventListener('click', function () {
      state.inspectorOpen = !state.inspectorOpen;
      render(false);
    });

    mhActions.appendChild(mhThemeBtn);
    mhActions.appendChild(mhLangBtn);
    mhActions.appendChild(mhInspBtn);
    mainHeader.appendChild(mhBrand);
    mainHeader.appendChild(mhActions);

    /* Symmetrical 3:1 Overview Column */
    var stageCol = document.createElement('div');
    stageCol.className = 'stage-column';

    /* Upper Primary Control Stage (~75% weight) */
    var primaryStage = document.createElement('div');
    primaryStage.className = 'primary-stage';

    var eyebrow = document.createElement('div');
    eyebrow.className = 'status-eyebrow';
    var statusDot = document.createElement('span');
    statusDot.className = 'status-dot hero-status-dot';
    var statusText = document.createElement('span');
    statusText.className = 'hero-status-text';
    var statusSep = document.createElement('span');
    statusSep.className = 'dot-sep';
    statusSep.textContent = '\u00b7';
    var statusProto = document.createElement('span');
    statusProto.className = 'mono tech-ltr hero-status-proto';
    statusProto.setAttribute('dir', 'ltr');
    statusProto.setAttribute('data-tech-field', '1');
    eyebrow.appendChild(statusDot);
    eyebrow.appendChild(statusText);
    eyebrow.appendChild(statusSep);
    eyebrow.appendChild(statusProto);

    var heroIdentity = document.createElement('div');
    heroIdentity.className = 'hero-identity';

    var ringBtn = document.createElement('button');
    ringBtn.type = 'button';
    ringBtn.className = 'status-ring-btn';
    var ringSvg = document.createElement('span');
    ringSvg.className = 'status-ring-svg';
    ringSvg.innerHTML =
      '<svg width="64" height="64" viewBox="0 0 64 64" fill="none" aria-hidden="true">' +
      '<circle cx="32" cy="32" r="26" stroke="currentColor" stroke-width="1.5" stroke-opacity="0.24" />' +
      '</svg>';
    var ringIcon = document.createElement('span');
    setIconHtml(ringIcon, 'power', 20);
    ringBtn.appendChild(ringSvg);
    ringBtn.appendChild(ringIcon);
    ringBtn.addEventListener('click', toggleConnected);

    var heroText = document.createElement('div');
    heroText.className = 'hero-text';
    var headlineRow = document.createElement('div');
    headlineRow.className = 'hero-headline-row';
    var headline = document.createElement('h1');
    headline.className = 'hero-headline';
    var heroIso = document.createElement('span');
    heroIso.className = 'iso-pill tech-ltr hero-iso';
    heroIso.setAttribute('dir', 'ltr');
    heroIso.setAttribute('data-tech-field', '1');
    headlineRow.appendChild(headline);
    headlineRow.appendChild(heroIso);

    var heroSummary = document.createElement('div');
    heroSummary.className = 'hero-summary';
    var sumRtt = document.createElement('span');
    sumRtt.className = 'mono tech-ltr hero-rtt';
    sumRtt.setAttribute('dir', 'ltr');
    sumRtt.setAttribute('data-tech-field', '1');
    var sumSep1 = document.createElement('span');
    sumSep1.className = 'dot-sep';
    sumSep1.textContent = '\u00b7';
    var sumCap = document.createElement('span');
    sumCap.className = 'hero-cap';
    var sumSep2 = document.createElement('span');
    sumSep2.className = 'dot-sep';
    sumSep2.textContent = '\u00b7';
    var sumSpeed = document.createElement('span');
    sumSpeed.className = 'mono tech-ltr hero-speed';
    sumSpeed.setAttribute('dir', 'ltr');
    sumSpeed.setAttribute('data-tech-field', '1');
    heroSummary.appendChild(sumRtt);
    heroSummary.appendChild(sumSep1);
    heroSummary.appendChild(sumCap);
    heroSummary.appendChild(sumSep2);
    heroSummary.appendChild(sumSpeed);

    heroText.appendChild(headlineRow);
    heroText.appendChild(heroSummary);
    heroIdentity.appendChild(ringBtn);
    heroIdentity.appendChild(heroText);

    var primaryControls = document.createElement('div');
    primaryControls.className = 'primary-controls';

    var ctaBtn = document.createElement('button');
    ctaBtn.type = 'button';
    ctaBtn.className = 'btn-primary hero-cta';
    var ctaIcon = document.createElement('span');
    setIconHtml(ctaIcon, 'power', 16);
    var ctaText = document.createElement('span');
    ctaText.className = 'hero-cta-text';
    ctaBtn.appendChild(ctaIcon);
    ctaBtn.appendChild(ctaText);
    ctaBtn.addEventListener('click', toggleConnected);

    var modeSeg = document.createElement('div');
    modeSeg.className = 'mode-segment';
    modeSeg.setAttribute('role', 'radiogroup');
    var modeThumb = document.createElement('div');
    modeThumb.className = 'mode-thumb';
    modeSeg.appendChild(modeThumb);
    MODES.forEach(function (m) {
      var mb = document.createElement('button');
      mb.type = 'button';
      mb.className = 'mode-btn';
      mb.setAttribute('data-mode-btn', m);
      mb.addEventListener('click', function () {
        setMode(m);
      });
      modeSeg.appendChild(mb);
    });

    primaryControls.appendChild(ctaBtn);
    primaryControls.appendChild(modeSeg);

    primaryStage.appendChild(eyebrow);
    primaryStage.appendChild(heroIdentity);
    primaryStage.appendChild(primaryControls);

    /* Lower Quiet Secondary Hairline Rows (~25% weight, Zero Card-in-Card) */
    var secondaryRows = document.createElement('div');
    secondaryRows.className = 'secondary-rows';

    /* Row 1: Active Exit & Real-World Quality */
    var exitRow = document.createElement('div');
    exitRow.className = 'hairline-row';
    var exitLead = document.createElement('div');
    exitLead.className = 'hairline-row-lead';
    var exitIso = document.createElement('span');
    exitIso.className = 'iso-pill tech-ltr row-exit-iso';
    exitIso.setAttribute('dir', 'ltr');
    exitIso.setAttribute('data-tech-field', '1');
    var exitBody = document.createElement('div');
    exitBody.className = 'hairline-row-body';
    var exitLabel = document.createElement('span');
    exitLabel.className = 'hairline-label row-exit-label';
    var exitVal = document.createElement('div');
    exitVal.className = 'hairline-value';
    var exitCity = document.createElement('span');
    exitCity.className = 'row-exit-city';
    var exitRtt = document.createElement('span');
    exitRtt.className = 'meta-pill mono tech-ltr row-exit-rtt';
    exitRtt.setAttribute('dir', 'ltr');
    exitRtt.setAttribute('data-tech-field', '1');
    var exitProto = document.createElement('span');
    exitProto.className = 'meta-pill tech-ltr row-exit-proto';
    exitProto.setAttribute('dir', 'ltr');
    exitProto.setAttribute('data-tech-field', '1');
    exitVal.appendChild(exitCity);
    exitVal.appendChild(exitRtt);
    exitVal.appendChild(exitProto);
    exitBody.appendChild(exitLabel);
    exitBody.appendChild(exitVal);
    exitLead.appendChild(exitIso);
    exitLead.appendChild(exitBody);

    var exitActions = document.createElement('div');
    exitActions.className = 'hairline-row-actions';
    var switchExitBtn = document.createElement('button');
    switchExitBtn.type = 'button';
    switchExitBtn.className = 'popover-trigger is-compact row-switch-exit-btn';
    var swExitText = document.createElement('span');
    swExitText.className = 'row-switch-exit-text';
    var swExitCar = document.createElement('span');
    setIconHtml(swExitCar, 'chevronDown', 16);
    switchExitBtn.appendChild(swExitText);
    switchExitBtn.appendChild(swExitCar);
    switchExitBtn.addEventListener('click', function () {
      openPopover('node', switchExitBtn);
    });
    exitActions.appendChild(switchExitBtn);
    exitRow.appendChild(exitLead);
    exitRow.appendChild(exitActions);

    /* Row 2: Active AI Temporary Leases (Collapses to 1 Quiet Hairline Row when 0!) */
    var leaseRow = document.createElement('div');
    leaseRow.className = 'hairline-row';
    var leaseLead = document.createElement('div');
    leaseLead.className = 'hairline-row-lead';
    var leaseDot = document.createElement('span');
    leaseDot.className = 'status-dot row-lease-dot';
    var leaseBody = document.createElement('div');
    leaseBody.className = 'hairline-row-body';
    var leaseLabel = document.createElement('span');
    leaseLabel.className = 'hairline-label row-lease-label';
    var leaseVal = document.createElement('div');
    leaseVal.className = 'hairline-value';
    var leaseSummary = document.createElement('span');
    leaseSummary.className = 'row-lease-summary';
    var leasePort = document.createElement('span');
    leasePort.className = 'meta-pill is-amber mono tech-ltr row-lease-port';
    leasePort.setAttribute('dir', 'ltr');
    leasePort.setAttribute('data-tech-field', '1');
    var leaseTtl = document.createElement('span');
    leaseTtl.className = 'meta-pill tabular-nums tech-ltr row-lease-ttl';
    leaseTtl.setAttribute('dir', 'ltr');
    leaseTtl.setAttribute('data-tech-field', '1');
    leaseVal.appendChild(leaseSummary);
    leaseVal.appendChild(leasePort);
    leaseVal.appendChild(leaseTtl);
    leaseBody.appendChild(leaseLabel);
    leaseBody.appendChild(leaseVal);
    leaseLead.appendChild(leaseDot);
    leaseLead.appendChild(leaseBody);

    var leaseActions = document.createElement('div');
    leaseActions.className = 'hairline-row-actions';
    var rowPreemptBtn = document.createElement('button');
    rowPreemptBtn.type = 'button';
    rowPreemptBtn.className = 'btn-amber row-preempt-btn';
    rowPreemptBtn.addEventListener('click', function () {
      if (state.leases.length > 0) {
        preemptLease(state.leases[0].id);
      }
    });
    var rowInspectLeaseBtn = document.createElement('button');
    rowInspectLeaseBtn.type = 'button';
    rowInspectLeaseBtn.className = 'btn-subtle row-inspect-lease-btn';
    rowInspectLeaseBtn.addEventListener('click', function () {
      openInspectorTo('leases');
    });
    leaseActions.appendChild(rowPreemptBtn);
    leaseActions.appendChild(rowInspectLeaseBtn);
    leaseRow.appendChild(leaseLead);
    leaseRow.appendChild(leaseActions);

    /* Row 3: Latest Dual-Layer Kernel Envelope Verdict */
    var verdictRow = document.createElement('div');
    verdictRow.className = 'hairline-row';
    var verdictLead = document.createElement('div');
    verdictLead.className = 'hairline-row-lead';
    var verdictIcon = document.createElement('span');
    verdictIcon.style.color = 'var(--color-text-secondary)';
    setIconHtml(verdictIcon, 'route', 16);
    var verdictBody = document.createElement('div');
    verdictBody.className = 'hairline-row-body';
    var verdictLbl = document.createElement('span');
    verdictLbl.className = 'hairline-label row-verdict-label';
    var verdictText = document.createElement('span');
    verdictText.className = 'hairline-value row-verdict-msg';
    var verdictNext = document.createElement('span');
    verdictNext.className = 'hairline-sub row-verdict-next';
    verdictBody.appendChild(verdictLbl);
    verdictBody.appendChild(verdictText);
    verdictBody.appendChild(verdictNext);
    verdictLead.appendChild(verdictIcon);
    verdictLead.appendChild(verdictBody);

    var verdictActions = document.createElement('div');
    verdictActions.className = 'hairline-row-actions';
    var openDiagBtn = document.createElement('button');
    openDiagBtn.type = 'button';
    openDiagBtn.className = 'btn-subtle row-open-diag-btn';
    openDiagBtn.addEventListener('click', function () {
      openInspectorTo('route');
    });
    verdictActions.appendChild(openDiagBtn);
    verdictRow.appendChild(verdictLead);
    verdictRow.appendChild(verdictActions);

    secondaryRows.appendChild(exitRow);
    secondaryRows.appendChild(leaseRow);
    secondaryRows.appendChild(verdictRow);

    stageCol.appendChild(primaryStage);
    stageCol.appendChild(secondaryRows);

    /* Router/Mobile Compact Subview Container */
    var compactSub = document.createElement('div');
    compactSub.className = 'router-subview';
    var compactPanels = createInspectorSubpanels();
    compactSub.appendChild(compactPanels.root);

    main.appendChild(mainHeader);
    main.appendChild(stageCol);
    main.appendChild(compactSub);

    /* Docked Collapsible Right Inspector (Desktop 360px) */
    var inspector = document.createElement('aside');
    inspector.className = 'app-inspector';
    inspector.setAttribute('aria-label', 'Inspector');

    var inspHeader = document.createElement('div');
    inspHeader.className = 'inspector-header';
    var inspTabs = document.createElement('div');
    inspTabs.className = 'inspector-tabs';
    ['nodes', 'route', 'leases'].forEach(function (tab) {
      var tb = document.createElement('button');
      tb.type = 'button';
      tb.className = 'inspector-tab insp-tab-' + tab;
      tb.addEventListener('click', function () {
        state.inspectorTab = tab;
        render(false);
      });
      inspTabs.appendChild(tb);
    });
    var inspClose = document.createElement('button');
    inspClose.type = 'button';
    inspClose.className = 'icon-btn insp-close-btn';
    setIconHtml(inspClose, 'close', 16);
    inspClose.addEventListener('click', function () {
      state.inspectorOpen = false;
      render(false);
    });
    inspHeader.appendChild(inspTabs);
    inspHeader.appendChild(inspClose);

    var inspBody = document.createElement('div');
    inspBody.className = 'inspector-body';
    var desktopPanels = createInspectorSubpanels();
    inspBody.appendChild(desktopPanels.root);

    inspector.appendChild(inspHeader);
    inspector.appendChild(inspBody);

    /* Mobile Bottom Tab Bar */
    var mobileNav = document.createElement('nav');
    mobileNav.className = 'mobile-bottom-nav';
    var mobItems = [
      { id: 'overview', icon: 'shield' },
      { id: 'nodes', icon: 'globe' },
      { id: 'route', icon: 'route' },
      { id: 'leases', icon: 'cpu' }
    ];
    mobItems.forEach(function (mi) {
      var mb = document.createElement('button');
      mb.type = 'button';
      mb.className = 'mobile-nav-btn mob-nav-' + mi.id;
      var ic = document.createElement('span');
      setIconHtml(ic, mi.icon, 18);
      var tx = document.createElement('span');
      tx.className = 'mob-nav-lbl-' + mi.id;
      mb.appendChild(ic);
      mb.appendChild(tx);
      mb.addEventListener('click', function () {
        state.compactView = mi.id;
        render(false);
      });
      mobileNav.appendChild(mb);
    });

    appEl.appendChild(rail);
    appEl.appendChild(topbar);
    appEl.appendChild(main);
    appEl.appendChild(inspector);
    appEl.appendChild(mobileNav);

    domCache.refs = {
      rail: rail,
      topbar: topbar,
      main: main,
      stageCol: stageCol,
      compactSub: compactSub,
      compactPanels: compactPanels,
      inspector: inspector,
      desktopPanels: desktopPanels,
      mobileNav: mobileNav
    };
  }

  function updateStandardShell(appEl) {
    var refs = domCache.refs;
    var node = Kernel.getNodeById(state.nodeId);
    var isCompact = state.formFactor === 'router-compact' || state.formFactor === 'mobile';
    var showOverview = !isCompact || state.compactView === 'overview';

    /* Rail active indicators */
    setClass(refs.rail.querySelector('.rail-overview'), 'is-active', !state.inspectorOpen);
    setClass(refs.rail.querySelector('.rail-nodes'), 'is-active', state.inspectorOpen && state.inspectorTab === 'nodes');
    setClass(refs.rail.querySelector('.rail-route'), 'is-active', state.inspectorOpen && state.inspectorTab === 'route');
    setClass(refs.rail.querySelector('.rail-leases'), 'is-active', state.inspectorOpen && state.inspectorTab === 'leases');
    setClass(refs.rail.querySelector('.rail-inspector'), 'is-active', state.inspectorOpen);
    setHidden(refs.rail.querySelector('.rail-amber-dot'), state.leases.length === 0);

    setAttr(refs.rail.querySelector('.rail-overview'), 'aria-label', tr('nav.overview'));
    setAttr(refs.rail.querySelector('.rail-nodes'), 'aria-label', tr('nav.nodes'));
    setAttr(refs.rail.querySelector('.rail-route'), 'aria-label', tr('nav.route'));
    setAttr(refs.rail.querySelector('.rail-leases'), 'aria-label', tr('nav.leases'));
    setAttr(refs.rail.querySelector('.rail-inspector'), 'aria-label', tr('nav.inspector'));
    setAttr(refs.rail.querySelector('.rail-prefs'), 'aria-label', tr('nav.preferences'));

    /* Topbar & Mobile Nav */
    ['overview', 'nodes', 'route', 'leases'].forEach(function (v) {
      var nb = refs.topbar.querySelector('.tb-nav-' + v);
      setText(nb, tr('nav.' + v));
      setClass(nb, 'is-active', state.compactView === v);
      var mb = refs.mobileNav.querySelector('.mob-nav-' + v);
      setClass(mb, 'is-active', state.compactView === v);
      setText(refs.mobileNav.querySelector('.mob-nav-lbl-' + v), tr('nav.' + v));
    });
    setAttr(refs.topbar.querySelector('.tb-theme-btn'), 'aria-label', tr('theme.label'));
    setAttr(refs.topbar.querySelector('.tb-lang-btn'), 'aria-label', tr('lang.label'));
    setAttr(refs.topbar.querySelector('.tb-prefs-btn'), 'aria-label', tr('nav.preferences'));

    /* Main Header */
    setText(appEl.querySelector('.mh-tagline'), tr('app.tagline'));
    var mhSw = appEl.querySelector('.mh-theme-swatch');
    if (mhSw) {
      updateThemeSwatch(mhSw, state.themeMode, 'mh-theme-swatch');
    }
    setText(appEl.querySelector('.mh-theme-text'), tr('theme.' + state.themeMode));
    setText(appEl.querySelector('.mh-lang-text'), currentLangLabel());
    setText(appEl.querySelector('.mh-insp-text'), tr('nav.inspector'));
    setClass(appEl.querySelector('.mh-insp-btn'), 'is-active', state.inspectorOpen);

    /* Overview Stage vs Compact Subview */
    setHidden(refs.stageCol, !showOverview);
    setHidden(refs.compactSub, showOverview);

    /* Hero 3:1 Content */
    setClass(appEl.querySelector('.hero-status-dot'), 'is-connected', state.connected);
    setText(appEl.querySelector('.hero-status-text'), state.connected ? tr('status.connected') : tr('status.standby'));
    setText(appEl.querySelector('.hero-status-proto'), node.protocol + ' · ' + node.loss);

    var ringBtn = appEl.querySelector('.status-ring-btn');
    setClass(ringBtn, 'is-connected', state.connected);
    setAttr(ringBtn, 'aria-label', state.connected ? tr('cta.disconnect') : tr('cta.connect'));

    setText(appEl.querySelector('.hero-headline'), tr(node.cityKey));
    setText(appEl.querySelector('.hero-iso'), node.iso);
    setText(appEl.querySelector('.hero-rtt'), node.rtt + ' ms');
    setText(appEl.querySelector('.hero-cap'), tr(node.capKey));
    setText(appEl.querySelector('.hero-speed'), node.throughput);

    var ctaBtn = appEl.querySelector('.hero-cta');
    setClass(ctaBtn, 'is-disconnect', state.connected);
    setText(appEl.querySelector('.hero-cta-text'), state.connected ? tr('cta.disconnect') : tr('cta.connect'));

    /* 3-State Mode Segmented Control & Logical Thumb Position */
    var modeIdx = MODES.indexOf(state.mode);
    if (modeIdx < 0) modeIdx = 0;
    var sign = currentDir() === 'rtl' ? -1 : 1;
    setStyle(appEl.querySelector('.mode-thumb'), 'transform', 'translateX(' + (sign * modeIdx * 100) + '%)');
    var modeBtns = appEl.querySelectorAll('[data-mode-btn]');
    var i;
    for (i = 0; i < modeBtns.length; i += 1) {
      var mb = modeBtns[i];
      var mVal = mb.getAttribute('data-mode-btn');
      setText(mb, tr('mode.' + mVal));
      setClass(mb, 'is-active', state.mode === mVal);
      setAttr(mb, 'aria-checked', state.mode === mVal ? 'true' : 'false');
    }

    /* Hairline Row 1: Exit */
    setText(appEl.querySelector('.row-exit-iso'), node.iso);
    setText(appEl.querySelector('.row-exit-label'), tr('row.exit'));
    setText(appEl.querySelector('.row-exit-city'), tr(node.cityKey) + ' · ' + tr(node.capKey));
    setText(appEl.querySelector('.row-exit-rtt'), node.rtt + ' ms');
    setText(appEl.querySelector('.row-exit-proto'), node.protocol);
    setText(appEl.querySelector('.row-switch-exit-text'), tr('row.switchExit'));

    /* Hairline Row 2: AI Leases (Empty-State Subtraction when 0!) */
    var hasLeases = state.leases.length > 0;
    setClass(appEl.querySelector('.row-lease-dot'), 'is-amber', hasLeases);
    setText(appEl.querySelector('.row-lease-label'), tr('row.leases'));
    var leaseSumEl = appEl.querySelector('.row-lease-summary');
    if (hasLeases) {
      var primaryLease = state.leases[0];
      setText(leaseSumEl, primaryLease.agent);
      setClass(leaseSumEl, 'mono', true);
      setClass(leaseSumEl, 'tech-ltr', true);
      setAttr(leaseSumEl, 'dir', 'ltr');
      setAttr(leaseSumEl, 'data-tech-field', '1');
      setText(appEl.querySelector('.row-lease-port'), primaryLease.port);
      setText(appEl.querySelector('.row-lease-ttl'), primaryLease.ttlText);
      setHidden(appEl.querySelector('.row-lease-port'), false);
      setHidden(appEl.querySelector('.row-lease-ttl'), false);
      setHidden(appEl.querySelector('.row-preempt-btn'), false);
      setText(appEl.querySelector('.row-preempt-btn'), tr('leases.preemptShort'));
    } else {
      setText(leaseSumEl, tr('leases.none'));
      setClass(leaseSumEl, 'mono', false);
      setClass(leaseSumEl, 'tech-ltr', false);
      if (leaseSumEl.hasAttribute('dir')) leaseSumEl.removeAttribute('dir');
      if (leaseSumEl.hasAttribute('data-tech-field')) leaseSumEl.removeAttribute('data-tech-field');
      setHidden(appEl.querySelector('.row-lease-port'), true);
      setHidden(appEl.querySelector('.row-lease-ttl'), true);
      setHidden(appEl.querySelector('.row-preempt-btn'), true);
    }
    setText(appEl.querySelector('.row-inspect-lease-btn'), tr('row.inspect'));

    /* Hairline Row 3: Dual-Layer Kernel Verdict */
    setText(appEl.querySelector('.row-verdict-label'), tr('row.routeVerdict'));
    setText(appEl.querySelector('.row-verdict-msg'), I18n.renderEnvelopeMessage(state.diagnostics.envelope, state.langPref));
    setText(appEl.querySelector('.row-verdict-next'), I18n.renderEnvelopeNextAction(state.diagnostics.envelope, state.langPref));
    setText(appEl.querySelector('.row-open-diag-btn'), tr('row.openDiagnostics'));

    /* Docked Desktop Inspector */
    setHidden(refs.inspector, !state.inspectorOpen);
    ['nodes', 'route', 'leases'].forEach(function (tab) {
      var tb = refs.inspector.querySelector('.insp-tab-' + tab);
      setText(tb, tr('nav.' + tab));
      setClass(tb, 'is-active', state.inspectorTab === tab);
    });
    setAttr(refs.inspector.querySelector('.insp-close-btn'), 'aria-label', tr('prefs.close'));

    if (!isCompact) {
      updateInspectorSubpanels(refs.desktopPanels, state.inspectorTab);
    } else if (!showOverview) {
      updateInspectorSubpanels(refs.compactPanels, state.compactView);
    }
  }

  /* ---------- Build & Update Extension Shell (360x520 High-Density Popup) ---------- */

  function buildExtensionShell(appEl) {
    appEl.innerHTML = '';
    var shell = document.createElement('div');
    shell.className = 'ext-shell';

    var top = document.createElement('div');
    top.className = 'ext-top';
    var brand = document.createElement('div');
    brand.className = 'topbar-brand';
    var mark = document.createElement('span');
    setIconHtml(mark, 'brand', 16);
    var word = document.createElement('span');
    word.textContent = 'flx';
    var stDot = document.createElement('span');
    stDot.className = 'status-dot ext-st-dot';
    var stTxt = document.createElement('span');
    stTxt.className = 'hairline-label ext-st-txt';
    brand.appendChild(mark);
    brand.appendChild(word);
    brand.appendChild(stDot);
    brand.appendChild(stTxt);

    var leaseChip = document.createElement('button');
    leaseChip.type = 'button';
    leaseChip.className = 'btn-amber ext-lease-chip';
    leaseChip.addEventListener('click', function () {
      if (state.leases.length > 0) {
        preemptLease(state.leases[0].id);
      }
    });
    top.appendChild(brand);
    top.appendChild(leaseChip);

    var hero = document.createElement('div');
    hero.className = 'ext-hero';
    var heroLeft = document.createElement('div');
    heroLeft.className = 'ext-hero-left';
    var headline = document.createElement('h1');
    headline.className = 'ext-headline';
    var meta = document.createElement('div');
    meta.className = 'ext-meta';
    heroLeft.appendChild(headline);
    heroLeft.appendChild(meta);

    var pwr = document.createElement('button');
    pwr.type = 'button';
    pwr.className = 'ext-power-btn';
    setIconHtml(pwr, 'power', 20);
    pwr.addEventListener('click', toggleConnected);
    hero.appendChild(heroLeft);
    hero.appendChild(pwr);

    var modeSeg = document.createElement('div');
    modeSeg.className = 'mode-segment';
    var modeThumb = document.createElement('div');
    modeThumb.className = 'mode-thumb';
    modeSeg.appendChild(modeThumb);
    MODES.forEach(function (m) {
      var mb = document.createElement('button');
      mb.type = 'button';
      mb.className = 'mode-btn';
      mb.setAttribute('data-mode-btn', m);
      mb.addEventListener('click', function () { setMode(m); });
      modeSeg.appendChild(mb);
    });

    var rows = document.createElement('div');
    rows.className = 'ext-rows';

    var tabRow = document.createElement('div');
    tabRow.className = 'ext-row';
    var tabLbl = document.createElement('span');
    tabLbl.className = 'hairline-label ext-tab-lbl';
    var tabDom = document.createElement('span');
    tabDom.className = 'mono tech-ltr ext-tab-dom';
    tabDom.setAttribute('dir', 'ltr');
    tabDom.setAttribute('data-tech-field', '1');
    tabRow.appendChild(tabLbl);
    tabRow.appendChild(tabDom);

    var exitRow = document.createElement('div');
    exitRow.className = 'ext-row';
    var exitLbl = document.createElement('span');
    exitLbl.className = 'hairline-label ext-exit-lbl';
    var exitTrigger = document.createElement('button');
    exitTrigger.type = 'button';
    exitTrigger.className = 'popover-trigger is-compact ext-exit-trigger';
    var exitTriggerTxt = document.createElement('span');
    exitTriggerTxt.className = 'ext-exit-txt';
    var exitTriggerCar = document.createElement('span');
    setIconHtml(exitTriggerCar, 'chevronDown', 16);
    exitTrigger.appendChild(exitTriggerTxt);
    exitTrigger.appendChild(exitTriggerCar);
    exitTrigger.addEventListener('click', function () {
      openPopover('node', exitTrigger);
    });
    exitRow.appendChild(exitLbl);
    exitRow.appendChild(exitTrigger);

    var leaseRow = document.createElement('div');
    leaseRow.className = 'ext-row';
    var lLbl = document.createElement('span');
    lLbl.className = 'hairline-label ext-lease-lbl';
    var lVal = document.createElement('span');
    lVal.className = 'mono tech-ltr ext-lease-val';
    lVal.setAttribute('dir', 'ltr');
    lVal.setAttribute('data-tech-field', '1');
    leaseRow.appendChild(lLbl);
    leaseRow.appendChild(lVal);

    rows.appendChild(tabRow);
    rows.appendChild(exitRow);
    rows.appendChild(leaseRow);

    var verdict = document.createElement('div');
    verdict.className = 'ext-verdict';

    shell.appendChild(top);
    shell.appendChild(hero);
    shell.appendChild(modeSeg);
    shell.appendChild(rows);
    shell.appendChild(verdict);
    appEl.appendChild(shell);
  }

  function updateExtensionShell(appEl) {
    var node = Kernel.getNodeById(state.nodeId);
    setClass(appEl.querySelector('.ext-st-dot'), 'is-connected', state.connected);
    setText(appEl.querySelector('.ext-st-txt'), state.connected ? tr('status.connected') : tr('status.standby'));

    var hasLease = state.leases.length > 0;
    var chip = appEl.querySelector('.ext-lease-chip');
    setHidden(chip, !hasLease);
    if (hasLease) {
      setText(chip, tr('leases.preemptShort') + ' ' + state.leases[0].port.split(':')[1]);
    }

    setText(appEl.querySelector('.ext-headline'), node.iso + ' ' + tr(node.cityKey));
    setText(appEl.querySelector('.ext-meta'), node.rtt + ' ms · ' + tr(node.capKey) + ' · ' + node.protocol);

    var pwr = appEl.querySelector('.ext-power-btn');
    setClass(pwr, 'is-standby', !state.connected);
    setAttr(pwr, 'aria-label', state.connected ? tr('cta.disconnect') : tr('cta.connect'));

    var modeIdx = MODES.indexOf(state.mode);
    var sign = currentDir() === 'rtl' ? -1 : 1;
    setStyle(appEl.querySelector('.mode-thumb'), 'transform', 'translateX(' + (sign * modeIdx * 100) + '%)');
    var mBtns = appEl.querySelectorAll('[data-mode-btn]');
    var i;
    for (i = 0; i < mBtns.length; i += 1) {
      var mv = mBtns[i].getAttribute('data-mode-btn');
      setText(mBtns[i], tr('mode.' + mv));
      setClass(mBtns[i], 'is-active', state.mode === mv);
    }

    setText(appEl.querySelector('.ext-tab-lbl'), tr('ext.currentTab'));
    setText(appEl.querySelector('.ext-tab-dom'), state.activeTabDomain);
    setText(appEl.querySelector('.ext-exit-lbl'), tr('row.exit'));
    setText(appEl.querySelector('.ext-exit-txt'), node.iso + ' ' + tr(node.cityKey) + ' · ' + node.rtt + 'ms');
    setText(appEl.querySelector('.ext-lease-lbl'), tr('row.leases'));
    setText(appEl.querySelector('.ext-lease-val'), hasLease ? state.leases[0].port : tr('leases.none'));
    setText(appEl.querySelector('.ext-verdict'), I18n.renderEnvelopeMessage(state.diagnostics.envelope, state.langPref));
  }

  /* ---------- Build & Update TV 10-Foot Shell (Zero 1px Hairlines, Elevation Only, D-Pad) ---------- */

  function buildTvShell(appEl) {
    appEl.innerHTML = '';
    var stage = document.createElement('div');
    stage.className = 'tv-stage';

    var header = document.createElement('div');
    header.className = 'tv-header';
    var brand = document.createElement('div');
    brand.className = 'tv-brand';
    var mark = document.createElement('span');
    setIconHtml(mark, 'brand', 36);
    var word = document.createElement('span');
    word.textContent = 'flx';
    brand.appendChild(mark);
    brand.appendChild(word);
    var hint = document.createElement('div');
    hint.className = 'tv-hint';
    header.appendChild(brand);
    header.appendChild(hint);

    /* Primary Elevated Panel */
    var hero = document.createElement('div');
    hero.className = 'tv-hero-panel';
    var left = document.createElement('div');
    left.className = 'tv-hero-left';
    var stLine = document.createElement('div');
    stLine.className = 'tv-status-line';
    var dot = document.createElement('span');
    dot.className = 'status-dot tv-st-dot';
    dot.style.inlineSize = '12px';
    dot.style.blockSize = '12px';
    var stTxt = document.createElement('span');
    stTxt.className = 'tv-st-txt';
    stLine.appendChild(dot);
    stLine.appendChild(stTxt);
    var headline = document.createElement('h1');
    headline.className = 'tv-headline';
    var summary = document.createElement('div');
    summary.className = 'tv-summary';
    left.appendChild(stLine);
    left.appendChild(headline);
    left.appendChild(summary);

    var right = document.createElement('div');
    right.className = 'tv-hero-actions';
    var cta = document.createElement('button');
    cta.type = 'button';
    cta.className = 'tv-focusable tv-cta';
    cta.setAttribute('data-tv-idx', '0');
    var ctaIc = document.createElement('span');
    setIconHtml(ctaIc, 'power', 28);
    var ctaTx = document.createElement('span');
    ctaTx.className = 'tv-cta-txt';
    cta.appendChild(ctaIc);
    cta.appendChild(ctaTx);
    cta.addEventListener('click', toggleConnected);

    var modeRow = document.createElement('div');
    modeRow.className = 'tv-mode-row';
    MODES.forEach(function (m, idx) {
      var mb = document.createElement('button');
      mb.type = 'button';
      mb.className = 'tv-focusable tv-mode-btn';
      mb.setAttribute('data-tv-mode', m);
      mb.setAttribute('data-tv-idx', String(1 + idx));
      mb.addEventListener('click', function () {
        state.tvFocusIndex = 1 + idx;
        setMode(m);
      });
      modeRow.appendChild(mb);
    });
    right.appendChild(cta);
    right.appendChild(modeRow);
    hero.appendChild(left);
    hero.appendChild(right);

    /* Secondary Quick Exit Tiles (4 tiles, surface elevation only) */
    var sec = document.createElement('div');
    sec.className = 'tv-secondary-section';
    var secLbl = document.createElement('div');
    secLbl.className = 'tv-section-label';
    var grid = document.createElement('div');
    grid.className = 'tv-exits-grid';
    var i;
    for (i = 0; i < 4; i += 1) {
      (function (tileIndex) {
        var n = Kernel.NODES[tileIndex];
        var tile = document.createElement('button');
        tile.type = 'button';
        tile.className = 'tv-focusable tv-exit-tile';
        tile.setAttribute('data-tv-node', n.id);
        tile.setAttribute('data-tv-idx', String(4 + tileIndex));
        var tTop = document.createElement('div');
        tTop.className = 'tv-exit-top';
        var tIso = document.createElement('span');
        tIso.className = 'tv-iso tech-ltr';
        tIso.setAttribute('dir', 'ltr');
        tIso.setAttribute('data-tech-field', '1');
        var tRtt = document.createElement('span');
        tRtt.className = 'tv-rtt tech-ltr';
        tRtt.setAttribute('dir', 'ltr');
        tRtt.setAttribute('data-tech-field', '1');
        tTop.appendChild(tIso);
        tTop.appendChild(tRtt);
        var tCity = document.createElement('div');
        tCity.className = 'tv-exit-city';
        var tCap = document.createElement('div');
        tCap.className = 'tv-exit-cap';
        tile.appendChild(tTop);
        tile.appendChild(tCity);
        tile.appendChild(tCap);
        tile.addEventListener('click', function () {
          state.tvFocusIndex = 4 + tileIndex;
          selectNode(n.id);
        });
        grid.appendChild(tile);
      })(i);
    }

    var leaseStrip = document.createElement('div');
    leaseStrip.className = 'tv-lease-strip';
    var lInfo = document.createElement('div');
    lInfo.className = 'tv-lease-info';
    var lBtn = document.createElement('button');
    lBtn.type = 'button';
    lBtn.className = 'tv-focusable tv-lease-btn';
    lBtn.setAttribute('data-tv-idx', '8');
    lBtn.addEventListener('click', function () {
      if (state.leases.length > 0) {
        preemptLease(state.leases[0].id);
      }
    });
    leaseStrip.appendChild(lInfo);
    leaseStrip.appendChild(lBtn);

    sec.appendChild(secLbl);
    sec.appendChild(grid);
    sec.appendChild(leaseStrip);

    stage.appendChild(header);
    stage.appendChild(hero);
    stage.appendChild(sec);
    appEl.appendChild(stage);
  }

  function updateTvShell(appEl) {
    var node = Kernel.getNodeById(state.nodeId);
    setText(appEl.querySelector('.tv-hint'), tr('tv.dpadHint'));
    setClass(appEl.querySelector('.tv-st-dot'), 'is-connected', state.connected);
    setText(appEl.querySelector('.tv-st-txt'), state.connected ? tr('status.connected') : tr('status.standby'));
    setText(appEl.querySelector('.tv-headline'), node.iso + ' ' + tr(node.cityKey));
    setText(appEl.querySelector('.tv-summary'), node.rtt + ' ms · ' + tr(node.capKey) + ' · ' + node.protocol);
    setText(appEl.querySelector('.tv-cta-txt'), state.connected ? tr('cta.disconnect') : tr('cta.connect'));

    var mBtns = appEl.querySelectorAll('[data-tv-mode]');
    var i;
    for (i = 0; i < mBtns.length; i += 1) {
      var mv = mBtns[i].getAttribute('data-tv-mode');
      setText(mBtns[i], tr('mode.' + mv));
      setClass(mBtns[i], 'is-active', state.mode === mv);
    }

    setText(appEl.querySelector('.tv-section-label'), tr('tv.exitsTitle'));
    var tiles = appEl.querySelectorAll('[data-tv-node]');
    for (i = 0; i < tiles.length; i += 1) {
      var n = Kernel.NODES[i];
      setClass(tiles[i], 'is-selected', state.nodeId === n.id);
      setText(tiles[i].querySelector('.tv-iso'), n.iso);
      setText(tiles[i].querySelector('.tv-rtt'), n.rtt + ' ms');
      setText(tiles[i].querySelector('.tv-exit-city'), tr(n.cityKey));
      setText(tiles[i].querySelector('.tv-exit-cap'), tr(n.capKey) + ' · ' + n.protocol);
    }

    var hasLease = state.leases.length > 0;
    var lInfo = appEl.querySelector('.tv-lease-info');
    var lBtn = appEl.querySelector('.tv-lease-btn');
    if (hasLease) {
      setText(lInfo, tr('row.leases') + ': ' + state.leases[0].agent + ' · ' + state.leases[0].port + ' · ' + state.leases[0].ttlText);
      setText(lBtn, tr('leases.preempt'));
      setHidden(lBtn, false);
    } else {
      setText(lInfo, tr('row.leases') + ': ' + tr('leases.none'));
      setHidden(lBtn, true);
    }

    var focusables = appEl.querySelectorAll('[data-tv-idx]');
    for (i = 0; i < focusables.length; i += 1) {
      var idx = parseInt(focusables[i].getAttribute('data-tv-idx'), 10);
      setClass(focusables[i], 'is-tv-focused', idx === state.tvFocusIndex);
    }
  }

  /* ---------- Master Deterministic Render Loop ---------- */

  function render(bypassSignatureCache) {
    var sig = computeRenderSignature(state);
    if (!bypassSignatureCache && sig === lastRenderSignature) {
      return { skipped: true, signature: sig };
    }
    lastRenderSignature = sig;

    /* Root attributes (language, direction, form factor) */
    setAttr(rootEl, 'lang', currentLocale());
    setAttr(rootEl, 'dir', currentDir());
    setAttr(rootEl, 'data-form-factor', state.formFactor);

    renderStudioBar();

    var appEl = document.getElementById('flx-app');
    var shellType = state.formFactor === 'extension'
      ? 'extension'
      : (state.formFactor === 'tv' ? 'tv' : 'standard');

    if (domCache.builtForFf !== shellType) {
      domCache.builtForFf = shellType;
      if (shellType === 'extension') {
        buildExtensionShell(appEl);
      } else if (shellType === 'tv') {
        buildTvShell(appEl);
      } else {
        buildStandardShell(appEl);
      }
    }

    if (shellType === 'extension') {
      updateExtensionShell(appEl);
    } else if (shellType === 'tv') {
      updateTvShell(appEl);
    } else {
      updateStandardShell(appEl);
    }

    renderPopover();
    renderModal();

    return { skipped: false, signature: sig };
  }

  /* ---------- Keyboard Shortcuts: Cmd+\ Inspector + Escape + TV D-Pad ---------- */

  document.addEventListener('keydown', function (ev) {
    if (ev.key === 'Escape') {
      if (state.popover) {
        closePopover();
        return;
      }
      if (state.modalOpen) {
        state.modalOpen = false;
        render(false);
        return;
      }
    }

    if ((ev.metaKey || ev.ctrlKey) && ev.key === '\\') {
      ev.preventDefault();
      if (state.formFactor === 'desktop') {
        state.inspectorOpen = !state.inspectorOpen;
        render(false);
      }
      return;
    }

    /* Spatial D-Pad Navigation on TV 10-foot */
    if (state.formFactor === 'tv') {
      var maxIdx = state.leases.length > 0 ? 8 : 7;
      var cur = state.tvFocusIndex;
      var next = cur;
      if (ev.key === 'ArrowRight') {
        next = Math.min(maxIdx, cur + 1);
      } else if (ev.key === 'ArrowLeft') {
        next = Math.max(0, cur - 1);
      } else if (ev.key === 'ArrowDown') {
        if (cur === 0) next = 1;
        else if (cur >= 1 && cur <= 3) next = 4 + (cur - 1);
        else if (cur >= 4 && cur <= 7 && maxIdx === 8) next = 8;
      } else if (ev.key === 'ArrowUp') {
        if (cur === 8) next = 4;
        else if (cur >= 4 && cur <= 7) next = Math.min(3, 1 + (cur - 4));
        else if (cur >= 1 && cur <= 3) next = 0;
      } else if (ev.key === 'Enter' || ev.key === ' ') {
        var target = document.querySelector('[data-tv-idx="' + cur + '"]');
        if (target) {
          ev.preventDefault();
          target.click();
        }
        return;
      }
      if (next !== cur) {
        ev.preventDefault();
        state.tvFocusIndex = next;
        render(false);
        var focusEl = document.querySelector('[data-tv-idx="' + next + '"]');
        if (focusEl) focusEl.focus();
      }
    }
  });

  /* ---------- Public Verification API (Used by verify-ui-gates.mjs) ---------- */

  global.__FLX_TEST_API__ = {
    getState: function () {
      return JSON.parse(JSON.stringify(state));
    },
    getRenderSignature: function () {
      return computeRenderSignature(state);
    },
    setThemeMode: function (mode) {
      applyThemeAtomic(mode, false);
      return render(false);
    },
    setLocale: function (langPref, explicitDir) {
      state.langPref = langPref;
      state.explicitDir = explicitDir || null;
      refreshKernelLocale();
      return render(false);
    },
    setFormFactor: function (ff) {
      state.formFactor = ff;
      state.compactView = 'overview';
      return render(false);
    },
    setInspector: function (open, tab) {
      state.inspectorOpen = Boolean(open);
      if (tab) state.inspectorTab = tab;
      return render(false);
    },
    setLeasesEnabled: function (enabled) {
      state.leases = enabled ? Kernel.createInitialLeases(state.langPref) : [];
      state.leaseReceipt = null;
      return render(false);
    },
    openThemePopover: function () {
      var candidates = document.querySelectorAll('.mh-theme-btn, .tb-theme-btn, .studio-theme-more-btn');
      var i;
      for (i = 0; i < candidates.length; i += 1) {
        if (candidates[i].offsetParent !== null) {
          openPopover('theme', candidates[i]);
          return Boolean(state.popover);
        }
      }
      return false;
    },
    openLanguagePopover: function () {
      var candidates = document.querySelectorAll('.mh-lang-btn, .tb-lang-btn, .studio-lang-btn');
      var i;
      for (i = 0; i < candidates.length; i += 1) {
        if (candidates[i].offsetParent !== null) {
          openPopover('language', candidates[i]);
          return Boolean(state.popover);
        }
      }
      return false;
    },
    closePopover: closePopover,
    openModal: function (open) {
      state.modalOpen = Boolean(open);
      return render(false);
    },
    ingestKernelEnvelope: function (envelope, target) {
      if (target === 'leaseReceipt') {
        state.leaseReceipt = envelope;
      } else {
        state.diagnostics.envelope = envelope;
      }
      return render(false);
    },
    applyStateFrame: function (patch, bypassSignatureCache) {
      if (patch && typeof patch === 'object') {
        var keys = Object.keys(patch);
        var i;
        for (i = 0; i < keys.length; i += 1) {
          state[keys[i]] = patch[keys[i]];
        }
      }
      return render(Boolean(bypassSignatureCache));
    },
    focusTvIndex: function (idx) {
      state.tvFocusIndex = idx;
      render(false);
      var el = document.querySelector('[data-tv-idx="' + idx + '"]');
      if (el) el.focus();
      return Boolean(el);
    }
  };

  /* Initial Render */
  applyThemeAtomic(state.themeMode, false);
  render(true);
})(window);
