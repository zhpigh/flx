/*
 * flx Browser Extension — Dual-Mode Daemon JSON-RPC 2.0 Adapter
 * Aligns 1:1 with crates/flx-daemon/src/protocol.rs & handlers.rs:
 *   Request:  { jsonrpc: "2.0", id, method, params, token, locale }
 *   Response: { jsonrpc: "2.0", id, result: ResponseEnvelope }
 *   Envelope: { ok, code, step_id, retryable, facts, active_locale, direction, message_key, params, message, next_action, diagnostic }
 *
 * Dual-Mode Architecture:
 *   1. Linked Mode (Primary): Native Messaging ("com.flx.daemon") or Local Loopback HTTP JSON-RPC with Capability Token.
 *   2. Standalone Lite Mode (Fallback): Graceful degradation when daemon is unreachable, managing native browser HTTP/SOCKS5 proxy.
 *
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  var NATIVE_HOST_NAME = 'com.flx.daemon';
  var DEFAULT_RPC_URL = 'http://127.0.0.1:9099/rpc';
  var DEFAULT_RELAY_URL = 'https://relay.flx.example';

  function isValidIpv4(raw) {
    if (typeof raw !== 'string' || !raw) return false;
    var parts = raw.split('.');
    if (parts.length !== 4) return false;
    var i;
    for (i = 0; i < 4; i += 1) {
      var seg = parts[i];
      if (!/^(0|[1-9][0-9]{0,2})$/.test(seg)) return false;
      var num = parseInt(seg, 10);
      if (isNaN(num) || num < 0 || num > 255) return false;
    }
    return true;
  }

  function isValidIpv6(raw) {
    if (typeof raw !== 'string' || raw.indexOf(':') === -1) return false;
    var s = raw.trim();
    if (!s || s.indexOf(':::') !== -1) return false;
    var halves = s.split('::');
    if (halves.length > 2) return false;

    function countGroups(part) {
      if (!part) return 0;
      var segs = part.split(':');
      var count = 0;
      var i;
      for (i = 0; i < segs.length; i += 1) {
        var g = segs[i];
        if (i === segs.length - 1 && g.indexOf('.') !== -1) {
          if (!isValidIpv4(g)) return -1;
          count += 2;
        } else {
          if (!/^[0-9a-fA-F]{1,4}$/.test(g)) return -1;
          count += 1;
        }
      }
      return count;
    }

    if (halves.length === 1) {
      return countGroups(halves[0]) === 8;
    }
    if (halves[0] && halves[0].indexOf('.') !== -1) return false;
    var leftCount = countGroups(halves[0]);
    var rightCount = countGroups(halves[1]);
    if (leftCount < 0 || rightCount < 0) return false;
    return (leftCount + rightCount) < 8;
  }

  function isValidRfc1123Hostname(host) {
    if (!host || host.length < 3 || host.length > 253) return false;
    if (host.indexOf('.') === -1) return false;
    var labels = host.split('.');
    if (labels.length < 2) return false;
    var i;
    for (i = 0; i < labels.length; i += 1) {
      var lbl = labels[i];
      if (!lbl || lbl.length > 63) return false;
      if (!/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(lbl)) return false;
    }
    var tld = labels[labels.length - 1];
    if (tld.length < 2) return false;
    if (!/^(?:[a-z]{2,63}|xn--[a-z0-9-]{2,59})$/.test(tld)) return false;
    return true;
  }

  function validateBindableSiteTarget(raw) {
    if (raw === undefined || raw === null) {
      return { ok: false, reason: 'empty_target', error: 'Site target must not be empty.' };
    }
    var rawStr = String(raw);
    if (/[\x00-\x1f\x7f]/.test(rawStr)) {
      return { ok: false, reason: 'control_char', error: 'Site target contains control characters.' };
    }
    var trimmed = rawStr.trim();
    if (!trimmed || /\s/.test(trimmed)) {
      return { ok: false, reason: 'whitespace', error: 'Site target must not be empty or contain whitespace.' };
    }
    var directCidr = parseDirectCidr(trimmed);
    if (directCidr) {
      return {
        ok: true,
        kind: 'ip_cidr',
        canonicalTarget: directCidr.cidr,
        binding: 'ip_cidr:' + directCidr.cidr,
        condition: { type: 'ip_cidr', cidr: directCidr.cidr }
      };
    }
    var host = '';
    var schemeIdx = trimmed.indexOf('://');
    if (schemeIdx !== -1) {
      var scheme = trimmed.slice(0, schemeIdx).toLowerCase();
      if (scheme !== 'http' && scheme !== 'https') {
        return { ok: false, reason: 'disallowed_scheme', error: 'Only http:// and https:// URLs or valid host/IP targets are allowed.' };
      }
      var afterScheme = trimmed.slice(schemeIdx + 3);
      var cutIdx = afterScheme.search(/[/?#]/);
      var authority = cutIdx !== -1 ? afterScheme.slice(0, cutIdx) : afterScheme;
      var atIdx = authority.lastIndexOf('@');
      if (atIdx !== -1) authority = authority.slice(atIdx + 1);
      if (!authority) {
        return { ok: false, reason: 'empty_host', error: 'URL is missing a host.' };
      }
      if (authority.charAt(0) === '[') {
        var closeBracket = authority.indexOf(']');
        if (closeBracket === -1) {
          return { ok: false, reason: 'invalid_ipv6', error: 'Unclosed IPv6 bracket.' };
        }
        var restPort = authority.slice(closeBracket + 1);
        if (restPort) {
          if (restPort.charAt(0) !== ':' || !/^[0-9]{1,5}$/.test(restPort.slice(1))) {
            return { ok: false, reason: 'invalid_port', error: 'Invalid port in URL.' };
          }
          var p6 = parseInt(restPort.slice(1), 10);
          if (p6 < 1 || p6 > 65535) {
            return { ok: false, reason: 'invalid_port', error: 'Port out of range.' };
          }
        }
        host = authority.slice(1, closeBracket).toLowerCase();
      } else {
        var cIdx = authority.indexOf(':');
        if (cIdx !== -1) {
          if (cIdx !== authority.lastIndexOf(':')) {
            return { ok: false, reason: 'invalid_host', error: 'Unbracketed IPv6 in URL.' };
          }
          var pStr = authority.slice(cIdx + 1);
          if (!/^[0-9]{1,5}$/.test(pStr)) {
            return { ok: false, reason: 'invalid_port', error: 'Invalid port in URL.' };
          }
          var p4 = parseInt(pStr, 10);
          if (p4 < 1 || p4 > 65535) {
            return { ok: false, reason: 'invalid_port', error: 'Port out of range.' };
          }
          host = authority.slice(0, cIdx).toLowerCase();
        } else {
          host = authority.toLowerCase();
        }
      }
    } else if (isValidIpv6(trimmed)) {
      host = trimmed.toLowerCase();
    } else if (trimmed.charAt(0) === '[') {
      var cb = trimmed.indexOf(']');
      if (cb === -1) {
        return { ok: false, reason: 'invalid_ipv6', error: 'Unclosed IPv6 bracket.' };
      }
      var innerV6 = trimmed.slice(1, cb).toLowerCase();
      var tailV6 = trimmed.slice(cb + 1);
      if (tailV6) {
        if (tailV6.charAt(0) !== ':' || !/^[0-9]{1,5}$/.test(tailV6.slice(1))) {
          return { ok: false, reason: 'invalid_port', error: 'Invalid IPv6 port.' };
        }
        var pv6 = parseInt(tailV6.slice(1), 10);
        if (pv6 < 1 || pv6 > 65535) {
          return { ok: false, reason: 'invalid_port', error: 'Port out of range.' };
        }
      }
      if (!isValidIpv6(innerV6)) {
        return { ok: false, reason: 'invalid_ipv6', error: 'Invalid IPv6 address.' };
      }
      host = innerV6;
    } else if (trimmed.indexOf(':') !== -1) {
      var singleColon = trimmed.indexOf(':');
      if (singleColon !== trimmed.lastIndexOf(':')) {
        return { ok: false, reason: 'invalid_scheme_or_host', error: 'Invalid host or unsupported URI scheme.' };
      }
      var lhs = trimmed.slice(0, singleColon);
      var rhs = trimmed.slice(singleColon + 1);
      if (!lhs || lhs.search(/[/?#@]/) !== -1 || !/^[0-9]{1,5}$/.test(rhs)) {
        return { ok: false, reason: 'disallowed_scheme', error: 'Unsupported scheme or invalid host:port target.' };
      }
      var portNum = parseInt(rhs, 10);
      if (portNum < 1 || portNum > 65535) {
        return { ok: false, reason: 'invalid_port', error: 'Port out of range.' };
      }
      host = lhs.toLowerCase();
    } else {
      if (trimmed.search(/[/?#@]/) !== -1) {
        return { ok: false, reason: 'invalid_host', error: 'Raw hostname must not contain path, query, or userinfo.' };
      }
      host = trimmed.toLowerCase();
    }

    if (host.indexOf('*.') === 0) host = host.slice(2);
    while (host.charAt(0) === '.') host = host.slice(1);
    while (host.length > 0 && host.charAt(host.length - 1) === '.') host = host.slice(0, -1);

    if (isValidIpv4(host)) {
      return {
        ok: true,
        kind: 'ip_cidr',
        canonicalTarget: host + '/32',
        binding: 'ip_cidr:' + host + '/32',
        condition: { type: 'ip_cidr', cidr: host + '/32' }
      };
    }
    if (isValidIpv6(host)) {
      return {
        ok: true,
        kind: 'ip_cidr',
        canonicalTarget: host + '/128',
        binding: 'ip_cidr:' + host + '/128',
        condition: { type: 'ip_cidr', cidr: host + '/128' }
      };
    }
    if (isValidRfc1123Hostname(host)) {
      return {
        ok: true,
        kind: 'domain_suffix',
        canonicalTarget: host,
        binding: 'domain:' + host,
        condition: { type: 'domain_suffix', domain: host }
      };
    }
    return {
      ok: false,
      reason: 'invalid_host',
      error: 'Site target must be a valid IP/CIDR or RFC-1123 domain containing at least one dot.'
    };
  }

  function makeLocalErrorEnvelope(code, stepId, field, message, locale) {
    return {
      ok: false,
      code: code,
      step_id: stepId,
      retryable: false,
      facts: field ? { field: field } : {},
      active_locale: locale || 'en',
      message_key: code === 'NOT_FOUND' ? 'err.not_found' : 'err.invalid_argument',
      params: field ? { field: field } : {},
      message: message,
      next_action: null,
      diagnostic: message
    };
  }

  function extractCanonicalHost(raw) {
    var s = String(raw === undefined || raw === null ? '' : raw).trim();
    if (!s) return '';
    if (s.indexOf('*.') === 0) s = s.slice(2);
    while (s.charAt(0) === '.') s = s.slice(1);
    var schemeIdx = s.indexOf('://');
    if (schemeIdx !== -1) s = s.slice(schemeIdx + 3);
    var cutIdx = s.search(/[/?#]/);
    if (cutIdx !== -1) s = s.slice(0, cutIdx);
    var atIdx = s.lastIndexOf('@');
    if (atIdx !== -1) s = s.slice(atIdx + 1);
    if (s.charAt(0) === '[') {
      var closeIdx = s.indexOf(']');
      if (closeIdx !== -1) {
        return s.slice(1, closeIdx).toLowerCase();
      }
    }
    var firstColon = s.indexOf(':');
    if (firstColon !== -1 && firstColon === s.lastIndexOf(':')) {
      s = s.slice(0, firstColon);
    }
    while (s.length > 0 && s.charAt(s.length - 1) === '.') {
      s = s.slice(0, -1);
    }
    return s.trim().toLowerCase();
  }

  function parseDirectCidr(raw) {
    var trimmed = String(raw === undefined || raw === null ? '' : raw).trim();
    if (!trimmed || trimmed.indexOf('://') !== -1) return null;
    var slashIdx = trimmed.indexOf('/');
    if (slashIdx === -1 || slashIdx !== trimmed.lastIndexOf('/')) return null;
    var ipPart = trimmed.slice(0, slashIdx).trim();
    if (ipPart.charAt(0) === '[' && ipPart.charAt(ipPart.length - 1) === ']') {
      ipPart = ipPart.slice(1, -1);
    }
    var prefixStr = trimmed.slice(slashIdx + 1).trim();
    if (!/^[0-9]{1,3}$/.test(prefixStr)) return null;
    var prefix = parseInt(prefixStr, 10);
    if (isValidIpv4(ipPart) && prefix >= 0 && prefix <= 32) {
      return { ip: ipPart, prefix: prefix, isV6: false, cidr: ipPart + '/' + prefix };
    }
    if (isValidIpv6(ipPart) && prefix >= 0 && prefix <= 128) {
      var lowIp = ipPart.toLowerCase();
      return { ip: lowIp, prefix: prefix, isV6: true, cidr: lowIp + '/' + prefix };
    }
    return null;
  }

  function buildRuleCondition(raw) {
    var trimmed = String(raw === undefined || raw === null ? '' : raw).trim();
    var directCidr = parseDirectCidr(trimmed);
    if (directCidr) {
      return { type: 'ip_cidr', cidr: directCidr.cidr };
    }
    var host = extractCanonicalHost(trimmed);
    if (isValidIpv4(host)) {
      return { type: 'ip_cidr', cidr: host + '/32' };
    }
    if (isValidIpv6(host)) {
      return { type: 'ip_cidr', cidr: host + '/128' };
    }
    return { type: 'domain_suffix', domain: host };
  }

  function buildApiEndpointCondition(raw, explicitPort, explicitPath) {
    var trimmed = String(raw === undefined || raw === null ? '' : raw).trim();
    var afterScheme = trimmed;
    var schemeIdx = trimmed.indexOf('://');
    if (schemeIdx !== -1) afterScheme = trimmed.slice(schemeIdx + 3);
    var cutIdx = afterScheme.search(/[/?#]/);
    var authority = cutIdx !== -1 ? afterScheme.slice(0, cutIdx) : afterScheme;
    var remainder = cutIdx !== -1 ? afterScheme.slice(cutIdx) : '';
    var atIdx = authority.lastIndexOf('@');
    var hostport = atIdx !== -1 ? authority.slice(atIdx + 1) : authority;
    var host = extractCanonicalHost(trimmed);
    var parsedPort = typeof explicitPort === 'number' && explicitPort >= 1 && explicitPort <= 65535 ? explicitPort : null;
    if (parsedPort === null) {
      if (hostport.charAt(0) === '[') {
        var closeIdx = hostport.indexOf(']');
        if (closeIdx !== -1 && hostport.charAt(closeIdx + 1) === ':') {
          var p6 = parseInt(hostport.slice(closeIdx + 2), 10);
          if (!isNaN(p6) && p6 >= 1 && p6 <= 65535) parsedPort = p6;
        }
      } else {
        var cIdx = hostport.indexOf(':');
        if (cIdx !== -1 && cIdx === hostport.lastIndexOf(':')) {
          var p4 = parseInt(hostport.slice(cIdx + 1), 10);
          if (!isNaN(p4) && p4 >= 1 && p4 <= 65535) parsedPort = p4;
        }
      }
    }
    var pathVal = typeof explicitPath === 'string' && explicitPath.trim() ? explicitPath.trim() : null;
    if (pathVal === null && remainder.charAt(0) === '/') {
      var qIdx = remainder.search(/[?#]/);
      pathVal = qIdx !== -1 ? remainder.slice(0, qIdx) : remainder;
    }
    var cond = { type: 'api_endpoint', host: host };
    if (parsedPort !== null) cond.port = parsedPort;
    if (pathVal) cond.path_prefix = pathVal;
    return cond;
  }

  function buildProcessAndTargetCondition(processName, targetHost) {
    return {
      type: 'process_and_target',
      process: String(processName === undefined || processName === null ? '' : processName).trim(),
      target_host: extractCanonicalHost(targetHost)
    };
  }

  function formatRuleTestTarget(raw) {
    var trimmed = String(raw === undefined || raw === null ? '' : raw).trim();
    if (!trimmed) return 'https://github.com';
    if (trimmed.indexOf('://') !== -1) return trimmed;
    var directCidr = parseDirectCidr(trimmed);
    if (directCidr) {
      return directCidr.isV6 ? ('https://[' + directCidr.ip + ']') : ('https://' + directCidr.ip);
    }
    if (trimmed.charAt(0) === '[') {
      return 'https://' + trimmed;
    }
    if (isValidIpv6(trimmed)) {
      return 'https://[' + trimmed + ']';
    }
    return 'https://' + trimmed;
  }

  function parseEnvelope(rawResponse) {
    if (!rawResponse || typeof rawResponse !== 'object') {
      return {
        ok: false,
        code: 'INTERNAL_ERROR',
        step_id: 'rpc.parse',
        retryable: true,
        facts: {},
        active_locale: 'en',
        direction: 'ltr',
        message_key: 'err.internal',
        params: {},
        message: 'Invalid RPC response envelope',
        next_action: null,
        diagnostic: 'empty response'
      };
    }
    var env = rawResponse.result && typeof rawResponse.result === 'object'
      ? rawResponse.result
      : rawResponse;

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

  function makeUnreachableEnvelope(locale, endpoint, detail) {
    return {
      ok: false,
      code: 'DAEMON_UNREACHABLE',
      step_id: 'transport',
      retryable: true,
      facts: { endpoint: endpoint || DEFAULT_RPC_URL },
      active_locale: locale || 'en',
      direction: locale === 'ar' ? 'rtl' : 'ltr',
      message_key: 'err.daemon_unreachable',
      params: { socket: endpoint || DEFAULT_RPC_URL },
      message: '',
      next_action: null,
      diagnostic: detail || 'daemon unreachable'
    };
  }

  function createRpcClient(options) {
    var opts = options || {};
    var config = {
      rpcUrl: opts.rpcUrl || DEFAULT_RPC_URL,
      token: opts.token || '',
      locale: opts.locale || 'system',
      transport: opts.transport || 'auto',
      timeoutMs: typeof opts.timeoutMs === 'number' ? opts.timeoutMs : 2500,
      fetchImpl: opts.fetchImpl || (typeof fetch === 'function' ? fetch.bind(root) : null),
      nativeSender: opts.nativeSender || null
    };
    var nextId = 1;
    var mode = 'linked';
    var lastStateVersion = -1;

    function configure(next) {
      if (!next) return;
      if (typeof next.rpcUrl === 'string' && next.rpcUrl) config.rpcUrl = next.rpcUrl;
      if (typeof next.token === 'string') config.token = next.token;
      if (typeof next.locale === 'string' && next.locale) config.locale = next.locale;
      if (typeof next.transport === 'string') config.transport = next.transport;
    }

    function sendNative(payload) {
      if (typeof config.nativeSender === 'function') {
        return Promise.resolve(config.nativeSender(NATIVE_HOST_NAME, payload));
      }
      var extApi = (typeof browser !== 'undefined' && browser.runtime && browser.runtime.sendNativeMessage)
        ? browser
        : ((typeof chrome !== 'undefined' && chrome.runtime && chrome.runtime.sendNativeMessage) ? chrome : null);

      if (!extApi) {
        return Promise.reject(new Error('nativeMessaging unavailable'));
      }
      return new Promise(function (resolve, reject) {
        try {
          var maybePromise = extApi.runtime.sendNativeMessage(NATIVE_HOST_NAME, payload, function (resp) {
            var lastErr = extApi.runtime && extApi.runtime.lastError;
            if (lastErr) {
              reject(new Error(lastErr.message || 'native messaging error'));
              return;
            }
            resolve(resp);
          });
          if (maybePromise && typeof maybePromise.then === 'function') {
            maybePromise.then(resolve, reject);
          }
        } catch (err) {
          reject(err);
        }
      });
    }

    function sendLoopbackHttp(payload, methodTimeoutMs) {
      if (!config.fetchImpl) {
        return Promise.reject(new Error('fetch unavailable'));
      }
      var effectiveTimeout = typeof methodTimeoutMs === 'number' ? methodTimeoutMs : config.timeoutMs;
      var controller = typeof AbortController === 'function' ? new AbortController() : null;
      var timer = null;
      if (controller) {
        timer = setTimeout(function () {
          try { controller.abort(); } catch (e) {}
        }, effectiveTimeout);
      }
      var headers = { 'Content-Type': 'application/json' };
      if (config.token) {
        headers['X-Flx-Token'] = config.token;
      }
      var fetchOpts = {
        method: 'POST',
        headers: headers,
        body: JSON.stringify(payload)
      };
      if (controller) {
        fetchOpts.signal = controller.signal;
      }
      return config.fetchImpl(config.rpcUrl, fetchOpts)
        .then(function (resp) {
          if (timer) clearTimeout(timer);
          if (!resp.ok) {
            return resp.json().catch(function () {
              throw new Error('HTTP ' + resp.status);
            });
          }
          return resp.json();
        })
        .catch(function (err) {
          if (timer) clearTimeout(timer);
          throw err;
        });
    }

    function call(method, params, overrideLocale) {
      var reqLocale = overrideLocale || config.locale || 'system';
      var payload = {
        jsonrpc: '2.0',
        id: nextId,
        method: method,
        params: params || {},
        locale: reqLocale
      };
      nextId += 1;
      if (config.token) {
        payload.token = config.token;
      }

      var longRunning = method === 'sub.fetch' || method === 'sub.refresh' || method === 'heal.run' || method === 'nodes.test_latency';
      var reqTimeoutMs = longRunning ? Math.max(config.timeoutMs, 30000) : config.timeoutMs;
      var attempt;
      if (config.transport === 'native') {
        attempt = sendNative(payload);
      } else if (config.transport === 'http') {
        attempt = sendLoopbackHttp(payload, reqTimeoutMs);
      } else {
        attempt = sendLoopbackHttp(payload, reqTimeoutMs).catch(function () {
          return sendNative(payload);
        });
      }

      return attempt.then(function (raw) {
        var env = parseEnvelope(raw);
        mode = 'linked';
        if (env.facts && typeof env.facts.state_version === 'number') {
          lastStateVersion = env.facts.state_version;
        }
        return env;
      }).catch(function (err) {
        mode = 'lite';
        return makeUnreachableEnvelope(reqLocale, config.rpcUrl, err && err.message ? err.message : 'unreachable');
      });
    }

    function getStatus(locale) {
      return call('status', {}, locale);
    }

    function listNodes(locale) {
      return call('nodes.list', {}, locale);
    }

    function listLeases(locale) {
      return call('lease.list', {}, locale);
    }

    function listIsolatedProxies(locale) {
      return call('isolated_proxy.list', {}, locale);
    }

    function setMode(nextMode, reason, locale) {
      return call('mode.set', {
        mode: nextMode,
        actor_kind: 'human',
        actor_id: 'browser-ext',
        reason: reason || 'browser extension mode switch'
      }, locale);
    }

    function selectNode(outbound, reason, locale) {
      return call('node.select', {
        outbound: outbound,
        actor_kind: 'human',
        actor_id: 'browser-ext',
        reason: reason || 'browser extension exit selection'
      }, locale);
    }

    function addTempDomainRule(domain, outbound, ttlSecs, reason, locale) {
      return call('lease.add', {
        expr: { type: 'domain_suffix', value: domain },
        outbound: outbound,
        ttl_secs: typeof ttlSecs === 'number' ? ttlSecs : 900,
        actor_kind: 'human',
        actor_id: 'browser-ext',
        reason: reason || 'browser context menu temp split rule'
      }, locale);
    }

    function humanPreempt(reason, locale) {
      return call('human.preempt', {
        actor_id: 'browser-ext-owner',
        reason: reason || 'human preempt from browser extension'
      }, locale);
    }

    function setPreferences(theme, prefLocale, locale) {
      var p = {
        actor_kind: 'human',
        actor_id: 'browser-ext',
        reason: 'extension preference update'
      };
      if (theme) p.theme = theme;
      if (prefLocale) p.locale = prefLocale;
      return call('preferences.set', p, locale);
    }

    function diagnose(url, timeoutMs, locale) {
      return call('diagnose', {
        url: url,
        timeout_ms: typeof timeoutMs === 'number' ? timeoutMs : 2000
      }, locale);
    }

    function runHeal(target, opts, locale) {
      var o = opts || {};
      var p = {
        target: target,
        timeout_ms: typeof o.timeout_ms === 'number' ? o.timeout_ms : 1500,
        min_throughput_kbps: typeof o.min_throughput_kbps === 'number' ? o.min_throughput_kbps : 100,
        actor_kind: 'human',
        actor_id: 'browser-ext',
        reason: o.reason || 'browser extension one-click site heal'
      };
      if (o.captive_portal_probe_addr) p.captive_portal_probe_addr = o.captive_portal_probe_addr;
      if (o.captive_portal_probe_host) p.captive_portal_probe_host = o.captive_portal_probe_host;
      if (o.pmtu_probe_addr) p.pmtu_probe_addr = o.pmtu_probe_addr;
      return call('heal.run', p, locale);
    }

    function getMeshStatus(locale) {
      return call('mesh.status', {}, locale);
    }

    function listMeshPeers(locale) {
      return call('mesh.peers', {}, locale);
    }

    function exposeMeshPort(port, allowedPeers, label, allowHighRisk, locale) {
      return call('mesh.expose', {
        port: Number(port),
        allowed_peers: Array.isArray(allowedPeers) ? allowedPeers : [],
        label: label || 'mesh-service',
        allow_high_risk: Boolean(allowHighRisk),
        actor_kind: 'human',
        actor_id: 'browser-ext',
        reason: 'browser extension mesh expose'
      }, locale);
    }

    function intentConnect(target, opts, locale) {
      var o = opts || {};
      return call('intent.connect', Object.assign({
        target: target,
        ttl_secs: typeof o.ttl_secs === 'number' ? o.ttl_secs : 300,
        actor_kind: 'human',
        actor_id: 'browser-ext',
        reason: o.reason || 'browser extension intent route'
      }, o), locale);
    }

    function getLiquidStatus(locale) {
      return call('liquid.status', {}, locale);
    }

    function probeLiquidRoute(target, qosClass, locale) {
      var p = { target: target || 'github.com' };
      if (qosClass) p.qos_class = qosClass;
      return call('liquid.route', p, locale);
    }

    function setLiquidPolicy(opts, locale) {
      var o = opts || {};
      var p = {
        actor_kind: 'human',
        actor_id: 'browser-ext',
        client_plane: 'user',
        trust: 'trusted_user',
        reason: o.reason || 'browser extension liquid policy'
      };
      if (o.share_egress) p.share_egress = o.share_egress;
      if (o.pin_target) p.pin_target = o.pin_target;
      if (o.pin_peer_id) p.pin_peer_id = o.pin_peer_id;
      if (o.clear_pin_target) p.clear_pin_target = o.clear_pin_target;
      if (typeof o.ttl_secs === 'number') p.ttl_secs = o.ttl_secs;
      return call('liquid.policy', p, locale);
    }

    function createPairUri(relayUrl, ttlSecs, locale) {
      var resolvedRelay = (typeof relayUrl === 'string' && relayUrl.trim())
        ? relayUrl.trim()
        : DEFAULT_RELAY_URL;
      var p = {
        relay_url: resolvedRelay,
        ttl_secs: typeof ttlSecs === 'number' ? ttlSecs : 300,
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user',
        reason: 'browser extension one-click pair'
      };
      return call('pair.create', p, locale);
    }

    function inspectPairUri(uri, locale) {
      return call('pair.inspect', { uri: uri || '' }, locale);
    }

    function listRules(locale) {
      return call('rules.list', {}, locale);
    }

    function setRule(condition, outbound, opts, locale) {
      var o = opts || {};
      var p = {
        action: 'upsert',
        condition: condition,
        outbound: String(outbound || 'direct').trim(),
        enabled: o.enabled !== undefined ? Boolean(o.enabled) : true,
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user',
        reason: o.reason || 'browser extension rule upsert'
      };
      if (o.id) p.id = String(o.id);
      if (o.note) p.note = String(o.note);
      return call('rules.set', p, locale);
    }

    function setDomainRule(domain, outbound, opts, locale) {
      var validated = validateBindableSiteTarget(domain);
      if (!validated.ok) {
        return Promise.resolve(makeLocalErrorEnvelope('INVALID_ARGUMENT', 'rules.set', 'domain', validated.error, locale || config.locale));
      }
      var o = opts || {};
      return setRule(
        validated.condition,
        outbound,
        Object.assign({ reason: 'browser extension quick site rule' }, o),
        locale
      );
    }

    function toggleRule(id, enabled, locale) {
      return call('rules.set', {
        action: 'toggle',
        id: String(id || ''),
        enabled: Boolean(enabled),
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user',
        reason: 'browser extension rule toggle'
      }, locale);
    }

    function reorderRules(order, locale) {
      return call('rules.set', {
        action: 'reorder',
        order: Array.isArray(order) ? order.map(String) : [],
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user',
        reason: 'browser extension rule reorder'
      }, locale);
    }

    function setNodePolicy(nodeName, policy, locale) {
      return call('rules.set', {
        action: 'set_node_policy',
        node_name: String(nodeName || ''),
        node_policy: policy || {},
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user',
        reason: 'browser extension node policy update'
      }, locale);
    }

    function deleteNodePolicy(nodeName, locale) {
      return call('rules.set', {
        action: 'delete_node_policy',
        node_name: String(nodeName || ''),
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user',
        reason: 'browser extension node policy delete'
      }, locale);
    }

    function testRule(target, app, optsOrLocale, maybeLocale) {
      var p = { target: String(target || '').trim() };
      if (app) p.app = String(app);
      var reqLocale = maybeLocale;
      if (typeof optsOrLocale === 'string') {
        reqLocale = optsOrLocale;
      } else if (optsOrLocale && typeof optsOrLocale === 'object') {
        if (typeof optsOrLocale.port === 'number') p.port = optsOrLocale.port;
        if (optsOrLocale.path) p.path = String(optsOrLocale.path);
        if (optsOrLocale.node_name) p.node_name = String(optsOrLocale.node_name);
      }
      return call('rules.test', p, reqLocale);
    }

    function recoverNetwork(reason, locale) {
      return call('network.recover', {
        reason: String(reason || 'manual').trim() || 'manual',
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user'
      }, locale);
    }

    function listSubscriptions(locale) {
      return call('sub.list', {}, locale);
    }

    function fetchSubscription(url, group, locale) {
      var p = {
        url: String(url || '').trim(),
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user'
      };
      if (group) p.group = String(group).trim();
      return call('sub.fetch', p, locale);
    }

    function refreshSubscription(group, locale) {
      return call('sub.refresh', {
        group: String(group || '').trim(),
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user'
      }, locale);
    }

    function removeSubscription(group, removeNodes, locale) {
      return call('sub.remove', {
        group: String(group === undefined || group === null ? '' : group).trim(),
        remove_nodes: removeNodes !== false,
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user'
      }, locale);
    }

    function listGroups(locale) {
      return call('group.list', {}, locale);
    }

    function getActiveExits(locale) {
      return call('route.active_exits', {}, locale);
    }

    function toggleGroup(groupId, enabled, locale) {
      return call('group.toggle', {
        group_id: String(groupId || '').trim(),
        enabled: Boolean(enabled),
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user'
      }, locale);
    }

    function upsertGroup(spec, locale) {
      var s = spec || {};
      return call('group.upsert', {
        group_id: String(s.group_id || '').trim(),
        name: String(s.name || '').trim(),
        enabled: s.enabled !== false,
        node_ids: Array.isArray(s.node_ids) ? s.node_ids.map(String) : [],
        strategy: String(s.strategy || 'fastest'),
        outage_policy: String(s.outage_policy || 'strict_hold'),
        bindings: Array.isArray(s.bindings) ? s.bindings.map(String) : [],
        actor_kind: 'human',
        actor_id: 'browser-ext',
        trust: 'trusted_user'
      }, locale);
    }

    function bindSiteToGroup(domain, groupId, opts, locale) {
      var loc = locale || config.locale;
      var validated = validateBindableSiteTarget(domain);
      if (!validated.ok) {
        return Promise.resolve(makeLocalErrorEnvelope('INVALID_ARGUMENT', 'group.upsert', 'domain', validated.error, loc));
      }
      var gid = String(groupId || '').trim();
      if (!gid || /[\x00-\x1f\x7f\s]/.test(gid)) {
        return Promise.resolve(makeLocalErrorEnvelope('INVALID_ARGUMENT', 'group.upsert', 'group_id', 'Invalid outbound group identifier.', loc));
      }
      var o = opts || {};
      var resolveGroup = (o.group && o.group.group_id === gid)
        ? Promise.resolve(o.group)
        : listGroups(loc).then(function (env) {
          if (!env || !env.ok || !env.facts || !Array.isArray(env.facts.groups)) return null;
          var i;
          for (i = 0; i < env.facts.groups.length; i += 1) {
            if (env.facts.groups[i].group_id === gid) return env.facts.groups[i];
          }
          return null;
        });
      return resolveGroup.then(function (grp) {
        if (!grp) {
          return makeLocalErrorEnvelope('NOT_FOUND', 'group.upsert', 'group_id', 'Outbound group not found: ' + gid, loc);
        }
        var nextBindings = Array.isArray(grp.bindings) ? grp.bindings.slice() : [];
        if (nextBindings.indexOf(validated.binding) === -1) {
          nextBindings.push(validated.binding);
        }
        return upsertGroup({
          group_id: grp.group_id,
          name: grp.name || grp.group_id,
          enabled: grp.enabled !== false,
          node_ids: Array.isArray(grp.node_ids) ? grp.node_ids.slice() : [],
          strategy: grp.strategy || 'fastest',
          outage_policy: grp.outage_policy || 'strict_hold',
          bindings: nextBindings
        }, loc);
      });
    }

    return {
      configure: configure,
      call: call,
      getStatus: getStatus,
      listNodes: listNodes,
      listLeases: listLeases,
      listIsolatedProxies: listIsolatedProxies,
      setMode: setMode,
      selectNode: selectNode,
      addTempDomainRule: addTempDomainRule,
      humanPreempt: humanPreempt,
      setPreferences: setPreferences,
      diagnose: diagnose,
      runHeal: runHeal,
      getMeshStatus: getMeshStatus,
      listMeshPeers: listMeshPeers,
      exposeMeshPort: exposeMeshPort,
      intentConnect: intentConnect,
      getLiquidStatus: getLiquidStatus,
      probeLiquidRoute: probeLiquidRoute,
      setLiquidPolicy: setLiquidPolicy,
      createPairUri: createPairUri,
      inspectPairUri: inspectPairUri,
      listRules: listRules,
      setRule: setRule,
      setDomainRule: setDomainRule,
      toggleRule: toggleRule,
      reorderRules: reorderRules,
      setNodePolicy: setNodePolicy,
      deleteNodePolicy: deleteNodePolicy,
      testRule: testRule,
      recoverNetwork: recoverNetwork,
      listSubscriptions: listSubscriptions,
      fetchSubscription: fetchSubscription,
      refreshSubscription: refreshSubscription,
      removeSubscription: removeSubscription,
      listGroups: listGroups,
      getActiveExits: getActiveExits,
      upsertGroup: upsertGroup,
      toggleGroup: toggleGroup,
      bindSiteToGroup: bindSiteToGroup,
      getMode: function () { return mode; },
      getLastStateVersion: function () { return lastStateVersion; },
      getConfig: function () {
        return {
          rpcUrl: config.rpcUrl,
          hasToken: Boolean(config.token),
          locale: config.locale,
          transport: config.transport
        };
      }
    };
  }

  var L1_CAPABILITY_CONTRACT = {
    schema: 'flx.ffi.l1_summary.v1',
    roamTargetMs: 300,
    harVersion: '1.2',
    antiDpiMaxOverheadPct: 15,
    utunRoamTargetMs: 300,
    unmeasuredLatency: '—'
  };

  function formatLatencyMs(rttMs) {
    if (typeof rttMs !== 'number' || !isFinite(rttMs) || rttMs <= 0) {
      return L1_CAPABILITY_CONTRACT.unmeasuredLatency;
    }
    return Math.round(rttMs) + ' ms';
  }

  function normalizeL1Summary(raw) {
    var src = (raw && typeof raw === 'object') ? raw : {};
    var nested = (src.l1_summary && typeof src.l1_summary === 'object') ? src.l1_summary : src;
    var ladder = (nested.protocol_ladder && typeof nested.protocol_ladder === 'object') ? nested.protocol_ladder : {};
    var obs = (nested.l1_observability && typeof nested.l1_observability === 'object') ? nested.l1_observability : {};
    var dtn = (nested.multipath_dtn && typeof nested.multipath_dtn === 'object') ? nested.multipath_dtn : {};
    var cap = (nested.capture_har && typeof nested.capture_har === 'object') ? nested.capture_har : {};
    var r5d = (nested.routing_5d && typeof nested.routing_5d === 'object') ? nested.routing_5d : {};
    var dpi = (nested.anti_dpi_morph && typeof nested.anti_dpi_morph === 'object') ? nested.anti_dpi_morph : {};
    var utun = (nested.utun_self_heal && typeof nested.utun_self_heal === 'object') ? nested.utun_self_heal : {};
    var nat = (nested.nat_traversal && typeof nested.nat_traversal === 'object') ? nested.nat_traversal : {};
    var tiers = Array.isArray(ladder.tiers) ? ladder.tiers.map(String) : [];
    var roamTarget = typeof dtn.roam_target_ms === 'number' ? dtn.roam_target_ms : 0;
    var harVer = typeof cap.har_version === 'string' ? cap.har_version : '';
    var dpiOverhead = typeof dpi.max_overhead_pct === 'number' ? dpi.max_overhead_pct : 0;
    var utunRoam = typeof utun.roam_target_ms === 'number' ? utun.roam_target_ms : 0;
    var compliant = String(nested.schema || '') === L1_CAPABILITY_CONTRACT.schema
      && ladder.strict_hold_supported === true
      && tiers.length >= 4
      && obs.active_tunnels === true
      && obs.split_dns === true
      && obs.zero_fake_0ms_probe === true
      && dtn.enabled === true
      && roamTarget === L1_CAPABILITY_CONTRACT.roamTargetMs
      && dtn.bounded_outage_queue === true
      && cap.fail_closed_privacy_bypass === true
      && harVer === L1_CAPABILITY_CONTRACT.harVersion;
    var wave88Compliant = compliant
      && r5d.mn_multi_exit === true
      && r5d.geo_hot_reload === true
      && r5d.magicdns_flx_isolated === true
      && dpi.enabled === true
      && dpiOverhead === L1_CAPABILITY_CONTRACT.antiDpiMaxOverheadPct
      && utun.anti_loopback_tcp_udp_quic === true
      && utunRoam === L1_CAPABILITY_CONTRACT.utunRoamTargetMs
      && nat.multi_stun === true
      && nat.upnp_pcp === true
      && nat.relay_zero_sec_p2p_upgrade === true;
    return {
      schema: String(nested.schema || ''),
      protocol_ladder: {
        tiers: tiers,
        default_tier: String(ladder.default_tier || ''),
        strict_hold_supported: ladder.strict_hold_supported === true
      },
      l1_observability: {
        active_tunnels: obs.active_tunnels === true,
        split_dns: obs.split_dns === true,
        zero_fake_0ms_probe: obs.zero_fake_0ms_probe === true
      },
      multipath_dtn: {
        enabled: dtn.enabled === true,
        roam_target_ms: roamTarget,
        bounded_outage_queue: dtn.bounded_outage_queue === true
      },
      capture_har: {
        fail_closed_privacy_bypass: cap.fail_closed_privacy_bypass === true,
        har_version: harVer
      },
      routing_5d: {
        mn_multi_exit: r5d.mn_multi_exit === true,
        geo_hot_reload: r5d.geo_hot_reload === true,
        magicdns_flx_isolated: r5d.magicdns_flx_isolated === true
      },
      anti_dpi_morph: {
        enabled: dpi.enabled === true,
        max_overhead_pct: dpiOverhead
      },
      utun_self_heal: {
        anti_loopback_tcp_udp_quic: utun.anti_loopback_tcp_udp_quic === true,
        roam_target_ms: utunRoam
      },
      nat_traversal: {
        multi_stun: nat.multi_stun === true,
        upnp_pcp: nat.upnp_pcp === true,
        relay_zero_sec_p2p_upgrade: nat.relay_zero_sec_p2p_upgrade === true
      },
      wave86_compliant: compliant,
      wave88_compliant: wave88Compliant
    };
  }

  var api = {
    NATIVE_HOST_NAME: NATIVE_HOST_NAME,
    DEFAULT_RPC_URL: DEFAULT_RPC_URL,
    DEFAULT_RELAY_URL: DEFAULT_RELAY_URL,
    L1_CAPABILITY_CONTRACT: L1_CAPABILITY_CONTRACT,
    formatLatencyMs: formatLatencyMs,
    normalizeL1Summary: normalizeL1Summary,
    isValidIpv4: isValidIpv4,
    isValidIpv6: isValidIpv6,
    validateBindableSiteTarget: validateBindableSiteTarget,
    extractCanonicalHost: extractCanonicalHost,
    buildRuleCondition: buildRuleCondition,
    buildApiEndpointCondition: buildApiEndpointCondition,
    buildProcessAndTargetCondition: buildProcessAndTargetCondition,
    formatRuleTestTarget: formatRuleTestTarget,
    parseEnvelope: parseEnvelope,
    createRpcClient: createRpcClient
  };

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api;
  }
  root.FlxExtRpc = api;
})(typeof window !== 'undefined' ? window : globalThis);
