/*
 * flx Browser Extension — Firefox Per-Tab & Container Exit Routing Engine
 * Powers Firefox MV3 `browser.proxy.onRequest` to assign independent exit IPs
 * per tab (e.g., Tab A -> JP Tokyo, Tab B -> US San Jose) and per Firefox Container
 * (`cookieStoreId`), falling back cleanly to temporary domain rules and global routing mode.
 *
 * Anti-Self-Lockout Pin: localhost / 127.0.0.0/8 / ::1 ALWAYS resolve DIRECT.
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  var DIRECT_PROXY = { type: 'direct' };

  function isSafeMapKey(key) {
    if (typeof key !== 'string' || !key) return false;
    return key !== '__proto__' && key !== 'constructor' && key !== 'prototype';
  }

  function extractHostname(rawUrl) {
    if (!rawUrl || typeof rawUrl !== 'string') return '';
    try {
      var parsed = new URL(rawUrl);
      return (parsed.hostname || '').toLowerCase().replace(/^\[|\]$/g, '');
    } catch (e) {
      var stripped = rawUrl.replace(/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//, '');
      var hostPort = stripped.split('/')[0];
      return hostPort.split(':')[0].toLowerCase().replace(/^\[|\]$/g, '');
    }
  }

  function isLoopbackHost(host) {
    if (!host) return false;
    var h = String(host).toLowerCase();
    if (h === 'localhost' || h === '::1' || h === '0:0:0:0:0:0:0:1') return true;
    if (h.indexOf('127.') === 0) return true;
    return false;
  }

  function domainMatchesSuffix(host, suffix) {
    if (!host || !suffix) return false;
    var h = host.toLowerCase().replace(/^\.+|\.+$/g, '');
    var s = suffix.toLowerCase().replace(/^\.+|\.+$/g, '');
    if (!h || !s) return false;
    if (h === s) return true;
    return h.length > s.length && h.slice(h.length - s.length - 1) === '.' + s;
  }

  function toFirefoxProxyInfo(exitDef) {
    if (!exitDef || exitDef.type === 'direct' || exitDef.id === 'direct') {
      return { type: 'direct' };
    }
    var scheme = exitDef.type || exitDef.scheme || 'socks';
    if (scheme === 'socks5') scheme = 'socks';
    var info = {
      type: scheme,
      host: exitDef.host || '127.0.0.1',
      port: Number(exitDef.port) || 10808
    };
    if (scheme === 'socks') {
      info.proxyDNS = true;
    }
    return info;
  }

  function createTabRouter(initialConfig) {
    var cfg = initialConfig || {};
    var enabled = cfg.enabled !== undefined ? Boolean(cfg.enabled) : true;
    var globalMode = cfg.globalMode || 'rule';
    var globalExitId = cfg.globalExitId || 'jp-tokyo-01';
    var exits = Object.create(null);
    var tabBindings = Object.create(null);
    var containerBindings = Object.create(null);
    var domainTempRules = Object.create(null);
    var directSuffixes = cfg.directSuffixes || ['local', 'lan', 'internal'];

    if (cfg.exits && typeof cfg.exits === 'object') {
      var keys = Object.keys(cfg.exits);
      var i;
      for (i = 0; i < keys.length; i += 1) {
        if (isSafeMapKey(keys[i])) {
          exits[keys[i]] = cfg.exits[keys[i]];
        }
      }
    }

    function registerExit(exitId, descriptor) {
      if (!isSafeMapKey(exitId)) return false;
      exits[exitId] = descriptor;
      return true;
    }

    function setEnabled(flag) {
      enabled = Boolean(flag);
    }

    function setGlobalMode(mode) {
      if (mode === 'rule' || mode === 'global' || mode === 'direct') {
        globalMode = mode;
      }
    }

    function setGlobalExit(exitId) {
      if (isSafeMapKey(exitId)) globalExitId = exitId;
    }

    function setTabExit(tabId, exitId) {
      if (typeof tabId !== 'number' || tabId < 0) return;
      if (!exitId || exitId === 'global') {
        delete tabBindings[tabId];
      } else if (isSafeMapKey(exitId)) {
        tabBindings[tabId] = exitId;
      }
    }

    function clearTabExit(tabId) {
      delete tabBindings[tabId];
    }

    function setContainerExit(cookieStoreId, exitId) {
      if (!isSafeMapKey(cookieStoreId)) return false;
      if (!exitId || exitId === 'global') {
        delete containerBindings[cookieStoreId];
      } else if (isSafeMapKey(exitId)) {
        containerBindings[cookieStoreId] = exitId;
      } else {
        return false;
      }
      return true;
    }

    function addTempDomainRule(domain, exitId, ttlMs, nowMs) {
      if (!domain || !isSafeMapKey(exitId)) return false;
      var norm = String(domain).toLowerCase().replace(/^\.+|\.+$/g, '');
      if (!isSafeMapKey(norm)) return false;
      var now = typeof nowMs === 'number' ? nowMs : Date.now();
      var duration = typeof ttlMs === 'number' && ttlMs > 0 ? ttlMs : 900000;
      domainTempRules[norm] = {
        domain: norm,
        exitId: exitId,
        expiresAtMs: now + duration
      };
      return true;
    }

    function pruneExpiredDomainRules(nowMs) {
      var now = typeof nowMs === 'number' ? nowMs : Date.now();
      var keys = Object.keys(domainTempRules);
      var i;
      for (i = 0; i < keys.length; i += 1) {
        if (domainTempRules[keys[i]].expiresAtMs <= now) {
          delete domainTempRules[keys[i]];
        }
      }
    }

    function findMatchingTempRule(host, nowMs) {
      pruneExpiredDomainRules(nowMs);
      var keys = Object.keys(domainTempRules);
      var best = null;
      var i;
      for (i = 0; i < keys.length; i += 1) {
        var entry = domainTempRules[keys[i]];
        if (domainMatchesSuffix(host, entry.domain)) {
          if (!best || entry.domain.length > best.domain.length) {
            best = entry;
          }
        }
      }
      return best;
    }

    function resolveExitById(exitId) {
      if (!isSafeMapKey(exitId) || exitId === 'direct') {
        return { id: 'direct', type: 'direct' };
      }
      return exits[exitId] || { id: 'direct', type: 'direct' };
    }

    function resolveRequestWithMeta(requestInfo, nowMs) {
      var req = requestInfo || {};
      var host = extractHostname(req.url || '');

      /* 1. Anti-self-lockout loopback pin: never proxy local daemon or loopback */
      if (isLoopbackHost(host)) {
        return {
          proxyInfo: DIRECT_PROXY,
          exitId: 'direct',
          source: 'anti_self_lockout_pin',
          host: host
        };
      }

      /* 2. Master power switch */
      if (!enabled) {
        return {
          proxyInfo: DIRECT_PROXY,
          exitId: 'direct',
          source: 'power_off',
          host: host
        };
      }

      /* 3. Firefox per-tab independent exit override */
      if (typeof req.tabId === 'number' && Object.prototype.hasOwnProperty.call(tabBindings, req.tabId)) {
        var tabExitId = tabBindings[req.tabId];
        var tabExit = resolveExitById(tabExitId);
        return {
          proxyInfo: toFirefoxProxyInfo(tabExit),
          exitId: tabExitId,
          source: 'tab_override',
          host: host
        };
      }

      /* 4. Firefox container-level exit override (cookieStoreId) */
      if (isSafeMapKey(req.cookieStoreId) && Object.prototype.hasOwnProperty.call(containerBindings, req.cookieStoreId)) {
        var containerExitId = containerBindings[req.cookieStoreId];
        var containerExit = resolveExitById(containerExitId);
        return {
          proxyInfo: toFirefoxProxyInfo(containerExit),
          exitId: containerExitId,
          source: 'container_override',
          host: host
        };
      }

      /* 5. Domain temporary split rule (context menu / lease.add) */
      var tempRule = findMatchingTempRule(host, nowMs);
      if (tempRule) {
        var tempExit = resolveExitById(tempRule.exitId);
        return {
          proxyInfo: toFirefoxProxyInfo(tempExit),
          exitId: tempRule.exitId,
          source: 'domain_temp_rule',
          host: host
        };
      }

      /* 6. Global routing mode fallback */
      if (globalMode === 'direct') {
        return {
          proxyInfo: DIRECT_PROXY,
          exitId: 'direct',
          source: 'mode_direct',
          host: host
        };
      }

      if (globalMode === 'rule') {
        var j;
        for (j = 0; j < directSuffixes.length; j += 1) {
          if (domainMatchesSuffix(host, directSuffixes[j])) {
            return {
              proxyInfo: DIRECT_PROXY,
              exitId: 'direct',
              source: 'rule_direct_suffix',
              host: host
            };
          }
        }
      }

      var fallbackExit = resolveExitById(globalExitId);
      return {
        proxyInfo: toFirefoxProxyInfo(fallbackExit),
        exitId: globalExitId,
        source: globalMode === 'global' ? 'mode_global' : 'mode_rule_default',
        host: host
      };
    }

    function onProxyRequest(requestInfo) {
      return resolveRequestWithMeta(requestInfo).proxyInfo;
    }

    function getSnapshot() {
      return {
        enabled: enabled,
        globalMode: globalMode,
        globalExitId: globalExitId,
        tabBindings: Object.assign(Object.create(null), tabBindings),
        containerBindings: Object.assign(Object.create(null), containerBindings),
        tempRuleCount: Object.keys(domainTempRules).length
      };
    }

    return {
      registerExit: registerExit,
      setEnabled: setEnabled,
      setGlobalMode: setGlobalMode,
      setGlobalExit: setGlobalExit,
      setTabExit: setTabExit,
      clearTabExit: clearTabExit,
      setContainerExit: setContainerExit,
      addTempDomainRule: addTempDomainRule,
      resolveRequestWithMeta: resolveRequestWithMeta,
      onProxyRequest: onProxyRequest,
      getSnapshot: getSnapshot
    };
  }

  var api = {
    isSafeMapKey: isSafeMapKey,
    extractHostname: extractHostname,
    isLoopbackHost: isLoopbackHost,
    createTabRouter: createTabRouter
  };

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api;
  }
  root.FlxTabRouter = api;
})(typeof window !== 'undefined' ? window : globalThis);
