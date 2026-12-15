/*
 * flx Router Web Console — flx-daemon JSON-RPC 2.0 Client with Monotonic state_version Gating
 * Guarantees zero redundant full fetches (nodes.list / lease.list / isolated_proxy.list / audit.list)
 * when daemon state_version has not advanced during quiet polling windows.
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  function parseEnvelope(raw) {
    var env = (raw && raw.result && typeof raw.result === 'object') ? raw.result : (raw || {});
    return {
      ok: Boolean(env.ok),
      code: typeof env.code === 'string' ? env.code : (env.ok ? 'OK' : 'INTERNAL_ERROR'),
      step_id: typeof env.step_id === 'string' ? env.step_id : null,
      retryable: Boolean(env.retryable),
      facts: env.facts && typeof env.facts === 'object' ? env.facts : {},
      active_locale: typeof env.active_locale === 'string' ? env.active_locale : 'en',
      direction: env.direction === 'rtl' ? 'rtl' : 'ltr',
      message_key: typeof env.message_key === 'string' ? env.message_key : '',
      params: env.params && typeof env.params === 'object' ? env.params : {},
      message: env.message !== undefined ? env.message : '',
      next_action: env.next_action !== undefined ? env.next_action : null,
      diagnostic: env.diagnostic !== undefined ? env.diagnostic : null
    };
  }

  function createRouterRpc(options) {
    var opts = options || {};
    var rpcUrl = opts.rpcUrl || '/rpc';
    var token = opts.token || '';
    var locale = opts.locale || 'system';
    var nextId = 1;
    var lastSyncedVersion = -1;
    var callCounts = {};

    function bumpCount(method) {
      callCounts[method] = (callCounts[method] || 0) + 1;
    }

    function call(method, params, overrideLocale) {
      bumpCount(method);
      var req = {
        jsonrpc: '2.0',
        id: nextId,
        method: method,
        params: params || {},
        locale: overrideLocale || locale
      };
      nextId += 1;
      if (token) req.token = token;

      var headers = { 'Content-Type': 'application/json' };
      if (token) headers['X-Flx-Token'] = token;

      return fetch(rpcUrl, {
        method: 'POST',
        headers: headers,
        body: JSON.stringify(req)
      }).then(function (resp) {
        return resp.json();
      }).then(function (json) {
        return parseEnvelope(json);
      });
    }

    /*
     * Monotonic state_version incremental sync:
     * Fetches lightweight `status` first. Only pulls full collections when
     * `facts.state_version > lastSyncedVersion` or `forceFull === true`.
     */
    function syncIncremental(forceFull, overrideLocale) {
      var loc = overrideLocale || locale;
      return call('status', {}, loc).then(function (statusEnv) {
        if (!statusEnv.ok) {
          return { changed: false, statusEnv: statusEnv };
        }
        var sv = typeof statusEnv.facts.state_version === 'number' ? statusEnv.facts.state_version : 0;
        if (!forceFull && lastSyncedVersion >= 0 && sv <= lastSyncedVersion) {
          return { changed: false, stateVersion: sv, statusEnv: statusEnv };
        }
        return Promise.all([
          call('nodes.list', {}, loc),
          call('lease.list', {}, loc),
          call('isolated_proxy.list', {}, loc),
          call('audit.list', {}, loc),
          call('mesh.status', {}, loc).catch(function () { return null; }),
          call('mesh.peers', {}, loc).catch(function () { return null; }),
          call('liquid.status', {}, loc).catch(function () { return null; }),
          call('rules.list', {}, loc).catch(function () { return null; }),
          call('sub.list', {}, loc).catch(function () { return null; })
        ]).then(function (res) {
          lastSyncedVersion = sv;
          return {
            changed: true,
            stateVersion: sv,
            statusEnv: statusEnv,
            nodesEnv: res[0],
            leasesEnv: res[1],
            proxiesEnv: res[2],
            auditEnv: res[3],
            meshStatusEnv: res[4],
            meshPeersEnv: res[5],
            liquidStatusEnv: res[6],
            rulesEnv: res[7],
            subsEnv: res[8]
          };
        });
      });
    }

    return {
      setLocale: function (loc) { locale = loc || 'system'; },
      call: call,
      syncIncremental: syncIncremental,
      getLastSyncedVersion: function () { return lastSyncedVersion; },
      getCallCounts: function () { return Object.assign({}, callCounts); },
      parseEnvelope: parseEnvelope
    };
  }

  root.FlxRouterRpc = {
    createRouterRpc: createRouterRpc,
    parseEnvelope: parseEnvelope
  };
})(window);
