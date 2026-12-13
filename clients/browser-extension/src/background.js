/*
 * flx Browser Extension — Background Service Worker / Event Page
 * Coordinates:
 *   - Linked Mode: flx-daemon JSON-RPC 2.0 (Native Messaging / Loopback + Capability Token)
 *   - Standalone Lite Mode: Browser-native proxy fallback (HTTP/HTTPS/SOCKS5)
 *   - Context Menus: Force region exit / Direct / 15m Temporary Split Rule on active site
 *   - Firefox Per-Tab & Container Exit Routing via browser.proxy.onRequest
 *   - Chrome / Edge PAC generation via chrome.proxy.settings
 *
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  var extApi = typeof browser !== 'undefined' ? browser : (typeof chrome !== 'undefined' ? chrome : null);
  var isFirefox = Boolean(extApi && extApi.proxy && extApi.proxy.onRequest);

  var DEFAULT_EXITS = {
    'jp-tokyo-01': { id: 'jp-tokyo-01', iso: 'JP', cityKey: 'city.tokyo', type: 'socks', host: '127.0.0.1', port: 10811 },
    'us-sanjose-01': { id: 'us-sanjose-01', iso: 'US', cityKey: 'city.sanjose', type: 'socks', host: '127.0.0.1', port: 10812 },
    'sg-edge-01': { id: 'sg-edge-01', iso: 'SG', cityKey: 'city.singapore', type: 'socks', host: '127.0.0.1', port: 10813 },
    'de-fra-01': { id: 'de-fra-01', iso: 'DE', cityKey: 'city.frankfurt', type: 'socks', host: '127.0.0.1', port: 10814 }
  };

  var router = root.FlxTabRouter
    ? root.FlxTabRouter.createTabRouter({
        enabled: true,
        globalMode: 'rule',
        globalExitId: 'jp-tokyo-01',
        exits: DEFAULT_EXITS
      })
    : null;

  var rpc = root.FlxExtRpc ? root.FlxExtRpc.createRpcClient() : null;

  var standaloneProxy = {
    scheme: 'socks5',
    host: '127.0.0.1',
    port: 7891
  };

  function buildChromePacScript(snapshot) {
    var schemeToken = standaloneProxy.scheme === 'socks5' ? 'SOCKS5' : 'PROXY';
    var endpoint = standaloneProxy.host + ':' + standaloneProxy.port;
    var mode = snapshot && snapshot.globalMode ? snapshot.globalMode : 'rule';
    var enabled = snapshot ? Boolean(snapshot.enabled) : true;

    return [
      'function FindProxyForURL(url, host) {',
      '  if (!' + (enabled ? 'true' : 'false') + ') return "DIRECT";',
      '  if (host === "localhost" || host === "127.0.0.1" || host === "::1" || host.indexOf("127.") === 0) return "DIRECT";',
      '  if ("' + mode + '" === "direct") return "DIRECT";',
      '  if ("' + mode + '" === "rule" && (dnsDomainIs(host, ".local") || dnsDomainIs(host, ".lan"))) return "DIRECT";',
      '  return "' + schemeToken + ' ' + endpoint + '; DIRECT";',
      '}'
    ].join('\n');
  }

  function applyBrowserProxy() {
    if (!extApi || !extApi.proxy) return;
    if (isFirefox) {
      return;
    }
    if (extApi.proxy.settings && typeof extApi.proxy.settings.set === 'function') {
      var snap = router ? router.getSnapshot() : { enabled: true, globalMode: 'rule' };
      if (!snap.enabled || snap.globalMode === 'direct') {
        extApi.proxy.settings.set({ value: { mode: 'direct' }, scope: 'regular' }, function () {});
      } else {
        extApi.proxy.settings.set({
          value: {
            mode: 'pac_script',
            pacScript: { data: buildChromePacScript(snap) }
          },
          scope: 'regular'
        }, function () {});
      }
    }
  }

  function registerContextMenus() {
    if (!extApi || !extApi.contextMenus) return;
    try {
      extApi.contextMenus.removeAll(function () {
        extApi.contextMenus.create({ id: 'flx-root', title: 'flx', contexts: ['page', 'link'] });
        extApi.contextMenus.create({ id: 'flx-exit-jp', parentId: 'flx-root', title: 'Exit: JP Tokyo', contexts: ['page', 'link'] });
        extApi.contextMenus.create({ id: 'flx-exit-us', parentId: 'flx-root', title: 'Exit: US San Jose', contexts: ['page', 'link'] });
        extApi.contextMenus.create({ id: 'flx-exit-sg', parentId: 'flx-root', title: 'Exit: SG Singapore', contexts: ['page', 'link'] });
        extApi.contextMenus.create({ id: 'flx-exit-de', parentId: 'flx-root', title: 'Exit: DE Frankfurt', contexts: ['page', 'link'] });
        extApi.contextMenus.create({ id: 'flx-site-direct', parentId: 'flx-root', title: 'Direct for this site', contexts: ['page', 'link'] });
        extApi.contextMenus.create({ id: 'flx-site-temp-rule', parentId: 'flx-root', title: 'Add 15m temporary split rule', contexts: ['page', 'link'] });
      });
    } catch (e) {}
  }

  function handleContextMenuClick(info, tab) {
    var targetUrl = (info && (info.linkUrl || info.pageUrl)) || (tab && tab.url) || '';
    var host = root.FlxTabRouter ? root.FlxTabRouter.extractHostname(targetUrl) : '';
    var tabId = tab && typeof tab.id === 'number' ? tab.id : -1;
    if (!host) return;

    var menuMap = {
      'flx-exit-jp': 'jp-tokyo-01',
      'flx-exit-us': 'us-sanjose-01',
      'flx-exit-sg': 'sg-edge-01',
      'flx-exit-de': 'de-fra-01'
    };

    if (Object.prototype.hasOwnProperty.call(menuMap, info.menuItemId)) {
      var exitId = menuMap[info.menuItemId];
      if (router) {
        if (isFirefox && tabId >= 0) {
          router.setTabExit(tabId, exitId);
        } else {
          router.addTempDomainRule(host, exitId, 900000);
        }
      }
      if (rpc) {
        rpc.addTempDomainRule(host, exitId, 900, 'context menu force exit');
      }
      applyBrowserProxy();
      return;
    }

    if (info.menuItemId === 'flx-site-direct') {
      if (router) router.addTempDomainRule(host, 'direct', 900000);
      if (rpc) rpc.addTempDomainRule(host, 'direct', 900, 'context menu direct site');
      applyBrowserProxy();
      return;
    }

    if (info.menuItemId === 'flx-site-temp-rule') {
      var snap = router ? router.getSnapshot() : { globalExitId: 'jp-tokyo-01' };
      if (router) router.addTempDomainRule(host, snap.globalExitId, 900000);
      if (rpc) rpc.addTempDomainRule(host, snap.globalExitId, 900, 'context menu 15m split rule');
      applyBrowserProxy();
    }
  }

  if (extApi && extApi.runtime) {
    if (extApi.runtime.onInstalled) {
      extApi.runtime.onInstalled.addListener(function () {
        registerContextMenus();
        applyBrowserProxy();
      });
    }
    if (extApi.contextMenus && extApi.contextMenus.onClicked) {
      extApi.contextMenus.onClicked.addListener(handleContextMenuClick);
    }
    if (isFirefox && router) {
      extApi.proxy.onRequest.addListener(
        function (details) {
          return router.onProxyRequest(details);
        },
        { urls: ['<all_urls>'] }
      );
    }
    if (extApi.tabs && extApi.tabs.onRemoved && router) {
      extApi.tabs.onRemoved.addListener(function (tabId) {
        router.clearTabExit(tabId);
      });
    }
    if (extApi.runtime.onMessage) {
      extApi.runtime.onMessage.addListener(function (msg, sender, sendResponse) {
        if (!msg || typeof msg !== 'object') return false;
        if (msg.type === 'flx.setTabExit' && router) {
          router.setTabExit(msg.tabId, msg.exitId);
          sendResponse({ ok: true, snapshot: router.getSnapshot() });
          return false;
        }
        if (msg.type === 'flx.setStandaloneProxy' && msg.proxy) {
          standaloneProxy = Object.assign({}, standaloneProxy, msg.proxy);
          applyBrowserProxy();
          sendResponse({ ok: true, standaloneProxy: standaloneProxy });
          return false;
        }
        if (msg.type === 'flx.syncProxy' && router) {
          if (typeof msg.enabled === 'boolean') router.setEnabled(msg.enabled);
          if (msg.mode) router.setGlobalMode(msg.mode);
          if (msg.exitId) router.setGlobalExit(msg.exitId);
          applyBrowserProxy();
          sendResponse({ ok: true, snapshot: router.getSnapshot() });
          return false;
        }
        return false;
      });
    }
  }

  root.FlxExtBackground = {
    buildChromePacScript: buildChromePacScript,
    handleContextMenuClick: handleContextMenuClick,
    getRouter: function () { return router; }
  };
})(typeof window !== 'undefined' ? window : globalThis);
