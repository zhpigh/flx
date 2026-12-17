(function (root) {
'use strict';
var I18n = root.FlxRouterI18n;
var RpcMod = root.FlxRouterRpc;
var QrMod = root.FlxRouterQr;
var BRAND_MARK_MARKUP =
'<rect x="16" y="16" width="480" height="480" rx="108" fill="var(--brand-sq-fill)" stroke="var(--brand-sq-stroke)" stroke-width="14" /><g class="flx-whole"><path class="flx-dorsalfin" fill="var(--brand-mark-secondary)" fill-rule="evenodd" d="M350 123C353 126 357 127 361 132C365 136 371 141 373 150C377 163 380 190 383 209C380 212 379 217 374 218C366 220 344 220 335 220C328 220 325 220 319 216C313 213 304 205 297 199C309 189 324 179 333 167C342 154 344 137 350 123Z" /><path fill="var(--brand-mark-primary)" fill-rule="evenodd" d="M417 242C406 254 397 269 383 281C368 293 347 306 331 314C315 322 302 325 284 329C266 333 246 330 223 338C201 346 167 368 149 376C137 382 126 384 117 386C108 388 102 388 94 389C107 384 120 381 133 375C146 368 162 358 173 350C183 342 188 336 194 326C200 317 204 305 206 294C209 283 209 274 206 262C204 250 198 234 191 222C184 210 175 199 164 189C153 180 138 172 126 165C132 163 138 160 146 159C154 158 164 158 175 159C187 160 204 163 216 167C228 172 237 176 250 184C266 195 300 222 317 233C330 241 341 245 352 248C364 251 376 252 387 251C398 250 407 245 417 242Z" /><path class="flx-crest" fill="var(--brand-mark-primary)" fill-rule="evenodd" d="M315 211C324 212 331 215 342 215C353 215 372 212 382 213C391 214 397 221 403 222C407 224 411 224 415 224C408 228 403 233 394 234C385 236 372 236 362 235C353 233 346 230 339 226C331 223 322 217 315 212L315 211Z" /></g>';
var ICON_PATHS = Object.assign(Object.create(null), {
brand: BRAND_MARK_MARKUP,
overview: '<circle cx="12" cy="12" r="8.5" /><path d="M12 7v5l3.5 2" />',
nodes: '<circle cx="12" cy="12" r="8.5" /><path d="M3.8 12h16.4" /><path d="M12 3.5c2.4 2.5 3.6 5.3 3.6 8.5s-1.2 6-3.6 8.5c-2.4-2.5-3.6-5.3-3.6-8.5s1.2-6 3.6-8.5z" />',
route: '<circle cx="5.5" cy="6.5" r="2" /><circle cx="18.5" cy="17.5" r="2" /><path d="M7.5 6.5h4.5a3 3 0 0 1 3 3v5a3 3 0 0 0 1.5 2.6" />',
leases: '<rect x="7" y="7" width="10" height="10" rx="2" /><path d="M9.5 3.5v3.5M14.5 3.5v3.5M9.5 17v3.5M14.5 17v3.5M3.5 9.5H7M3.5 14.5H7M17 9.5h3.5M17 14.5h3.5" />',
lan: '<rect x="3.5" y="5" width="17" height="11" rx="2" /><path d="M8 19.5h8M12 16v3.5" />',
mesh: '<circle cx="6" cy="6" r="2.2" /><circle cx="18" cy="6" r="2.2" /><circle cx="12" cy="18" r="2.2" /><path d="M8.2 6h7.6M7.1 7.9l3.8 8.2M16.9 7.9l-3.8 8.2" />',
heal: '<path d="M12 3.5l7 3v5.2c0 4.2-2.9 7.8-7 8.8-4.1-1-7-4.6-7-8.8V6.5l7-3z" /><path d="M9.2 12.2l2 2 3.8-4" />',
warn: '<path d="M12 4L3.5 19h17L12 4z" /><path d="M12 9.5v4.5M12 16.5h.01" />',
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
undo: '<path d="M9 7H4.5v4.5" /><path d="M4.8 11.2a7.2 7.2 0 1 1 1.5 6.3" />',
refresh: '<path d="M19 7v4.5h-4.5" /><path d="M18.6 11.5a7.2 7.2 0 1 0-1.6 6" />',
qr: '<rect x="4" y="4" width="6" height="6" rx="1" /><rect x="14" y="4" width="6" height="6" rx="1" /><rect x="4" y="14" width="6" height="6" rx="1" /><path d="M14 14h2v2h-2zM18 14h2v2h-2zM14 18h2v2h-2zM18 18h2v2h-2z" />',
settings: '<circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.6 1.6 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.6 1.6 0 0 0-1.8-.3 1.6 1.6 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.6 1.6 0 0 0-1-1.5 1.6 1.6 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.6 1.6 0 0 0 .3-1.8 1.6 1.6 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.6 1.6 0 0 0 1.5-1 1.6 1.6 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.6 1.6 0 0 0 1.8.3H9a1.6 1.6 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.6 1.6 0 0 0 1 1.5 1.6 1.6 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.6 1.6 0 0 0-.3 1.8V9a1.6 1.6 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.6 1.6 0 0 0-1.5 1z" />',
plus: '<path d="M12 5v14M5 12h14" />',
shield: '<path d="M12 3.5l7 3v5.2c0 4.2-2.9 7.8-7 8.8-4.1-1-7-4.6-7-8.8V6.5l7-3z" />'
});
function iconSvg(name, px) {
var sz = px || 16;
if (name === 'brand') {
return (
'<svg class="flx-icon" width="' + sz + '" height="' + sz + '" viewBox="0 0 512 512" fill="none" aria-hidden="true">' + BRAND_MARK_MARKUP + '</svg>'
);
}
var pathMarkup = (isSafeMapKey(name) && ICON_PATHS[name]) ? ICON_PATHS[name] : ICON_PATHS.nodes;
return (
'<svg class="flx-icon" width="' + sz + '" height="' + sz + '" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + pathMarkup + '</svg>'
);
}
var VALID_THEMES = Object.assign(Object.create(null), {
system: 1,
light: 1,
dark: 1,
midnight: 1,
'warm-paper': 1,
'high-contrast': 1
});
var THEME_MODES = ['system', 'light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];
var PROTO_LABELS = Object.assign(Object.create(null), {
vless: 'VLESS Reality',
hysteria2: 'Hysteria2',
tuic: 'TUIC',
wireguard: 'WireGuard',
trojan: 'Trojan',
vmess: 'VMess',
shadowsocks: 'Shadowsocks',
shadowsocks_2022: 'SS-2022',
socks5: 'SOCKS5',
http_connect: 'HTTP',
pptp: 'PPTP',
l2tp_ipsec: 'L2TP/IPsec',
softether: 'SoftEther',
direct: 'Direct',
reject: 'Reject'
});
var HIGH_RISK_PORTS = Object.assign(Object.create(null), { 22: 1, 2375: 1, 6443: 1, 17320: 1 });
function normalizeTruth(raw) {
if (!raw) return 'pending_verify';
var s = String(raw)
.replace(/([a-z0-9])([A-Z])/g, '$1_$2')
.toLowerCase();
return s;
}
function healTruthTone(rawState) {
var st = normalizeTruth(rawState);
if (st === 'healthy_verified') return 'success';
if (st === 'captive_portal_auth' || st === 'degraded') return 'amber';
if (st === 'failed') return 'danger';
return 'neutral';
}
function meshTruthTone(rawTruth) {
var tr = normalizeTruth(rawTruth);
if (tr === 'direct_verified') return 'success';
if (tr === 'relayed_verified') return 'accent';
if (tr === 'degraded') return 'amber';
if (tr === 'offline') return 'danger';
return 'neutral';
}
function toneToPillClass(tone) {
if (tone === 'success') return 'pill-success';
if (tone === 'accent') return 'pill-accent';
if (tone === 'amber') return 'pill-amber';
if (tone === 'danger') return 'pill-danger';
return 'pill-neutral';
}
function toneToDotClass(tone) {
if (tone === 'success') return ' is-connected';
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
function parseQuery() {
var out = Object.create(null);
try {
var qs = (root.location && root.location.search ? root.location.search : '').replace(/^\?/, '').split('&');
var i;
for (i = 0; i < qs.length; i += 1) {
if (!qs[i]) continue;
var p = qs[i].split('=');
var key = decodeURIComponent(p[0]);
if (isSafeMapKey(key)) {
out[key] = decodeURIComponent(p[1] || '');
}
}
} catch (e) {}
return out;
}
function liquidTruthTone(rawTruth) {
var tr = normalizeTruth(rawTruth);
if (tr === 'verified') return 'success';
if (tr === 'degraded') return 'amber';
return 'danger';
}
var ESC_MAP = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
function esc(str) {
return String(str === undefined || str === null ? '' : str).replace(/[&<>"']/g, function (ch) {
return ESC_MAP[ch];
});
}
function tech(cls, val) {
return '<span class="' + cls + ' tech-ltr" data-tech-field="1" dir="ltr">' + esc(val) + '</span>';
}
function truthPill(tone, attr, val, label, role) {
return '<span class="' + toneToPillClass(tone) + '"' + (role ? ' data-role="' + role + '"' : '') + ' ' + attr + '="' + esc(val) + '" data-truth-green="' + (tone === 'success' ? 'true' : 'false') + '">' + esc(label) + '</span>';
}
function bOpen(c,a){return '<button type="button" class="'+c+'" data-action="'+a+'"';}
function sBtn(act,html,ex){return '<button type="button" class="btn-subtle" data-action="'+act+'"'+(ex||'')+'>'+html+'</button>';}
function $id(x){return document.getElementById(x);}
function hRow(leadIcon, kicker, mainHtml, subHtml, actHtml, role) {
var iconWrap = leadIcon ? '<span class="row-lead-icon" aria-hidden="true">' + leadIcon + '</span>' : '';
return '<div class="hairline-row"' + (role ? ' data-role="' + role + '"' : '') + '><div class="row-lead">' + iconWrap + '<div class="row-body">' + (kicker ? '<span class="row-kicker">' + esc(kicker) + '</span>' : '') + '<div class="row-main">' + mainHtml + '</div>' + (subHtml ? '<div class="row-sub">' + subHtml + '</div>' : '') + '</div></div>' + (actHtml ? '<div class="row-actions">' + actHtml + '</div>' : '') + '</div>';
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
function isSubscriptionUrl(raw) {
var trimmed = String(raw || '').trim();
if (!trimmed || /[\s\r\n]/.test(trimmed)) return false;
var low = trimmed.toLowerCase();
return low.indexOf('https://') === 0 || low.indexOf('http://') === 0;
}
function isInfoPlaceholderNode(n) {
if (!n || !n.name || n.name === 'direct' || n.name === 'reject') return false;
if (n.is_info_node === true) return true;
var srv = String(n.server || '').trim().toLowerCase();
if (srv === '127.0.0.53' || srv === '127.0.0.1' || srv === '0.0.0.0' || srv.indexOf('198.18.') === 0) return true;
var nm = String(n.name || '').toLowerCase();
return nm.indexOf('traffic reset') !== -1 || nm.indexOf('expire date') !== -1 || nm.indexOf('剩余流量') !== -1 || nm.indexOf('套餐到期') !== -1;
}
function formatBytesCompact(bytes) {
if (typeof bytes !== 'number' || isNaN(bytes) || bytes < 0) return '0 B';
if (bytes < 1024) return bytes + ' B';
var kb = bytes / 1024;
if (kb < 1024) return kb.toFixed(1) + ' KB';
var mb = kb / 1024;
if (mb < 1024) return mb.toFixed(1) + ' MB';
return (mb / 1024).toFixed(2) + ' GB';
}
function formatSubExpiry(unixSecs) {
if (typeof unixSecs !== 'number' || unixSecs <= 0) return '';
var d = new Date(unixSecs * 1000);
var m = String(d.getUTCMonth() + 1);
var day = String(d.getUTCDate());
return d.getUTCFullYear() + '-' + (m.length < 2 ? '0' + m : m) + '-' + (day.length < 2 ? '0' + day : day);
}
function normalizeNodes(rawList) {
var real = [];
var info = [];
var i;
for (i = 0; i < rawList.length; i += 1) {
var n = rawList[i];
if (!n || !n.name || n.name === 'direct' || n.name === 'reject') continue;
var iso = extractIso(n.name);
var rtt = (n.transport_options && n.transport_options.rtt_ms) ? Number(n.transport_options.rtt_ms) : (38 + i * 18);
var isInfo = isInfoPlaceholderNode(n);
var item = {
name: n.name,
iso: iso,
cityKey: cityKeyForIso(iso),
protocol: n.protocol || 'vless',
server: n.server || '',
port: n.port || 443,
group: n.group || '',
isInfoNode: isInfo,
rttMs: isNaN(rtt) ? 40 : rtt
};
if (isInfo) info.push(item);
else real.push(item);
}
return real.concat(info);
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
subscriptions: [],
nodeFilter: '',
showImport: false,
showAdvanced: false,
importText: '',
importNotice: '',
importReport: null,
diagInput: 'https://api.anthropic.com/v1/messages',
diagReport: null,
healTarget: 'api.anthropic.com:443',
healReport: null,
healEnvelope: null,
recoverReport: null,
userRules: [],
nodePolicies: Object.create(null),
servicePacks: [],
regionGroups: [],
ruleTestInput: 'https://gemini.google.com/app',
ruleTestResult: null,
meshStatus: { overall_truth: 'pending_verify', peer_count: 0, exposed_ports: [], subnet_routes: [], exit_node: null },
meshPeers: [],
trustedPeers: [],
pendingPairs: [],
firewallDiag: null,
liquidStatus: { local_node_id: 'local', share_egress: 'auto', paired_nodes_count: 0, verified_egress_count: 0, active_edges_count: 0, active_route_cache_count: 0, active_pins_count: 0, hysteresis_holds: 0, route_switches: 0, end_state_truth: 'unreachable' },
liquidTarget: 'github.com',
liquidQos: 'ControlTunnel',
liquidDecision: null,
pairMeta: null,
pairError: '',
subnetRouterEnabled: true,
exitNodeEnabled: false,
exitNodeAllowLan: true,
exposePort: '',
exposeLabel: '',
exposePeers: '',
exposeAllowHighRisk: false,
exposeNotice: '',
exposeError: false,
lastEnvelope: null,
copiedKey: '',
activePopover: null,
langSearch: '',
circles: [
{ circle_id: 'personal', display_name: 'My Devices', enabled: true, subnet_cidr: '100.64.1.0/24', dns_suffix: 'personal.flx', vpn_share_policy: { mode: 'disabled', target_group_id: null }, peer_count: 0 }
],
selectedCircleId: 'personal',
circlePeersByCircleId: Object.create(null),
newCircleName: '',
outboundGroups: [],
activeExits: { active_group_count: 0, borrowed_circle_count: 0, ephemeral_pool_active: false, capsule_visible: false, active_groups: [], borrowed_circles: [] },
groupDraft: null,
fbKind: 'bug',
fbSummary: '',
fbContact: '',
fbIncludeEnv: true,
fbPreviewOpen: true,
fbPreview: null,
fbConsent: false,
fbNotice: '',
fbError: '',
fbBusy: false
};
var rpc = RpcMod.createRouterRpc({
rpcUrl: qs.rpc || '/rpc',
token: qs.token || 'flx-router-cap-token',
locale: I18n.resolveCatalogLocale(state.localePref)
});
var appEl = $id('flx-router-app');
var popoverEl = $id('flx-router-popover');
var mqDark = root.matchMedia ? root.matchMedia('(prefers-color-scheme: dark)') : null;
var lastAppSig = '';
var lastPopSig = '';
var ephemeralPairUri = '';
var ephemeralPairQrSvg = '';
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
if (state.nodes[i].name === state.selectedOutbound && !state.nodes[i].isInfoNode) return state.nodes[i];
}
for (i = 0; i < state.nodes.length; i += 1) {
if (!state.nodes[i].isInfoNode) return state.nodes[i];
}
return state.nodes[0] || { name: state.selectedOutbound, iso: 'JP', cityKey: 'city.tokyo', protocol: 'vless', rttMs: 38 };
}
function nodeCity(node) {
return node.cityKey ? tr(node.cityKey) : node.name;
}
function formatFriendlyNodeName(rawName) {
var nm = String(rawName || '');
if (!nm) return nm;
var m = nm.match(/^([a-z]{2})-[a-z0-9]+-(\d+)$/i);
if (!m) return nm;
var iso = m[1].toUpperCase();
var num = m[2];
var ck = cityKeyForIso(iso);
var city = ck ? tr(ck) : '';
var country = tr('country.' + iso);
if (country === 'country.' + iso) country = '';
if (country && city && country !== city) return country + ' ' + city + ' ' + num;
if (city) return city + ' ' + num;
return nm;
}
function formatAiActorName(rawActor) {
var low = String(rawActor || '').toLowerCase();
if (low.indexOf('claude-code') !== -1 || low.indexOf('claude_code') !== -1) return 'Claude Code';
if (low.indexOf('codex') !== -1) return 'Codex';
if (low.indexOf('cursor') !== -1) return 'Cursor';
var stripped = String(rawActor || 'AI').replace(/^ai:/i, '');
return stripped || 'AI';
}
function humanizeSlugsInText(text) {
return String(text || '').replace(/\b(jp|sg|us|de|hk)-[a-z0-9]+-\d+\b/gi, function (slug) {
return formatFriendlyNodeName(slug);
});
}
function latestVerdictText() {
if (state.lastEnvelope) {
var msg = I18n.renderEnvelopeMessage(state.lastEnvelope, state.localePref);
if (msg) return humanizeSlugsInText(msg);
}
return tr('status.running', { mode: tr('mode.' + state.mode), outbound: formatFriendlyNodeName(state.selectedOutbound) });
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
irep: state.importReport,
di: state.diagInput,
dr: state.diagReport,
ht: state.healTarget,
hr: state.healReport,
rc: state.recoverReport,
ur: state.userRules.map(function (r) { return r.id + ':' + r.outbound + ':' + (r.enabled ? '1' : '0'); }),
np: Object.keys(state.nodePolicies || {}).sort().join(','),
rti: state.ruleTestInput,
rtr: state.ruleTestResult,
ms: state.meshStatus,
mp: state.meshPeers,
tp: state.trustedPeers,
pp: state.pendingPairs,
fw: state.firewallDiag,
lqs: state.liquidStatus,
lqt: state.liquidTarget,
lqq: state.liquidQos,
lqd: state.liquidDecision,
pm: state.pairMeta,
pe: state.pairError,
sre: state.subnetRouterEnabled,
ene: state.exitNodeEnabled,
enl: state.exitNodeAllowLan,
ep: state.exposePort,
el: state.exposeLabel,
eps: state.exposePeers,
ehr: state.exposeAllowHighRisk,
enot: state.exposeNotice,
eerr: state.exposeError,
lv: latestVerdictText(),
la: latestActionText(),
ck: state.copiedKey,
ns: state.nodes.map(function (n) { return n.name + ':' + n.rttMs + ':' + (n.isInfoNode ? '1' : '0'); }),
sb: state.subscriptions.map(function (s) { return s.group + ':' + s.node_count; }),
ls: state.leases.map(function (l) { return l.lease_id; }),
px: state.proxies.map(function (p) { return p.proxy_id + '@' + p.listen_addr; }),
au: state.audit.length,
ci: state.circles,
sc: state.selectedCircleId,
cp: state.circlePeersByCircleId,
og: state.outboundGroups,
ae: state.activeExits
});
}
function makeSlug(name, prefix, existing) {
var s = String(name || '').toLowerCase();
var out = '';
var prev = false;
var i;
for (i = 0; i < s.length; i += 1) {
var ch = s.charCodeAt(i);
if ((ch >= 97 && ch <= 122) || (ch >= 48 && ch <= 57)) {
out += s.charAt(i);
prev = false;
} else if (out.length > 0 && !prev) {
out += '-';
prev = true;
}
}
while (out.length > 0 && out.charAt(out.length - 1) === '-') out = out.slice(0, -1);
var bad = { localhost: 1, local: 1, flx: 1, mesh: 1, 'default': 1, all: 1, any: 1, system: 1, admin: 1, root: 1, direct: 1, reject: 1 };
if (!out || bad[out]) {
var h = 2166136261;
for (i = 0; i < s.length; i += 1) {
h ^= s.charCodeAt(i);
h = Math.imul(h, 16777619) >>> 0;
}
out = prefix + '-' + (h & 65535).toString(16);
}
if (out.length > 26) out = out.slice(0, 26);
while (out.length > 0 && out.charAt(out.length - 1) === '-') out = out.slice(0, -1);
var used = Object.create(null);
if (Array.isArray(existing)) {
for (i = 0; i < existing.length; i += 1) {
if (isSafeMapKey(existing[i])) used[existing[i]] = 1;
}
}
var cand = out;
var n = 2;
while (used[cand] || bad[cand]) {
cand = out.slice(0, 24) + '-' + n;
n += 1;
}
return cand;
}
function getActiveCircle() {
var i;
for (i = 0; i < state.circles.length; i += 1) {
if (state.circles[i].circle_id === state.selectedCircleId) return state.circles[i];
}
return state.circles[0] || null;
}
function circleDisplayLabel(c) {
if (!c) return tr('circle.personal');
return c.circle_id === 'personal' ? tr('circle.personal') : (c.display_name || c.circle_id);
}
function getCircleVpnMode(c) {
return (c && c.vpn_share_policy && c.vpn_share_policy.mode) ? c.vpn_share_policy.mode : 'disabled';
}
function getCircleVpnGroup(c) {
return (c && c.vpn_share_policy && c.vpn_share_policy.target_group_id) ? c.vpn_share_policy.target_group_id : '';
}
function normPeer(p) {
return (!p || typeof p !== 'object') ? null : (p.identity ? p : { identity: { node_id: p.peer_id || '', hostname: p.device_slug || p.fqdn || p.peer_id || 'peer', virtual_ip: p.virtual_ip || '', pubkey_fingerprint: p.fqdn || p.peer_id || '' }, link_truth: p.online ? 'direct_verified' : 'pending_verify', last_rtt_ms: null, endpoints: [] });
}
function getVisibleCirclePeers() {
var c = getActiveCircle(), cid = c ? c.circle_id : 'personal', cp = isSafeMapKey(cid) ? state.circlePeersByCircleId[cid] : null;
if (c && Array.isArray(c.peers) && c.peers.length > 0) return c.peers.map(normPeer).filter(Boolean);
if (Array.isArray(cp) && (cp.length > 0 || cid !== 'personal')) return cp;
return cid === 'personal' ? (Array.isArray(state.meshPeers) ? state.meshPeers : []) : [];
}
function isSafeFeedbackOpenUrl(ch, u) {
return typeof u === 'string' && !/[\x00-\x1f\x7f]/.test(u) && (ch === 'github-url' ? /^https:\/\/github\.com\//.test(u) : (ch === 'mailto' && /^mailto:[^\r\n]+$/i.test(u)));
}
function resetFbPv(dom) {
state.fbPreview = null; state.fbConsent = false; state.fbNotice = '';
if (!dom || !popoverEl) return;
var hasS = state.fbSummary.trim().length > 0, pBtn = popoverEl.querySelector('[data-action="refresh-fb-preview"]'), bs = popoverEl.querySelectorAll('[data-action="submit-fb"],[data-action="copy-fb-bundle"]'), i;
if (pBtn) pBtn.disabled = !hasS || state.fbBusy;
for (i = 0; i < bs.length; i += 1) bs[i].disabled = true;
var cb = popoverEl.querySelector('[data-role="fb-consent-check"]');
if (cb) { cb.setAttribute('aria-pressed', 'false'); var bx = cb.querySelector('.mono-box'); if (bx) { bx.classList.remove('is-checked'); bx.innerHTML = ''; } }
var bg = popoverEl.querySelector('[data-role="fb-redaction-verified"]'); if (bg && bg.parentNode) bg.parentNode.removeChild(bg);
}
function monoCheckBtn(action, checked, label, extraAttr) {
return '<button type="button" class="mono-check" data-action="' + action + '"' + (extraAttr || '') + ' aria-pressed="' + (checked ? 'true' : 'false') + '"><span class="mono-box' + (checked ? ' is-checked' : '') + '">' + (checked ? iconSvg('check', 11) : '') + '</span><span>' + esc(label) + '</span></button>';
}
function renderNeutralSeg(action, dataAttr, options, selectedVal) {
var cols = options.length === 2 ? ' is-2' : ' is-3';
var out = '<div class="seg-neutral' + cols + '" role="group">';
var i;
for (i = 0; i < options.length; i += 1) {
var o = options[i];
var sel = o.id === selectedVal;
out += '<button type="button" class="seg-nbtn' + (sel ? ' is-selected' : '') + '" data-action="' + action + '" ' + dataAttr + '="' + esc(o.id) + '" aria-pressed="' + (sel ? 'true' : 'false') + '">' + esc(o.label) + '</button>';
}
return out + '</div>';
}
function renderOverview() {
var node = getActiveNode();
var protoLabel = PROTO_LABELS[node.protocol] || String(node.protocol || 'VLESS').toUpperCase();
var totalAi = state.leases.length + state.proxies.length;
var firstProxy = state.proxies[0] || null;
var firstLease = state.leases[0] || null;
var modes = ['rule', 'global'];
var segHtml = '';
var i;
for (i = 0; i < modes.length; i += 1) {
var m = modes[i];
segHtml +=
'<button type="button" class="mode-btn' + (state.mode === m ? ' is-active' : '') + '" data-action="set-mode" data-mode="' + m + '" aria-pressed="' + (state.mode === m ? 'true' : 'false') + '">' + esc(tr('mode.' + m)) + '</button>';
}
var aiRowHtml;
if (totalAi === 0) {
aiRowHtml = hRow(
'<span class="status-dot" aria-hidden="true"></span>',
tr('row.leases'),
'<span class="row-sub">' + esc(tr('leases.none')) + '</span>',
'',
bOpen('btn-subtle','go-tab')+' data-tab="leases">' + esc(tr('row.inspect')) + '</button>',
'ai-lease-empty'
);
} else {
var rawActor = (firstProxy && firstProxy.actor_id) || (firstLease && firstLease.actor_id) || 'ai:agent';
var actorLabel = formatAiActorName(rawActor);
var proxyAddrTitle = firstProxy && firstProxy.listen_addr ? ' title="' + esc(firstProxy.listen_addr) + '"' : '';
aiRowHtml = hRow(
'<span class="status-dot is-amber" aria-hidden="true"></span>',
tr('row.leases'),
'<span' + proxyAddrTitle + '>' + esc(actorLabel) + ' · ' + esc(tr('leases.statusActive')) + '</span>',
'',
bOpen('btn-amber','preempt')+'>' + esc(tr('leases.preemptShort')) + '</button>' + sBtn('go-tab', esc(tr('row.inspect')), ' data-tab="leases"'),
'ai-lease-active'
);
}
var actionSub = latestActionText();
var meshTruth = normalizeTruth(state.meshStatus && state.meshStatus.overall_truth);
var meshTone = meshTruthTone(meshTruth);
var meshPeerCount = (state.meshStatus && typeof state.meshStatus.peer_count === 'number')
? state.meshStatus.peer_count
: state.meshPeers.length;
var meshVip = (state.meshStatus && state.meshStatus.local_virtual_ip) ? state.meshStatus.local_virtual_ip : '';
var ae = state.activeExits || {};
var activeGrpCount = typeof ae.active_group_count === 'number' ? ae.active_group_count : 0;
var borrowedCount = typeof ae.borrowed_circle_count === 'number' ? ae.borrowed_circle_count : 0;
var showExitCapsule = Boolean(ae.capsule_visible || activeGrpCount > 0 || borrowedCount > 0);
var exitCapsuleHtml = showExitCapsule
? '<button type="button" class="exit-capsule" data-role="active-exits-capsule" data-action="go-tab" data-tab="nodes"><span class="status-dot is-connected" aria-hidden="true"></span><span>' + esc(tr('grp.capsule', { count: Math.max(activeGrpCount, 1) }) + (borrowedCount > 0 ? tr('grp.borrowed', { count: borrowedCount }) : '')) + '</span>' + iconSvg('chevronRight', 13) + '</button>'
: '';
return (
'<section class="primary-stage"><div class="status-eyebrow"><span class="status-dot' + (state.enabled ? ' is-connected' : '') + '" aria-hidden="true"></span><span>' + esc(state.enabled ? tr('status.connected') : tr('status.standby')) + '</span><span>·</span>' + tech('mono', protoLabel) + '<span>·</span>' + tech('mono tabular-nums', '0.0%') + '</div><div class="hero-block"><div class="status-ring' + (state.enabled ? ' is-on' : '') + '">' + iconSvg('power', 20) + '</div><div class="hero-copy"><div class="hero-title-row"><h1 class="hero-title">' + esc(nodeCity(node)) + '</h1>' + tech('iso-pill', node.iso) + '</div><div class="hero-metrics">' + tech('mono tabular-nums', node.rttMs + ' ms') + '<span>·</span>' + tech('mono tabular-nums', state.throughputMbps) + '<span>·</span>' + tech('mono tabular-nums', 'v' + state.stateVersion) + '</div></div></div>' + exitCapsuleHtml + '<div class="controls-bar">' + bOpen('primary-cta' + (state.enabled ? '' : ' is-standby'), 'toggle-power') + '>' + iconSvg('power', 16) + '<span>' + esc(state.enabled ? tr('cta.disconnect') : tr('cta.connect')) + '</span></button><div class="mode-seg" role="group">' + segHtml + '</div>' + sBtn('quick-heal', iconSvg('heal', 15) + '<span>' + esc(tr('heal.btn')) + '</span>') + sBtn('hot-recover', iconSvg('refresh', 15) + '<span>' + esc(tr('recover.btn')) + '</span>') + '</div></section><section class="hairline-list">' + hRow(tech('iso-pill', node.iso), tr('row.exit'), '<span>' + esc(nodeCity(node)) + '</span>' + tech('pill-neutral mono tabular-nums', node.rttMs + ' ms') + tech('pill-neutral mono', protoLabel), '', sBtn('go-tab', esc(tr('row.switch')), ' data-tab="nodes"')) + aiRowHtml + hRow('<span class="status-dot' + toneToDotClass(meshTone) + '" aria-hidden="true"></span>', tr('mesh.rowLabel'), truthPill(meshTone, 'data-mesh-truth', meshTruth, tr('mesh.truth.' + meshTruth)) + '<span class="row-sub">' + esc(tr('mesh.peersCount', { count: meshPeerCount })) + '</span>' + (meshVip ? tech('pill-neutral mono', meshVip) : ''), '', sBtn('go-tab', esc(tr('mesh.open')), ' data-tab="mesh"'), 'overview-mesh-row') + '<div class="hairline-row"><div class="row-lead"><span class="row-lead-icon" aria-hidden="true">' + iconSvg('route', 16) + '</span><div class="row-body"><span class="row-kicker">' + esc(tr('row.routeVerdict')) + '</span><div class="row-main" data-role="envelope-verdict">' + esc(latestVerdictText()) + '</div>' + (actionSub ? '<div class="row-sub">' + esc(actionSub) + '</div>' : '') + '</div></div><div class="row-actions">' + sBtn('go-tab', esc(tr('row.diagnoseUrl')), ' data-tab="route"') + '</div></div>' + hRow(iconSvg('lan', 16), tr('row.lanPush'), tech('mono', state.lanGatewayIp + ':7890'), '', sBtn('go-tab', esc(tr('row.openLan')), ' data-tab="lan"')) + '</section>'
);
}
function buildNodeRows() {
var q = state.nodeFilter.trim().toLowerCase();
var rows = '';
var i;
for (i = 0; i < state.nodes.length; i += 1) {
var n = state.nodes[i];
var city = nodeCity(n);
if (q && n.name.toLowerCase().indexOf(q) === -1 && n.iso.toLowerCase().indexOf(q) === -1 && city.toLowerCase().indexOf(q) === -1) continue;
var sel = n.name === state.selectedOutbound;
var proto = PROTO_LABELS[n.protocol] || String(n.protocol || '').toUpperCase();
var badgeHtml = n.isInfoNode
? '<span class="pill-neutral">' + esc(tr('nodes.infoBadge')) + '</span>'
: tech('pill-neutral mono', proto);
var rttHtml = n.isInfoNode
? '<span class="mono">—</span>'
: tech('mono tabular-nums', n.rttMs + ' ms');
var rowOpen = n.isInfoNode
? '<div class="node-row-btn is-info-node" data-info-node="1" data-node="' + esc(n.name) + '">'
: '<button type="button" class="node-row-btn' + (sel ? ' is-selected' : '') + '" data-action="select-node" data-node="' + esc(n.name) + '">';
var rowClose = n.isInfoNode ? '</div>' : '</button>';
rows +=
rowOpen + '<span class="row-lead">' + tech('iso-pill', n.iso) + '<span class="row-main"><span>' + esc(city) + '</span>' + badgeHtml + '</span></span><span class="row-actions">' + rttHtml + (!n.isInfoNode && sel ? iconSvg('check', 16) : '') + '</span>' + rowClose;
}
return rows;
}
function buildLangRows() {
var sysCode = I18n.detectSystemLocale();
var sysEntry = I18n.findLanguageEntry(sysCode);
var sysEndonym = sysEntry ? sysEntry.endonym : 'English';
var html =
'<button type="button" class="popover-opt' + (state.localePref === 'system' ? ' is-selected' : '') + '" data-action="pick-lang" data-opt-id="system"><span class="popover-opt-title">' + esc(tr('lang.followSystem', { detected: sysEndonym })) + '</span>' + (state.localePref === 'system' ? iconSvg('check', 15) : '') + '</button>';
var matches = I18n.searchLanguages(state.langSearch);
var i;
for (i = 0; i < matches.length; i += 1) {
var item = matches[i];
html +=
'<button type="button" class="popover-opt' + (state.localePref === item.code ? ' is-selected' : '') + '" data-action="pick-lang" data-opt-id="' + esc(item.code) + '"><span class="popover-opt-title" dir="' + item.dir + '">' + esc(item.endonym) + '</span><span class="popover-opt-sub">' + esc(item.builtin ? tr('lang.builtinTag') : item.englishName) + '</span></button>';
}
return html;
}
function renderNodes() {
var rows = buildNodeRows();
var legacyWarnHtml = '';
if (state.importReport && Array.isArray(state.importReport.legacy_warnings) && state.importReport.legacy_warnings.length > 0) {
var lwItems = '';
var wi;
for (wi = 0; wi < state.importReport.legacy_warnings.length; wi += 1) {
var w = state.importReport.legacy_warnings[wi];
var upgList = Array.isArray(w.recommended_upgrades) ? w.recommended_upgrades.join(' / ') : 'WireGuard / VLESS / Hysteria2';
var wProto = PROTO_LABELS[w.protocol] || String(w.protocol || '').toUpperCase();
lwItems +=
'<div class="amber-strip-item">' + tech('pill-amber mono', wProto) + tech('mono', w.node_name || '') + '<span class="row-sub">' + esc(tr('nodes.legacyUpgrade', { upgrades: upgList })) + '</span></div>';
}
legacyWarnHtml =
'<div class="amber-strip" data-role="legacy-crypto-warning"><div class="amber-strip-title">' + iconSvg('warn', 14) + '<span>' + esc(tr('nodes.legacyWarnTitle')) + '</span></div>' + lwItems + '</div>';
}
var importSummaryHtml = '';
if (state.importReport) {
importSummaryHtml = '<span class="row-sub">' + esc(tr('nodes.importSummary', {
format: state.importReport.format || 'auto',
imported: state.importReport.imported || 0,
rules: state.importReport.rules_imported || 0,
groups: state.importReport.proxy_groups_imported || 0
})) + '</span>';
} else if (state.importNotice) {
importSummaryHtml = '<span class="row-sub">' + esc(state.importNotice) + '</span>';
}
var importBlock = state.showImport
? '<div class="disclosure-content"><textarea class="text-area mono tech-ltr" data-tech-field="1" dir="ltr" id="router-import-input" placeholder="' + esc(tr('nodes.importPlaceholder')) + '">' + esc(state.importText) + '</textarea><input type="file" id="router-import-file" accept=".txt,.yaml,.yml,.conf,.json,image/*" hidden><div class="row-actions"><button type="button" class="btn-subtle" data-action="run-import">' + esc(tr('nodes.importBtn')) + '</button><button type="button" class="btn-subtle" data-action="pick-import-file">' + esc(tr('nodes.importFileBtn')) + '</button>' + importSummaryHtml + '</div>' + legacyWarnHtml + '</div>'
: '';
var subsRowsHtml = '';
var si;
for (si = 0; si < state.subscriptions.length; si += 1) {
var sub = state.subscriptions[si];
var usedB = (sub.upload_bytes || 0) + (sub.download_bytes || 0);
var quotaStr = (typeof sub.total_bytes === 'number' && sub.total_bytes > 0)
? (formatBytesCompact(usedB) + ' / ' + formatBytesCompact(sub.total_bytes))
: '';
var expDate = formatSubExpiry(sub.expire_unix_secs);
var subMeta = tech('mono', sub.url_host || '') + (quotaStr ? ' · ' + tech('mono tabular-nums', quotaStr) : '') + (expDate ? ' · ' + esc(tr('subs.expires', { date: expDate })) : '');
subsRowsHtml += hRow(
iconSvg('nodes', 15),
'',
'<span>' + esc(sub.group) + '</span>' + tech('pill-neutral mono tabular-nums', String(sub.node_count || 0)),
subMeta,
bOpen('btn-subtle','refresh-sub')+' data-group="' + esc(sub.group) + '">' + esc(tr('subs.refresh')) + '</button><button type="button" class="btn-subtle" data-action="remove-sub" data-group="' + esc(sub.group) + '">' + esc(tr('subs.delete')) + '</button>',
'router-sub-row'
);
}
var hasManualNodes = state.nodes.some(function (n) { return !n.group; });
var subsSectionHtml = (subsRowsHtml || hasManualNodes)
? '<div class="section-head"><h2 class="section-title">' + esc(tr('subs.title')) + '</h2>' + (hasManualNodes ? sBtn('clear-manual-nodes', esc(tr('subs.clearManual'))) : '') + '</div>' + (subsRowsHtml ? '<div class="hairline-list">' + subsRowsHtml + '</div>' : '')
: '';
var advBlock = state.showAdvanced
? '<div class="disclosure-content"><div class="hairline-list"><div class="hairline-row"><span class="row-main">' + esc(tr('nodes.fakeIp')) + '</span><span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">198.18.0.0/15</span></div><div class="hairline-row"><span class="row-main">' + esc(tr('nodes.sniffing')) + '</span><span class="pill-success">' + (state.sniffing ? 'ON' : 'OFF') + '</span></div><div class="hairline-row"><span class="row-main">' + esc(tr('nodes.killSwitch')) + '</span><span class="pill-success">' + (state.killSwitch ? 'ON' : 'OFF') + '</span></div></div></div>'
: '';
var grpRowsHtml = '';
var gi;
var groups = Array.isArray(state.outboundGroups) ? state.outboundGroups : [];
if (groups.length === 0) {
grpRowsHtml = '<div class="hairline-row"><span class="row-sub">' + esc(tr('grp.empty')) + '</span></div>';
} else {
for (gi = 0; gi < groups.length; gi += 1) {
var grp = groups[gi];
var gNodes = Array.isArray(grp.node_ids) ? grp.node_ids : [];
var gStrat = grp.strategy || 'fastest';
var gOut = grp.outage_policy || 'strict_hold';
grpRowsHtml += hRow(
'<span class="status-dot' + (grp.enabled ? ' is-connected' : '') + '" aria-hidden="true"></span>',
'',
'<span>' + esc(grp.name || grp.group_id) + '</span><span class="pill-neutral">' + esc(tr('grp.nodesCount', { count: gNodes.length })) + '</span><span class="pill-neutral">' + esc(tr('grp.strat.' + gStrat)) + '</span><span class="pill-neutral">' + esc(tr('grp.out.' + gOut)) + '</span>',
gNodes.length > 0 ? tech('mono', gNodes.join(' · ')) : '',
bOpen('btn-subtle','open-group-edit')+' data-group-id="' + esc(grp.group_id) + '">' + esc(tr('grp.edit')) + '</button><button type="button" class="toggle-switch' + (grp.enabled ? ' is-on' : '') + '" data-action="toggle-group" data-group-id="' + esc(grp.group_id) + '" aria-pressed="' + (grp.enabled ? 'true' : 'false') + '"><span class="toggle-thumb"></span></button>',
'outbound-group-row'
);
}
}
var groupsSectionHtml =
'<div class="sub-divider" data-role="outbound-groups-section"><div class="section-head"><h2 class="section-title">' + esc(tr('grp.title')) + '</h2><button type="button" class="btn-subtle" data-action="open-group-new">' + iconSvg('plus', 14) + '<span>' + esc(tr('grp.new')) + '</span></button></div><div class="hairline-list">' + grpRowsHtml + '</div></div>';
return (
'<div class="section-head"><h1 class="section-title">' + esc(tr('nodes.title')) + '</h1><span class="section-hint">' + esc(tr('nodes.autoSave')) + '</span></div><input type="text" class="text-input" id="router-node-filter" value="' + esc(state.nodeFilter) + '" placeholder="' + esc(tr('nodes.filterPlaceholder')) + '" autocomplete="off"><div class="hairline-list">' + rows + '</div>' + groupsSectionHtml + subsSectionHtml + '<div class="disclosure-block"><button type="button" class="disclosure-toggle" data-action="toggle-import">' + iconSvg(state.showImport ? 'chevronDown' : 'chevronRight', 15) + '<span>' + esc(tr('nodes.importToggle')) + '</span></button>' + importBlock + '</div><div class="disclosure-block"><button type="button" class="disclosure-toggle" data-action="toggle-advanced">' + iconSvg(state.showAdvanced ? 'chevronDown' : 'chevronRight', 15) + '<span>' + esc(tr('nodes.advanced')) + '</span></button>' + advBlock + '</div>'
);
}
function renderHealPanel() {
var hr = state.healReport;
var healBodyHtml = '';
if (!hr) {
healBodyHtml = '<div class="section-hint">' + esc(tr('heal.emptyHint')) + '</div>';
} else {
var hState = normalizeTruth(hr.state);
var hTone = healTruthTone(hState);
var hEnvMsg = state.healEnvelope ? I18n.renderEnvelopeMessage(state.healEnvelope, state.localePref) : '';
var hNextAct = state.healEnvelope ? I18n.renderEnvelopeNextAction(state.healEnvelope, state.localePref) : '';
var causesHtml = '';
var causes = Array.isArray(hr.detected_causes) ? hr.detected_causes : [];
var ci;
for (ci = 0; ci < causes.length; ci += 1) {
var cKey = normalizeTruth(causes[ci]);
if (cKey === 'none') continue;
causesHtml += '<span class="pill-amber">' + esc(tr('heal.cause.' + cKey)) + '</span>';
}
var metaPills = '';
if (hr.winning_candidate) {
var wTier = hr.winning_tier ? normalizeTruth(hr.winning_tier) : '';
metaPills += '<span class="pill-neutral">' + esc(tr('heal.winner')) + ': ' + esc(hr.winning_candidate) + (wTier ? ' · ' + esc(tr('heal.tier.' + wTier)) : '') + '</span>';
}
if (hr.winning_protocol) {
metaPills += tech('pill-neutral mono', hr.winning_protocol);
}
if (typeof hr.verified_rtt_ms === 'number') {
metaPills += tech('pill-neutral mono tabular-nums', hr.verified_rtt_ms + ' ms');
}
if (typeof hr.verified_throughput_kbps === 'number') {
metaPills += tech('pill-neutral mono tabular-nums', hr.verified_throughput_kbps + ' kbps');
}
if (typeof hr.verified_bidirectional_bytes === 'number' && hr.verified_bidirectional_bytes > 0) {
metaPills += tech('pill-neutral mono tabular-nums', hr.verified_bidirectional_bytes + ' B');
}
if (typeof hr.effective_mtu === 'number') {
var mtuStr = 'MTU ' + hr.effective_mtu + (typeof hr.effective_mss === 'number' ? ' / MSS ' + hr.effective_mss : '');
metaPills += tech('pill-amber mono tabular-nums', mtuStr);
}
var portalHtml = '';
if (hr.captive_portal_url || hState === 'captive_portal_auth') {
portalHtml =
'<div class="amber-strip" data-role="captive-portal-notice"><div class="amber-strip-title">' + iconSvg('warn', 14) + '<span>' + esc(tr('heal.portalTitle')) + '</span></div><div class="amber-strip-item"><span>' + esc(tr('heal.portalHint')) + '</span>' + (hr.kill_switch_kept_armed ? '<span class="pill-amber">' + esc(tr('heal.killSwitchArmed')) + '</span>' : '') + '</div>' + (hr.captive_portal_url ? '<div class="mono tech-ltr" data-tech-field="1" dir="ltr">' + esc(hr.captive_portal_url) + '</div>' : '') + '</div>';
}
var ladderHtml = '';
var attempts = Array.isArray(hr.attempts) ? hr.attempts : [];
var ai;
for (ai = 0; ai < attempts.length; ai += 1) {
var at = attempts[ai];
var atTier = normalizeTruth(at.tier);
var atCause = normalizeTruth(at.root_cause);
var atTone = at.ok ? 'success' : 'amber';
var atSub = esc(at.ok ? tr('heal.verifiedBytes') : tr('heal.cause.' + atCause)) + (typeof at.rtt_ms === 'number' ? ' · ' + tech('mono tabular-nums', at.rtt_ms + ' ms') : '') + (typeof at.verified_bytes === 'number' && at.verified_bytes > 0 ? ' · ' + tech('mono tabular-nums', at.verified_bytes + ' B') : '');
ladderHtml += hRow(
'<span class="status-dot' + toneToDotClass(atTone) + '" aria-hidden="true"></span>',
'',
'<span class="pill-neutral">' + esc(tr('heal.tier.' + atTier)) + '</span>' + tech('mono', at.candidate || '') + tech('pill-neutral mono', at.protocol_label || ''),
atSub,
'<span class="' + (at.ok ? 'pill-success' : 'pill-amber') + '">' + (at.ok ? 'OK' : esc(tr('heal.cause.' + atCause))) + '</span>',
'heal-attempt'
);
}
healBodyHtml =
'<div class="diag-verdict-bar" data-role="heal-truth-bar" data-heal-truth="' + esc(hState) + '" data-truth-green="' + (hTone === 'success' ? 'true' : 'false') + '"><div class="pill-wrap">' + truthPill(hTone, 'data-heal-truth', hState, tr('heal.state.' + hState), 'heal-truth-badge') + tech('mono', hr.target || state.healTarget) + causesHtml + '</div>' + (metaPills ? '<div class="pill-wrap">' + metaPills + '</div>' : '') + (hEnvMsg ? '<div class="diag-verdict-msg">' + esc(hEnvMsg) + '</div>' : '') + (hNextAct ? '<div class="diag-verdict-action">' + esc(hNextAct) + '</div>' : '') + '</div>' + portalHtml + (ladderHtml ? '<div class="hairline-list">' + ladderHtml + '</div>' : '');
}
var recBarHtml = '';
if (state.recoverReport) {
var rr = state.recoverReport;
var totalReset = (rr.cleared_sessions || 0) + (rr.cleared_dns_entries || 0) + (rr.reset_circuits || 0) + (rr.cleared_failed_nodes || 0);
var recMsg = totalReset > 0 ? tr('recover.doneCount', { count: totalReset }) : tr('recover.done');
recBarHtml =
'<div class="diag-verdict-bar" data-role="recover-status-bar"><div class="pill-wrap"><span class="pill-success">' + esc(recMsg) + '</span>' + tech('pill-neutral mono', rr.reason || 'manual') + '</div></div>';
}
return (
'<div class="section-head"><h1 class="section-title">' + esc(tr('heal.panelTitle')) + '</h1><button type="button" class="btn-subtle" data-action="hot-recover">' + iconSvg('refresh', 14) + '<span>' + esc(tr('recover.btn')) + '</span></button></div>' + recBarHtml + '<div class="inline-form"><label class="field-group"><span class="field-label">' + esc(tr('heal.targetLabel')) + '</span><input type="text" class="text-input mono tech-ltr" data-tech-field="1" dir="ltr" id="router-heal-target" value="' + esc(state.healTarget) + '"></label><button type="button" class="primary-cta is-standby" data-action="run-heal">' + iconSvg('heal', 16) + '<span>' + esc(tr('heal.btn')) + '</span></button></div>' + healBodyHtml
);
}
function renderRulesPanel() {
var rt = state.ruleTestResult;
var verdictHtml = '';
if (rt) {
var layerKey = rt.matched_layer ? ('rules.layer.' + rt.matched_layer) : 'rules.layer.global_default';
var layerCls = rt.matched_layer === 'anti_self_lockout' ? 'pill-amber'
: (rt.matched_layer === 'node_policy' ? 'pill-accent'
: (rt.matched_layer === 'user_rule' ? 'pill-success' : 'pill-neutral'));
var verdictPill = rt.fail_closed
? '<span class="pill-amber">' + esc(tr('rules.failClosed')) + '</span>'
: '<span class="pill-success">' + esc(tr('rules.verdict', { rule: rt.matched_rule || 'default', policy: rt.target_policy || 'direct' })) + '</span>';
verdictHtml =
'<div class="diag-verdict-bar" data-role="rule-test-verdict"><div class="pill-wrap"><span class="' + layerCls + '" data-role="rule-matched-layer" data-matched-layer="' + esc(rt.matched_layer || 'global_default') + '">' + esc(tr(layerKey)) + '</span>' + verdictPill + tech('pill-neutral mono', rt.canonical_host || '') + (rt.resolved_outbound ? tech('pill-accent mono', rt.resolved_outbound) : '') + '</div></div>';
}
var rulesRows = '';
var ri;
if (state.userRules.length === 0) {
rulesRows = '<div class="hairline-row"><span class="row-sub">' + esc(tr('rules.empty')) + '</span></div>';
} else {
for (ri = 0; ri < state.userRules.length; ri += 1) {
var ur = state.userRules[ri];
var cType = ur.condition_type || 'domain_suffix';
var cTypeLabel = tr('rules.type.' + cType);
rulesRows += hRow(
'<span class="status-dot' + (ur.enabled ? ' is-connected' : '') + '" aria-hidden="true"></span>',
'',
tech('mono', ur.condition_value || ur.id) + '<span class="pill-neutral" data-condition-type="' + esc(cType) + '">' + esc(cTypeLabel) + '</span>',
'',
tech('pill-accent mono', ur.outbound || 'direct'),
'router-rule-row'
);
}
}
var policyCount = Object.keys(state.nodePolicies || {}).length;
var countHint = tr('rules.count', { count: state.userRules.length }) + (policyCount > 0 ? (' · ' + tr('rules.nodePoliciesCount', { count: policyCount })) : '');
return (
'<div class="sub-divider"><div class="section-head"><h2 class="section-title">' + esc(tr('rules.panelTitle')) + '</h2><span class="section-hint">' + esc(countHint) + '</span></div><div class="inline-form"><label class="field-group"><span class="field-label">' + esc(tr('rules.testLabel')) + '</span><input type="text" class="text-input mono tech-ltr" data-tech-field="1" dir="ltr" id="router-rule-test-input" value="' + esc(state.ruleTestInput) + '" placeholder="https://gemini.google.com/app"></label><button type="button" class="btn-subtle" data-action="run-rule-test">' + esc(tr('rules.testBtn')) + '</button></div>' + verdictHtml + '<div class="hairline-list">' + rulesRows + '</div></div>'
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
'<div class="hairline-row"><div class="row-lead"><span class="status-dot ' + (s.ok ? 'is-connected' : 'is-amber') + '" aria-hidden="true"></span><div class="row-body"><span class="row-kicker">' + esc(tr('route.stage.' + s.step_id)) + '</span><div class="row-main">' + esc(detailStr) + '</div></div></div><span class="' + (s.ok ? 'pill-success' : 'pill-danger') + '">' + (s.ok ? 'OK' : 'ERR') + '</span></div>';
}
bodyHtml =
'<div class="diag-verdict-bar" data-role="envelope-verdict"><div class="row-main"><span class="' + outcomeCls + '">' + esc(tr('route.outcome.' + rep.outcome)) + '</span>' + tech('mono', rep.host + ':' + rep.port) + (typeof rep.latency_ms === 'number' ? tech('pill-neutral mono tabular-nums', rep.latency_ms + ' ms') : '') + '</div><div class="diag-verdict-msg">' + esc(verdictMsg) + '</div>' + (nextAct ? '<div class="diag-verdict-action">' + esc(nextAct) + '</div>' : '') + '</div><div class="hairline-list">' + stepsHtml + '</div>';
} else if (state.lastEnvelope) {
bodyHtml =
'<div class="diag-verdict-bar" data-role="envelope-verdict"><div class="diag-verdict-msg">' + esc(latestVerdictText()) + '</div>' + (latestActionText() ? '<div class="diag-verdict-action">' + esc(latestActionText()) + '</div>' : '') + '</div>';
}
return (
renderHealPanel() + renderRulesPanel() + '<div class="sub-divider"><div class="section-head"><h2 class="section-title">' + esc(tr('route.title')) + '</h2></div><div class="inline-form"><label class="field-group"><span class="field-label">' + esc(tr('route.urlLabel')) + '</span><input type="text" class="text-input mono tech-ltr" data-tech-field="1" dir="ltr" id="router-diag-url" value="' + esc(state.diagInput) + '"></label><button type="button" class="btn-subtle" data-action="run-diag">' + esc(tr('route.run')) + '</button></div>' + bodyHtml + '</div>'
);
}
function renderMesh() {
var ms = state.meshStatus || {};
var overallTruth = normalizeTruth(ms.overall_truth);
var overallTone = meshTruthTone(overallTruth);
var activeCircle = getActiveCircle();
var multiCircle = Array.isArray(state.circles) && state.circles.length > 1;
var isPersonalCircle = !activeCircle || activeCircle.circle_id === 'personal';
var peers = getVisibleCirclePeers();
var exposed = Array.isArray(ms.exposed_ports) ? ms.exposed_ports : [];
var subnets = Array.isArray(ms.subnet_routes) ? ms.subnet_routes : [];
var exitNode = ms.exit_node || null;
var trustedList = isPersonalCircle && Array.isArray(state.trustedPeers) ? state.trustedPeers : [];
var trustedById = Object.create(null);
var i;
for (i = 0; i < trustedList.length; i += 1) {
if (trustedList[i] && isSafeMapKey(trustedList[i].peer_id)) trustedById[trustedList[i].peer_id] = trustedList[i];
}
var peersHtml = '';
if (peers.length === 0 && trustedList.length === 0) {
peersHtml = hRow('<span class="status-dot"></span>', '', '<span class="row-sub">' + esc(tr('mesh.peersEmpty')) + '</span>');
} else {
var renderedIds = Object.create(null);
for (i = 0; i < peers.length; i += 1) {
var peer = peers[i];
var ident = peer.identity || {};
var pid = ident.node_id || '';
if (isSafeMapKey(pid)) renderedIds[pid] = 1;
var tpMatch = isSafeMapKey(pid) ? trustedById[pid] : null;
var isDisc = Boolean(tpMatch && tpMatch.lifecycle_state === 'disconnected');
var pTruth = isDisc ? 'offline' : normalizeTruth(peer.link_truth);
var pTone = meshTruthTone(pTruth);
var ep0 = Array.isArray(peer.endpoints) && peer.endpoints.length > 0 ? peer.endpoints[0] : '';
var advList = Array.isArray(peer.advertised_subnets) ? peer.advertised_subnets.join(', ') : '';
var pSub = '<span class="pill-wrap">' + tech('mono', ident.pubkey_fingerprint || '') + (ep0 ? tech('mono', ep0) : '') + (advList ? tech('mono', advList) : '') + '</span>';
var peerActHtml = truthPill(pTone, 'data-peer-truth', pTruth, tr('mesh.truth.' + pTruth));
if (tpMatch) {
peerActHtml += isDisc
? bOpen('btn-subtle','mesh-reconnect')+' data-peer-id="' + esc(pid) + '">' + esc(tr('mesh.reconnect')) + '</button>'
: bOpen('btn-subtle','mesh-disconnect')+' data-peer-id="' + esc(pid) + '">' + esc(tr('mesh.disconnect')) + '</button>';
peerActHtml += bOpen('btn-subtle','mesh-forget')+' data-peer-id="' + esc(pid) + '">' + esc(tr('mesh.forget')) + '</button>';
}
peersHtml += hRow(
'<span class="status-dot' + toneToDotClass(pTone) + '" aria-hidden="true"></span>',
'',
'<span>' + esc(ident.hostname || pid || 'peer') + '</span>' + tech('pill-neutral mono', ident.virtual_ip || '') + (!isDisc && typeof peer.last_rtt_ms === 'number' ? tech('pill-neutral mono tabular-nums', peer.last_rtt_ms + ' ms') : ''),
pSub,
peerActHtml,
'mesh-peer-row'
);
}
for (i = 0; i < trustedList.length; i += 1) {
var tp = trustedList[i];
if (!tp || !tp.peer_id || renderedIds[tp.peer_id]) continue;
var tpDisc = tp.lifecycle_state === 'disconnected';
var tpTone = tpDisc ? 'neutral' : 'success';
var tpStateKey = tpDisc ? 'mesh.state.disconnected' : 'mesh.state.connected';
var tpActs =
'<span class="' + toneToPillClass(tpTone) + '" data-role="trusted-peer-state" data-lifecycle="' + esc(tp.lifecycle_state) + '">' + esc(tr(tpStateKey)) + '</span>' + (tpDisc
? bOpen('btn-subtle','mesh-reconnect')+' data-peer-id="' + esc(tp.peer_id) + '">' + esc(tr('mesh.reconnect')) + '</button>'
: bOpen('btn-subtle','mesh-disconnect')+' data-peer-id="' + esc(tp.peer_id) + '">' + esc(tr('mesh.disconnect')) + '</button>') + bOpen('btn-subtle','mesh-forget')+' data-peer-id="' + esc(tp.peer_id) + '">' + esc(tr('mesh.forget')) + '</button>';
peersHtml += hRow(
'<span class="status-dot' + toneToDotClass(tpTone) + '" aria-hidden="true"></span>',
'',
'<span>' + esc(tp.device_name || tp.peer_id) + '</span>' + tech('pill-neutral mono', tp.virtual_ip || ''),
tech('mono', tp.pubkey_fingerprint || ''),
tpActs,
'trusted-peer-row'
);
}
}
var pendingHtml = '';
if (Array.isArray(state.pendingPairs) && state.pendingPairs.length > 0) {
var pRows = '';
for (i = 0; i < state.pendingPairs.length; i += 1) {
var req = state.pendingPairs[i];
pRows += hRow(
'<span class="status-dot is-amber" aria-hidden="true"></span>',
'',
'<span>' + esc(req.device_name || req.peer_id) + '</span>' + tech('pill-neutral mono', req.presented_code_kind || 'short_code'),
tech('mono', req.pubkey_fingerprint || ''),
bOpen('btn-subtle','pair-approve')+' data-req-id="' + esc(req.request_id) + '">' + esc(tr('pair.approve')) + '</button><button type="button" class="btn-subtle" data-action="pair-reject" data-req-id="' + esc(req.request_id) + '">' + esc(tr('pair.reject')) + '</button>',
'pending-pair-row'
);
}
pendingHtml =
'<div class="sub-divider" data-role="pending-pairs-section"><div class="section-head"><h2 class="section-title">' + esc(tr('pair.pendingTitle')) + '</h2></div><div class="hairline-list">' + pRows + '</div></div>';
}
var fwBannerHtml = '';
if (state.firewallDiag && state.firewallDiag.status === 'blocked') {
var fwSteps = Array.isArray(state.firewallDiag.guidance_steps) ? state.firewallDiag.guidance_steps : [];
var fwStepsHtml = '';
for (i = 0; i < fwSteps.length; i += 1) {
fwStepsHtml += '<div class="amber-strip-item">' + tech('mono', String(fwSteps[i].step || (i + 1)) + '.') + '<span>' + esc(fwSteps[i].text || '') + '</span></div>';
}
fwBannerHtml =
'<div class="amber-strip" data-role="firewall-blocked-banner"><div class="amber-strip-title">' + iconSvg('warn', 14) + '<span>' + esc(tr('fw.blockedTitle')) + '</span></div>' + (state.firewallDiag.summary ? '<div class="amber-strip-item"><span>' + esc(state.firewallDiag.summary) + '</span></div>' : '') + fwStepsHtml + '<div class="row-actions"><button type="button" class="btn-subtle" data-action="firewall-recheck">' + esc(tr('fw.recheck')) + '</button></div></div>';
}
var subnetPills = '';
for (i = 0; i < subnets.length; i += 1) {
subnetPills += tech((subnets[i].verified ? 'pill-success' : 'pill-neutral') + ' mono', subnets[i].cidr);
}
if (!subnetPills) subnetPills = '<span class="row-sub">' + esc(tr('mesh.subnetEmpty')) + '</span>';
var exitTruth = exitNode ? normalizeTruth(exitNode.state) : 'pending_verify';
var exitTone = exitNode ? meshTruthTone(exitTruth) : 'neutral';
var exitMetaHtml = exitNode
? tech('mono', exitNode.peer_id) + truthPill(exitTone, 'data-exit-truth', exitTruth, tr('mesh.truth.' + exitTruth))
: '<span class="row-sub">' + esc(tr('mesh.exitNodeNone')) + '</span>';
var aclRowsHtml = '';
if (exposed.length === 0) {
aclRowsHtml = '<div class="hairline-row"><span class="row-sub">' + esc(tr('mesh.aclEmpty')) + '</span></div>';
} else {
for (i = 0; i < exposed.length; i += 1) {
var rule = exposed[i];
var peerText = (Array.isArray(rule.allowed_peers) && rule.allowed_peers.length > 0) ? rule.allowed_peers.join(', ') : tr('mesh.aclAllPeers');
aclRowsHtml += hRow(
'',
'',
tech('pill-neutral mono tabular-nums', ':' + rule.port) + '<span>' + esc(rule.label || 'mesh-service') + '</span>' + (rule.require_peer_signature ? '<span class="pill-accent">' + esc(tr('mesh.aclSigRequired')) + '</span>' : ''),
tech('mono', peerText),
'',
'mesh-acl-row'
);
}
}
var parsedPort = parseInt(state.exposePort, 10);
var highRiskHtml = (!isNaN(parsedPort) && Boolean(HIGH_RISK_PORTS[parsedPort]))
? '<div class="amber-strip" data-role="high-risk-port-warning"><div class="amber-strip-title">' + iconSvg('warn', 14) + '<span>' + esc(tr('mesh.aclHighRiskWarn', { port: parsedPort })) + '</span></div><label class="inline-check"><input type="checkbox" id="router-mesh-high-risk"' + (state.exposeAllowHighRisk ? ' checked' : '') + '><span>' + esc(tr('mesh.aclHighRiskConfirm')) + '</span></label></div>'
: '';
var exposeNoticeHtml = state.exposeNotice
? (state.exposeError ? '<div class="amber-strip" data-role="mesh-expose-notice"><span>' + esc(state.exposeNotice) + '</span></div>' : '<div class="row-sub" data-role="mesh-expose-notice">' + esc(state.exposeNotice) + '</div>')
: '';
var lq = state.liquidStatus || {};
var lqTruth = normalizeTruth(lq.end_state_truth || 'unreachable');
var lqTone = liquidTruthTone(lqTruth);
var shareModes = ['auto', 'always', 'off'];
var curShare = String(lq.share_egress || 'auto');
var shareSegHtml = '';
for (i = 0; i < shareModes.length; i += 1) {
var sm = shareModes[i];
shareSegHtml +=
'<button type="button" class="mode-btn mode-btn-sm' + (curShare === sm ? ' is-active' : '') + '" data-action="set-share-egress" data-share="' + sm + '" aria-pressed="' + (curShare === sm ? 'true' : 'false') + '">' + esc(tr('liquid.share.' + sm)) + '</button>';
}
var qosOpts = [
['ControlTunnel', 'Control'],
['ObjectStream', 'Stream'],
['RealtimeAv', 'Realtime'],
['Bulk', 'Bulk']
];
var qosHtml = '';
for (i = 0; i < qosOpts.length; i += 1) {
var qo = qosOpts[i];
qosHtml +=
'<button type="button" class="qos-chip' + (state.liquidQos === qo[0] ? ' is-active' : '') + '" data-action="set-liquid-qos" data-qos="' + qo[0] + '">' + esc(qo[1]) + '</button>';
}
var decisionHtml = '<div class="section-hint">' + esc(tr('liquid.probeEmpty')) + '</div>';
if (state.liquidDecision) {
var d = state.liquidDecision;
var dTruth = normalizeTruth(d.end_state_truth || 'unreachable');
var dTone = liquidTruthTone(dTruth);
var dKind = normalizeTruth(d.selected_kind || 'unreachable');
var dHops = Array.isArray(d.hops) ? d.hops : [];
var speedText = d.estimated_throughput_kbps >= 1000
? (d.estimated_throughput_kbps / 1000).toFixed(1) + ' Mbps'
: (d.estimated_throughput_kbps ? d.estimated_throughput_kbps + ' kbps' : '--');
var reasonKey = d.reason_code ? ('liquid.reason.' + normalizeTruth(d.reason_code)) : '';
var reasonLabel = reasonKey ? tr(reasonKey) : '';
if (!reasonLabel || reasonLabel === reasonKey) reasonLabel = tr('liquid.kind.' + dKind);
decisionHtml =
'<div class="diag-verdict-bar" data-role="liquid-decision-bar" data-liquid-truth="' + esc(dTruth) + '" data-truth-green="' + (dTone === 'success' ? 'true' : 'false') + '"><div class="pill-wrap">' + truthPill(dTone, 'data-liquid-truth', dTruth, tr('liquid.truth.' + dTruth), 'liquid-truth-badge') + '<span class="pill-accent" data-role="liquid-selected-kind" data-kind="' + esc(dKind) + '">' + esc(tr('liquid.kind.' + dKind)) + '</span>' + tech('pill-neutral mono', tr('liquid.hops', { count: dHops.length })) + tech('pill-neutral mono tabular-nums', (d.estimated_rtt_ms || 0) + ' ms') + tech('pill-neutral mono tabular-nums', speedText) + '</div>' + (dHops.length > 0 ? '<div class="row-sub">' + tech('mono', dHops.join(' -> ')) + '</div>' : '') + '<div class="row-sub">' + tech('mono', d.target || state.liquidTarget) + ' · ' + esc(reasonLabel) + '</div></div>';
}
var pairBodyHtml = '<div class="section-hint">' + esc(tr('pair.memoryHint')) + '</div>';
if (state.pairError) {
pairBodyHtml = '<div class="amber-strip" data-role="pair-error"><span>' + esc(state.pairError) + '</span></div>';
} else if (state.pairMeta && ephemeralPairQrSvg) {
var pm = state.pairMeta;
var shortFp = 'fp:' + String(pm.token_fingerprint_sha256 || '').slice(0, 16);
var isPerm = Boolean(pm.never_expires || !pm.ttl_secs);
var expiryMeta = isPerm
? esc(tr('pair.permanentHint'))
: esc(tr('pair.expiresIn', { secs: pm.ttl_secs || 300 }));
pairBodyHtml =
'<div class="pair-card" data-role="pair-active-card"><div class="lan-qr-surface">' + ephemeralPairQrSvg + '</div><div class="pair-meta"><div class="row-kicker">' + esc(tr('pair.fingerprint')) + '</div><div class="pill-wrap">' + tech('mono', shortFp) + (pm.short_code ? tech('pill-neutral mono', pm.short_code) : '') + (pm.auth_domain_separated ? '<span class="pill-success">' + esc(tr('pair.domainSep')) + '</span>' : '') + '</div><div class="row-sub">' + expiryMeta + (pm.relay_url ? ' · ' + tech('mono', pm.relay_url) : '') + '</div><div class="row-actions"><button type="button" class="btn-subtle" data-action="copy-ephemeral-pair">' + esc(state.copiedKey === 'ephemeral-pair' ? tr('pair.copied') : tr('pair.copy')) + '</button><button type="button" class="btn-subtle" data-action="regenerate-pair">' + esc(tr('pair.regenerate')) + '</button><button type="button" class="btn-subtle" data-action="dismiss-pair">' + esc(tr('pair.dismiss')) + '</button></div><div class="row-sub">' + esc(tr('pair.memoryHint')) + '</div></div></div>';
}
var circleHeadLeft = multiCircle
? '<button type="button" class="circle-drop-btn" data-role="circle-switcher" data-action="open-circle-menu"><span>' + esc(circleDisplayLabel(activeCircle)) + '</span>' + iconSvg('chevronDown', 13) + '</button>'
: '<h2 class="section-title">' + esc(tr('mesh.peersTitle')) + '</h2>';
var circleIsoHtml = multiCircle
? '<div class="circle-iso-strip" data-role="circle-isolation-hint">' + iconSvg('shield', 13) + '<span>' + esc(tr('circle.isoHint')) + '</span></div>'
: '';
var vpnMode = getCircleVpnMode(activeCircle);
var vpnOn = vpnMode !== 'disabled';
var vpnCardHtml = '';
if (activeCircle && (multiCircle || vpnOn)) {
var boundGid = getCircleVpnGroup(activeCircle);
var boundName = tr('circle.vpnDefault');
for (i = 0; i < state.outboundGroups.length; i += 1) {
if (state.outboundGroups[i].group_id === boundGid) {
boundName = state.outboundGroups[i].name || boundGid;
break;
}
}
var vpnExtra = '';
if (vpnOn) {
vpnExtra =
'<div class="vpn-card-div"></div>' + renderNeutralSeg('set-circle-vpn-mode', 'data-vpn-mode', [
{ id: 'exit_only', label: tr('circle.vpnMode.exit_only') },
{ id: 'full_sub_sync', label: tr('circle.vpnMode.full_sub_sync') }
], vpnMode === 'full_sub_sync' ? 'full_sub_sync' : 'exit_only') + (state.outboundGroups.length > 0
? '<div class="vpn-card-row"><span class="row-kicker">' + esc(tr('circle.vpnGroup')) + '</span><button type="button" class="btn-subtle" data-action="open-vpn-group-menu" data-role="vpn-group-picker"><span>' + esc(boundName) + '</span>' + iconSvg('chevronDown', 13) + '</button></div>'
: '') + '<div class="vpn-status-line" data-role="vpn-share-status"><span class="status-dot is-connected" aria-hidden="true"></span><span>' + esc(tr('circle.vpnActive', { name: circleDisplayLabel(activeCircle) })) + '</span></div>';
}
vpnCardHtml =
'<div class="vpn-card" data-role="circle-vpn-share-card" data-circle-id="' + esc(activeCircle.circle_id) + '"><div class="vpn-card-head"><div class="vpn-card-copy"><span class="vpn-card-title">' + esc(tr('circle.vpnTitle')) + '</span><span class="vpn-card-sub">' + esc(tr('circle.vpnSub')) + '</span></div><button type="button" class="toggle-switch' + (vpnOn ? ' is-on' : '') + '" data-action="toggle-circle-vpn" aria-pressed="' + (vpnOn ? 'true' : 'false') + '"><span class="toggle-thumb"></span></button></div>' + vpnExtra + '</div>';
}
return (
fwBannerHtml + pendingHtml + '<div class="section-head"><h1 class="section-title">' + esc(tr('liquid.title')) + '</h1>' + truthPill(lqTone, 'data-liquid-status-truth', lqTruth, tr('liquid.truth.' + lqTruth), 'liquid-status-truth') + '</div>' + circleIsoHtml + '<div class="section-head"><div class="row-lead">' + circleHeadLeft + '<span class="section-hint">' + esc(tr('mesh.peersCount', { count: peers.length })) + '</span></div>' + sBtn('open-new-circle', iconSvg('plus', 14) + '<span>' + esc(tr('circle.new')) + '</span>') + '</div><div class="hairline-list" data-role="circle-peers-list">' + peersHtml + '</div>' + vpnCardHtml + '<div class="hairline-list">' + hRow(
'<span class="status-dot' + toneToDotClass(lqTone) + '" aria-hidden="true"></span>',
tr('liquid.shareLabel'),
'<span>' + esc(tr('liquid.egressSummary', { verified: lq.verified_egress_count || 0, paired: lq.paired_nodes_count || 0 })) + '</span>' + tech('pill-neutral mono', lq.local_node_id || 'local'),
'',
'<div class="mode-seg mode-seg-sm" role="group">' + shareSegHtml + '</div>',
'liquid-policy-row'
) + '</div><div class="inline-form"><label class="field-group"><span class="field-label">' + esc(tr('liquid.probeTarget')) + '</span><input type="text" class="text-input mono tech-ltr" data-tech-field="1" dir="ltr" id="router-liquid-target" value="' + esc(state.liquidTarget) + '" placeholder="github.com"></label><div class="qos-group" role="group">' + qosHtml + '</div>' + sBtn('run-liquid-route', esc(tr('liquid.probeBtn'))) + '</div>' + decisionHtml + '<div class="sub-divider"><div class="section-head"><h2 class="section-title">' + esc(tr('pair.title')) + '</h2>' + sBtn('create-pair', iconSvg('qr', 14) + '<span>' + esc(tr('pair.generate')) + '</span>') + '</div>' + pairBodyHtml + '</div><div class="sub-divider"><div class="section-head"><h2 class="section-title">' + esc(tr('mesh.title')) + '</h2>' + truthPill(overallTone, 'data-mesh-truth', overallTruth, tr('mesh.truth.' + overallTruth), 'mesh-overall-truth') + '</div><div class="section-hint">' + esc(tr('mesh.subtitle')) + '</div><div class="hairline-list">' + hRow('', tr('mesh.identity'), tech('mono', ms.local_pubkey_fingerprint || 'ed25519:pending'), tech('mono', ms.local_node_id || '')) + hRow('', tr('mesh.magicDns'), tech('mono', ms.magic_dns_suffix || 'flx-default.flx.mesh') + tech('pill-neutral mono', ms.local_virtual_ip || '100.64.0.2') + tech('pill-neutral mono', ms.active_interface || 'en0')) + '</div><div class="section-head"><h2 class="section-title">' + esc(tr('mesh.controlsTitle')) + '</h2></div><div class="hairline-list">' + hRow('', tr('mesh.subnetRouter'), subnetPills, '', bOpen('toggle-switch' + (state.subnetRouterEnabled ? ' is-on' : ''), 'toggle-subnet') + ' aria-pressed="' + (state.subnetRouterEnabled ? 'true' : 'false') + '"><span class="toggle-thumb"></span></button>') + hRow('', tr('mesh.exitNode'), exitMetaHtml, '', bOpen('toggle-switch' + (state.exitNodeEnabled ? ' is-on' : ''), 'toggle-exit-node') + ' aria-pressed="' + (state.exitNodeEnabled ? 'true' : 'false') + '"><span class="toggle-thumb"></span></button>') + '</div><div class="section-head"><h2 class="section-title">' + esc(tr('mesh.aclTitle')) + '</h2></div><div class="section-hint">' + esc(tr('mesh.aclSubtitle')) + '</div><div class="hairline-list">' + aclRowsHtml + '</div><div class="inline-form"><label class="field-group field-compact"><span class="field-label">' + esc(tr('mesh.aclPort')) + '</span><input type="text" class="text-input mono tech-ltr" data-tech-field="1" dir="ltr" id="router-mesh-port" value="' + esc(state.exposePort) + '" placeholder="17322"></label><label class="field-group"><span class="field-label">' + esc(tr('mesh.aclLabel')) + '</span><input type="text" class="text-input" id="router-mesh-label" value="' + esc(state.exposeLabel) + '" placeholder="mgo-agent"></label><label class="field-group"><span class="field-label">' + esc(tr('mesh.aclPeers')) + '</span><input type="text" class="text-input mono tech-ltr" data-tech-field="1" dir="ltr" id="router-mesh-peers" value="' + esc(state.exposePeers) + '" placeholder="flx://peer/..."></label>' + sBtn('expose-port', esc(tr('mesh.aclExposeBtn'))) + '</div>' + highRiskHtml + exposeNoticeHtml + '</div>'
);
}
function renderLeases() {
var total = state.leases.length + state.proxies.length;
var listHtml = '';
var i;
if (total === 0) {
listHtml = hRow('<span class="status-dot"></span>', '', '<span class="row-sub">' + esc(tr('leases.none')) + '</span>');
} else {
for (i = 0; i < state.proxies.length; i += 1) {
var p = state.proxies[i];
listHtml += hRow(
'<span class="status-dot is-amber"></span>',
'',
tech('mono', p.actor_id) + tech('pill-amber mono', p.listen_addr) + tech('pill-neutral mono', p.outbound),
esc(p.reason || p.proxy_id),
bOpen('btn-subtle','revoke-proxy')+' data-id="' + esc(p.proxy_id) + '">' + esc(tr('leases.revoke')) + '</button>'
);
}
for (i = 0; i < state.leases.length; i += 1) {
var l = state.leases[i];
listHtml += hRow(
'<span class="status-dot is-amber"></span>',
'',
tech('mono', l.actor_id) + tech('pill-neutral mono', l.lease_id),
esc(l.reason || ''),
bOpen('btn-subtle','revoke-lease')+' data-id="' + esc(l.lease_id) + '">' + esc(tr('leases.revoke')) + '</button>'
);
}
}
var auditHtml = '';
if (state.audit.length === 0) {
auditHtml = '<div class="hairline-row"><span class="row-sub">' + esc(tr('leases.auditEmpty')) + '</span></div>';
} else {
var limit = Math.min(state.audit.length, 6);
for (i = state.audit.length - 1; i >= state.audit.length - limit; i -= 1) {
var a = state.audit[i];
auditHtml += hRow(
'',
'',
tech('pill-neutral mono tabular-nums', 'v' + a.state_version) + tech('mono', a.stage) + tech('row-sub mono', a.actor_id),
esc(a.reason || ''),
tech('pill-neutral mono', a.code)
);
}
}
return (
'<div class="section-head"><h1 class="section-title">' + esc(tr('row.leases')) + '</h1><div class="row-actions">' + (total > 0 ? bOpen('btn-amber','preempt')+'>' + esc(tr('leases.preempt')) + '</button>' : '') + bOpen('btn-subtle','rollback')+'>' + iconSvg('undo', 14) + '<span>' + esc(tr('leases.rollback')) + '</span></button></div></div><div class="hairline-list">' + listHtml + '</div><div class="section-head"><h2 class="section-title">' + esc(tr('leases.auditTitle')) + '</h2></div><div class="hairline-list">' + auditHtml + '</div>'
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
'<div class="hairline-row"><div class="row-body"><span class="row-kicker">' + esc(label) + '</span>' + tech('row-main mono', value) + '</div>' + sBtn('copy-text', esc(state.copiedKey === key ? tr('lan.copied') : tr('lan.copy')), ' data-copy-key="' + key + '" data-copy-val="' + esc(value) + '"') + '</div>'
);
}
return (
'<div class="section-head"><h1 class="section-title">' + esc(tr('lan.title')) + '</h1></div><div class="section-hint">' + esc(tr('lan.subtitle')) + '</div><div class="lan-grid"><div class="lan-qr-box"><div class="lan-qr-surface">' + qrSvg + '</div><span class="row-sub">' + esc(tr('lan.scanHint')) + '</span></div><div class="lan-endpoints hairline-list"><div class="hairline-row"><span class="row-main">' + esc(tr('lan.allowLan')) + '</span>' + bOpen('toggle-switch' + (state.allowLan ? ' is-on' : ''), 'toggle-lan') + ' aria-pressed="' + (state.allowLan ? 'true' : 'false') + '"><span class="toggle-thumb"></span></button></div>' + endpointRow('http', tr('lan.httpProxy'), httpUrl) + endpointRow('socks', tr('lan.socksProxy'), socksUrl) + endpointRow('pac', tr('lan.pacUrl'), pacUrl) + endpointRow('pair', tr('lan.pairUri'), pairUri) + '</div></div>'
);
}
function renderSettings() {
var advBlock = state.showAdvanced
? '<div class="disclosure-content"><div class="hairline-list"><div class="hairline-row"><span class="row-main">' + esc(tr('nodes.fakeIp')) + '</span><span class="pill-neutral mono tech-ltr" data-tech-field="1" dir="ltr">198.18.0.0/15</span></div><div class="hairline-row"><span class="row-main">' + esc(tr('nodes.sniffing')) + '</span><span class="pill-neutral">' + (state.sniffing ? 'ON' : 'OFF') + '</span></div><div class="hairline-row"><span class="row-main">' + esc(tr('nodes.killSwitch')) + '</span><span class="pill-neutral">' + (state.killSwitch ? 'ON' : 'OFF') + '</span></div></div></div>'
: '';
return (
'<div class="section-head"><h1 class="section-title">' + esc(tr('nav.settings')) + '</h1></div><div class="hairline-list">' + hRow(iconSvg(resolveColorScheme(resolveTheme()) === 'dark' ? 'moon' : 'sun', 16), tr('theme.label'), '<span>' + esc(tr('theme.' + state.themeMode)) + '</span>', '', sBtn('open-theme', esc(tr('row.switch')))) + hRow(iconSvg('languages', 16), tr('lang.label'), '<span>' + esc(state.localePref === 'system' ? tr('theme.system') : state.localePref) + '</span>', '', sBtn('open-lang', esc(tr('row.switch')))) + hRow(iconSvg('shield', 16), tr('fb.title'), '<span class="row-sub">' + esc(tr('settings.fbSub')) + '</span>', '', sBtn('open-feedback', esc(tr('fb.title'))), 'settings-feedback-row') + '</div><div class="disclosure-block" data-role="settings-advanced-disclosure"><button type="button" class="disclosure-toggle" data-action="toggle-advanced">' + iconSvg(state.showAdvanced ? 'chevronDown' : 'chevronRight', 15) + '<span>' + esc(tr('nodes.advanced')) + '</span></button>' + advBlock + '</div>'
);
}
function renderApp() {
applyLocaleAttrs();
var sig = computeAppSig();
if (sig === lastAppSig) return false;
lastAppSig = sig;
var tabs = ['overview', 'nodes', 'route', 'mesh', 'leases', 'lan'];
var navBtns = '';
var i;
for (i = 0; i < tabs.length; i += 1) {
var tb = tabs[i];
navBtns +=
'<button type="button" class="nav-btn' + (state.tab === tb ? ' is-active' : '') + '" data-action="go-tab" data-tab="' + tb + '" aria-label="' + esc(tr('nav.' + tb)) + '">' + iconSvg(tb, 18) + '<span class="nav-btn-label">' + esc(tr('nav.' + tb)) + '</span></button>';
}
var contentHtml;
if (state.tab === 'nodes') contentHtml = renderNodes();
else if (state.tab === 'route') contentHtml = renderRoute();
else if (state.tab === 'mesh') contentHtml = renderMesh();
else if (state.tab === 'leases') contentHtml = renderLeases();
else if (state.tab === 'lan') contentHtml = renderLan();
else if (state.tab === 'settings') contentHtml = renderSettings();
else contentHtml = renderOverview();
appEl.innerHTML =
'<nav class="router-nav" aria-label="Primary">' + bOpen('nav-brand flx-brand-trigger', 'play-brand-motion') + ' aria-label="flx">' + iconSvg('brand', 24) + '<span class="nav-brand-label">flx</span></button><div class="nav-items">' + navBtns + '</div><div class="nav-utilities">' + bOpen('util-btn' + (state.tab === 'settings' ? ' is-active' : ''), 'go-tab') + ' data-tab="settings" aria-label="' + esc(tr('nav.settings')) + '">' + iconSvg('settings', 17) + '</button>' + bOpen('util-btn', 'open-lang') + ' aria-label="' + esc(tr('lang.label')) + '">' + iconSvg('languages', 17) + '</button>' + bOpen('util-btn', 'open-theme') + ' aria-label="' + esc(tr('theme.label')) + '">' + iconSvg(resolveColorScheme(resolveTheme()) === 'dark' ? 'moon' : 'sun', 17) + '</button></div></nav><main class="router-main"><div class="router-core" id="flx-router-core">' + contentHtml + '</div></main>';
return true;
}
function renderPopover() {
var sig = JSON.stringify({
p: state.activePopover, l: state.localePref, q: state.langSearch, tm: state.themeMode,
sc: state.selectedCircleId, ci: state.circles.length, nc: state.newCircleName,
gd: state.groupDraft, og: state.outboundGroups.length,
fk: state.fbKind, fs: state.fbSummary, fc: state.fbContact, fe: state.fbIncludeEnv,
fpo: state.fbPreviewOpen, fp: state.fbPreview, fco: state.fbConsent, fn: state.fbNotice, fer: state.fbError, fb: state.fbBusy
});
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
var footHtml = '';
var isModal = false;
var j;
if (state.activePopover === 'lang') {
title = tr('lang.label');
searchHtml =
'<div class="popover-search-wrap">' + iconSvg('search', 15) + '<input type="text" class="popover-search" id="router-lang-search" value="' + esc(state.langSearch) + '" placeholder="' + esc(tr('lang.searchPlaceholder')) + '" autocomplete="off"></div>';
bodyHtml = buildLangRows();
} else if (state.activePopover === 'theme') {
title = tr('theme.label');
bodyHtml = '<div class="theme-grid">';
for (j = 0; j < THEME_MODES.length; j += 1) {
var tmId = THEME_MODES[j];
var swHtml = tmId === 'system'
? iconSvg('monitor', 18)
: '<span class="theme-swatch is-' + tmId + '" aria-hidden="true"><span class="theme-swatch-dot"></span></span>';
bodyHtml +=
'<button type="button" class="theme-opt' + (state.themeMode === tmId ? ' is-selected' : '') + '" data-action="pick-theme" data-theme-id="' + tmId + '">' + swHtml + '<span class="theme-opt-label">' + esc(tr('theme.' + tmId)) + '</span></button>';
}
bodyHtml += '</div>';
} else if (state.activePopover === 'circle-menu') {
title = tr('mesh.peersTitle');
for (j = 0; j < state.circles.length; j += 1) {
var ci = state.circles[j];
var cSel = ci.circle_id === state.selectedCircleId;
bodyHtml += '<button type="button" class="popover-opt' + (cSel ? ' is-selected' : '') + '" data-action="pick-circle" data-circle-id="' + esc(ci.circle_id) + '"><span class="popover-opt-title">' + esc(circleDisplayLabel(ci)) + '</span>' + (cSel ? iconSvg('check', 15) : '<span class="popover-opt-sub">' + esc(ci.subnet_cidr || '') + '</span>') + '</button>';
}
bodyHtml += bOpen('popover-opt','open-new-circle')+'><span class="popover-opt-title">' + esc(tr('circle.new')) + '</span>' + iconSvg('plus', 14) + '</button>';
} else if (state.activePopover === 'new-circle') {
title = tr('circle.new');
bodyHtml =
'<div class="modal-body"><input type="text" class="text-input" id="router-new-circle-name" value="' + esc(state.newCircleName) + '" placeholder="' + esc(tr('circle.namePh')) + '" autocomplete="off"><div class="circle-iso-strip">' + iconSvg('shield', 13) + '<span>' + esc(tr('circle.isoHint')) + '</span></div></div>';
footHtml =
'<div class="modal-foot"><div class="modal-foot-end"><button type="button" class="btn-subtle" data-action="close-popover">' + esc(tr('pair.dismiss')) + '</button><button type="button" class="btn-primary-sm" data-action="submit-new-circle"' + (!state.newCircleName.trim() ? ' disabled' : '') + '>' + esc(tr('circle.create')) + '</button></div></div>';
} else if (state.activePopover === 'vpn-group-menu') {
title = tr('circle.vpnGroup');
var curC = getActiveCircle();
var curGid = getCircleVpnGroup(curC);
for (j = 0; j < state.outboundGroups.length; j += 1) {
var og = state.outboundGroups[j];
var gSel = og.group_id === curGid;
bodyHtml += '<button type="button" class="popover-opt' + (gSel ? ' is-selected' : '') + '" data-action="pick-vpn-group" data-group-id="' + esc(og.group_id) + '"><span class="popover-opt-title">' + esc(og.name || og.group_id) + '</span>' + (gSel ? iconSvg('check', 15) : '<span class="popover-opt-sub">' + esc(tr('grp.nodesCount', { count: (og.node_ids || []).length })) + '</span>') + '</button>';
}
} else if (state.activePopover === 'group-edit' && state.groupDraft) {
isModal = true;
var gd = state.groupDraft;
title = gd.isNew ? tr('grp.new') : tr('grp.edit');
var selMap = Object.create(null);
for (j = 0; j < gd.node_ids.length; j += 1) {
if (isSafeMapKey(gd.node_ids[j])) selMap[gd.node_ids[j]] = 1;
}
var poolRows = '';
for (j = 0; j < state.nodes.length; j += 1) {
var nd = state.nodes[j];
if (nd.isInfoNode) continue;
var checked = Boolean(selMap[nd.name]);
poolRows += '<button type="button" class="pool-row' + (checked ? ' is-selected' : '') + '" data-action="toggle-draft-node" data-node="' + esc(nd.name) + '" aria-pressed="' + (checked ? 'true' : 'false') + '"><span class="mono-check"><span class="mono-box' + (checked ? ' is-checked' : '') + '">' + (checked ? iconSvg('check', 11) : '') + '</span><span>' + esc(nodeCity(nd)) + '</span></span>' + tech('pill-neutral mono', nd.name) + '</button>';
}
var canSaveGrp = gd.name.trim().length > 0 && gd.node_ids.length > 0;
bodyHtml =
'<div class="modal-body" data-role="outbound-group-modal"><label class="field-group"><span class="field-label">' + esc(tr('grp.nameLabel')) + '</span><input type="text" class="text-input" id="router-group-name" value="' + esc(gd.name) + '" placeholder="' + esc(tr('grp.namePh')) + '" autocomplete="off"></label><div class="field-group"><span class="field-label">' + esc(tr('grp.nodesLabel')) + '</span><div class="pool-box">' + poolRows + '</div>' + (gd.node_ids.length > 0 ? '<div class="vpn-status-line"><span class="status-dot is-connected" aria-hidden="true"></span><span>' + esc(tr('grp.poolHint', { count: gd.node_ids.length })) + '</span></div>' : '') + '</div><div class="field-group"><span class="field-label">' + esc(tr('grp.strategy')) + '</span>' + renderNeutralSeg('set-draft-strategy', 'data-strategy', [
{ id: 'fastest', label: tr('grp.strat.fastest') },
{ id: 'failover', label: tr('grp.strat.failover') },
{ id: 'load_balance', label: tr('grp.strat.load_balance') }
], gd.strategy) + '</div><div class="field-group"><span class="field-label">' + esc(tr('grp.outage')) + '</span>' + renderNeutralSeg('set-draft-outage', 'data-outage', [
{ id: 'strict_hold', label: tr('grp.out.strict_hold') },
{ id: 'fallback_default', label: tr('grp.out.fallback_default') }
], gd.outage_policy) + '</div></div>';
footHtml = '<div class="modal-foot">' + (!gd.isNew ? sBtn('delete-draft-group', esc(tr('subs.delete'))) : '<span></span>') + '<div class="modal-foot-end">' + sBtn('close-popover', esc(tr('pair.dismiss'))) + bOpen('btn-primary-sm', 'save-draft-group') + (canSaveGrp ? '' : ' disabled') + '>' + esc(tr('grp.save')) + '</button></div></div>';
} else if (state.activePopover === 'feedback') {
isModal = true;
title = tr('fb.title');
var hasSum = state.fbSummary.trim().length > 0;
var pv = state.fbPreview;
var pvVerified = Boolean(pv && pv.redaction_report && pv.redaction_report.verified);
var canSubFb = Boolean(state.fbConsent && hasSum && pvVerified && !state.fbBusy);
var pvCount = (pv && pv.redaction_report && typeof pv.redaction_report.total_redactions === 'number') ? pv.redaction_report.total_redactions : 0;
var pvText = pv ? (pv.json_plaintext || pv.markdown_bundle || '') : '';
bodyHtml =
'<div class="modal-body" data-role="feedback-drawer"><div class="section-hint">' + esc(tr('fb.sub')) + '</div>' + renderNeutralSeg('set-fb-kind', 'data-fb-kind', [
{ id: 'bug', label: tr('fb.kind.bug') },
{ id: 'feature', label: tr('fb.kind.feature') },
{ id: 'friction', label: tr('fb.kind.friction') }
], state.fbKind) + '<textarea class="text-area" id="router-fb-summary" placeholder="' + esc(tr('fb.summaryPh')) + '">' + esc(state.fbSummary) + '</textarea><input type="text" class="text-input" id="router-fb-contact" value="' + esc(state.fbContact) + '" placeholder="' + esc(tr('fb.contactPh')) + '" autocomplete="off"><div class="vpn-card-row">' + monoCheckBtn('toggle-fb-env', state.fbIncludeEnv, tr('fb.includeEnv')) + bOpen('btn-subtle','refresh-fb-preview') + (!hasSum || state.fbBusy ? ' disabled' : '') + '>' + esc(tr('fb.previewBtn')) + '</button></div><div class="fb-preview-card" data-role="fb-preview-card"><button type="button" class="fb-preview-head" data-action="toggle-fb-preview"><span>' + esc(tr('fb.previewTitle')) + '</span>' + (pvVerified ? '<span class="pill-success" data-role="fb-redaction-verified">' + esc(tr('fb.previewOk', { count: pvCount })) + '</span>' : iconSvg(state.fbPreviewOpen ? 'chevronDown' : 'chevronRight', 14)) + '</button>' + (state.fbPreviewOpen ? '<pre class="fb-preview-pre tech-ltr" data-role="fb-preview-text" data-tech-field="1" dir="ltr">' + esc(pvText || tr('fb.previewEmpty')) + '</pre>' : '') + '</div>' + monoCheckBtn('toggle-fb-consent', state.fbConsent, tr('fb.consent'), ' data-role="fb-consent-check"') + (state.fbError ? '<div class="amber-strip" data-role="fb-error"><span>' + esc(state.fbError) + '</span></div>' : '') + (state.fbNotice ? '<div class="vpn-status-line" data-role="fb-notice"><span class="status-dot is-connected" aria-hidden="true"></span><span>' + esc(state.fbNotice) + '</span></div>' : '') + '</div>';
footHtml = '<div class="modal-foot">' + sBtn('copy-fb-bundle', esc(tr('fb.copyBtn')), canSubFb ? '' : ' disabled') + sBtn('submit-fb', esc(tr('fb.emailBtn')), ' data-channel="mailto"' + (canSubFb ? '' : ' disabled')) + sBtn('submit-fb', esc(tr('fb.githubBtn')), ' data-channel="github-url"' + (canSubFb ? '' : ' disabled')) + '<div class="modal-foot-end">' + bOpen('btn-primary-sm', 'submit-fb') + ' data-channel="anonymous-relay"' + (canSubFb ? '' : ' disabled') + '>' + esc(tr('fb.relayBtn')) + '</button></div></div>';
}
popoverEl.innerHTML =
'<div class="popover-panel' + (isModal ? ' is-modal' : '') + '" role="dialog" aria-label="' + esc(title) + '"><div class="popover-head"><span class="popover-title">' + esc(title) + '</span><button type="button" class="util-btn" data-action="close-popover" aria-label="Close">' + iconSvg('close', 15) + '</button></div>' + searchHtml + (isModal || state.activePopover === 'new-circle' ? bodyHtml : '<div class="popover-body">' + bodyHtml + '</div>') + footHtml + '</div>';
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
state.nodes = normalizeNodes(res.nodesEnv.facts.nodes);
if (state.nodes.length === 0) {
state.selectedOutbound = 'direct';
}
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
if (res.meshStatusEnv && res.meshStatusEnv.ok && res.meshStatusEnv.facts && res.meshStatusEnv.facts.mesh) {
state.meshStatus = res.meshStatusEnv.facts.mesh;
state.exitNodeEnabled = Boolean(state.meshStatus.exit_node);
if (state.meshStatus.exit_node && typeof state.meshStatus.exit_node.allow_lan_access === 'boolean') {
state.exitNodeAllowLan = state.meshStatus.exit_node.allow_lan_access;
}
}
if (res.meshPeersEnv && res.meshPeersEnv.ok && res.meshPeersEnv.facts) {
if (Array.isArray(res.meshPeersEnv.facts.peers)) state.meshPeers = res.meshPeersEnv.facts.peers;
if (Array.isArray(res.meshPeersEnv.facts.trusted_peers)) state.trustedPeers = res.meshPeersEnv.facts.trusted_peers;
}
if (res.liquidStatusEnv && res.liquidStatusEnv.ok && res.liquidStatusEnv.facts && res.liquidStatusEnv.facts.liquid) {
state.liquidStatus = res.liquidStatusEnv.facts.liquid;
}
if (res.rulesEnv && res.rulesEnv.ok && res.rulesEnv.facts) {
if (Array.isArray(res.rulesEnv.facts.rules)) state.userRules = res.rulesEnv.facts.rules;
if (res.rulesEnv.facts.node_policies && typeof res.rulesEnv.facts.node_policies === 'object') {
state.nodePolicies = toSafeMap(res.rulesEnv.facts.node_policies);
}
if (Array.isArray(res.rulesEnv.facts.service_packs)) state.servicePacks = res.rulesEnv.facts.service_packs;
if (Array.isArray(res.rulesEnv.facts.region_groups)) state.regionGroups = res.rulesEnv.facts.region_groups;
}
if (res.subsEnv && res.subsEnv.ok && res.subsEnv.facts && Array.isArray(res.subsEnv.facts.subscriptions)) {
state.subscriptions = res.subsEnv.facts.subscriptions;
}
if (res.circlesEnv && res.circlesEnv.ok && res.circlesEnv.facts && Array.isArray(res.circlesEnv.facts.circles) && res.circlesEnv.facts.circles.length > 0) {
state.circles = res.circlesEnv.facts.circles;
if (res.circlesEnv.facts.circle_peers && typeof res.circlesEnv.facts.circle_peers === 'object') {
state.circlePeersByCircleId = toSafeMap(res.circlesEnv.facts.circle_peers);
}
}
if (res.groupsEnv && res.groupsEnv.ok && res.groupsEnv.facts && Array.isArray(res.groupsEnv.facts.groups)) {
state.outboundGroups = res.groupsEnv.facts.groups;
}
if (res.activeExitsEnv && res.activeExitsEnv.ok && res.activeExitsEnv.facts && res.activeExitsEnv.facts.active_exit_summary) {
state.activeExits = res.activeExitsEnv.facts.active_exit_summary;
}
}
renderApp();
return res;
}
function refreshCirclesAndGroups() {
var loc = activeLocale();
return Promise.all([rpc.call('circle.list', {}, loc).catch(function () { return null; }), rpc.call('group.list', {}, loc).catch(function () { return null; }), rpc.call('route.active_exits', {}, loc).catch(function () { return null; })]).then(function (r) {
if (r[0] && r[0].ok && r[0].facts && Array.isArray(r[0].facts.circles) && r[0].facts.circles.length > 0) {
state.circles = r[0].facts.circles;
if (r[0].facts.circle_peers && typeof r[0].facts.circle_peers === 'object') state.circlePeersByCircleId = toSafeMap(r[0].facts.circle_peers);
}
if (r[1] && r[1].ok && r[1].facts && Array.isArray(r[1].facts.groups)) state.outboundGroups = r[1].facts.groups;
if (r[2] && r[2].ok && r[2].facts && r[2].facts.active_exit_summary) state.activeExits = r[2].facts.active_exit_summary;
renderApp(); renderPopover();
return { circlesEnv: r[0], groupsEnv: r[1], exitsEnv: r[2] };
});
}
function hCall(m, ex) { return rpc.call(m, Object.assign({ actor_kind: 'human', actor_id: 'router-ui', trust: 'trusted_user' }, ex || {}), activeLocale()); }
function createCircle(dn, eid) {
var n = String(dn || '').trim();
if (!n) return Promise.resolve(null);
var cid = eid || makeSlug(n, 'circle', state.circles.map(function (c) { return c.circle_id; }));
return hCall('circle.create', { circle_id: cid, display_name: n }).then(function (env) {
state.lastEnvelope = env;
if (env.ok) { state.selectedCircleId = (env.facts && env.facts.circle && env.facts.circle.circle_id) ? env.facts.circle.circle_id : cid; state.newCircleName = ''; state.activePopover = null; return refreshCirclesAndGroups().then(function () { return env; }); }
renderPopover(); return env;
});
}
function setCircleVpnShare(cid, mode, tgid) {
var m = String(mode || 'disabled'), req = { circle_id: String(cid || state.selectedCircleId || 'personal'), mode: m };
var gid = tgid !== undefined ? String(tgid || '').trim() : (state.outboundGroups[0] ? state.outboundGroups[0].group_id : '');
if (m !== 'disabled') {
if (!gid || !state.outboundGroups.some(function (g) { return g.group_id === gid; })) {
var err = { ok: false, code: 'INVALID_ARGUMENT', step_id: 'circle.set_vpn_share', facts: { field: 'target_group_id' }, message: 'Invalid target_group_id' };
state.lastEnvelope = err; renderApp(); return Promise.resolve(err);
}
req.target_group_id = gid;
}
return hCall('circle.set_vpn_share', req).then(function (env) { state.lastEnvelope = env; return refreshCirclesAndGroups().then(function () { return env; }); });
}
function saveOutboundGroup(spec) {
if (!spec) return Promise.resolve(null);
var n = String(spec.name || '').trim(), nodes = Array.isArray(spec.node_ids) ? spec.node_ids.filter(Boolean) : [];
if (!n || nodes.length === 0) return Promise.resolve(null);
var gid = spec.group_id || makeSlug(n, 'grp', state.outboundGroups.map(function (g) { return g.group_id; }));
return hCall('group.upsert', { group_id: gid, name: n, enabled: spec.enabled !== false, node_ids: nodes, strategy: spec.strategy || 'fastest', outage_policy: spec.outage_policy || 'strict_hold', bindings: Array.isArray(spec.bindings) ? spec.bindings : [] }).then(function (env) {
state.lastEnvelope = env;
if (env.ok) { state.groupDraft = null; state.activePopover = null; return refreshCirclesAndGroups().then(function () { return env; }); }
renderPopover(); return env;
});
}
function toggleOutboundGroup(gid, en) {
return hCall('group.toggle', { group_id: String(gid || ''), enabled: Boolean(en) }).then(function (env) { state.lastEnvelope = env; return refreshCirclesAndGroups().then(function () { return env; }); });
}
function deleteOutboundGroup(groupId) {
var gid = String(groupId || '');
return hCall('group.delete', { group_id: gid }).then(function (env) {
state.lastEnvelope = env;
if (env.ok) {
var ci;
for (ci = 0; ci < state.circles.length; ci += 1) {
var pol = state.circles[ci].vpn_share_policy;
if (pol && pol.target_group_id === gid) state.circles[ci].vpn_share_policy = { mode: 'disabled', target_group_id: null };
}
state.groupDraft = null; state.activePopover = null; return refreshCirclesAndGroups().then(function () { return env; });
}
renderPopover(); return env;
});
}
function loadFeedbackPreview(opts) {
var o = opts || {}, s = String(o.summary !== undefined ? o.summary : state.fbSummary).trim();
if (!s) return Promise.resolve(null);
state.fbSummary = s;
if (o.kind) state.fbKind = o.kind;
if (o.contact !== undefined) state.fbContact = String(o.contact);
if (o.includeEnv !== undefined) state.fbIncludeEnv = Boolean(o.includeEnv);
state.fbBusy = true; state.fbError = ''; renderPopover();
var req = { kind: state.fbKind, summary: s, include_env: state.fbIncludeEnv };
if (state.fbContact.trim()) req.contact_optional = state.fbContact.trim();
return hCall('feedback.preview', req).then(function (env) {
state.fbBusy = false; state.lastEnvelope = env;
if (env.ok && env.facts && env.facts.preview) { state.fbPreview = env.facts.preview; state.fbPreviewOpen = true; }
else { state.fbError = env.diagnostic || I18n.renderEnvelopeMessage(env, state.localePref) || env.code; }
renderPopover(); return env;
});
}
function submitFeedback(ch, expC) {
var consented = expC !== undefined ? Boolean(expC) : Boolean(state.fbConsent), s = state.fbSummary.trim();
if (!s) return Promise.resolve(null);
state.fbBusy = true; state.fbError = ''; state.fbNotice = ''; renderPopover();
var req = { channel: String(ch || 'anonymous-relay'), user_consented: consented, from_pending_crash: false, kind: state.fbKind, summary: s, include_env: state.fbIncludeEnv };
if (state.fbContact.trim()) req.contact_optional = state.fbContact.trim();
return hCall('feedback.submit', req).then(function (env) {
state.fbBusy = false; state.lastEnvelope = env;
if (env.ok && env.facts) {
state.fbNotice = tr('fb.sentOk', { id: env.facts.feedback_id || 'ok' });
var u = ch === 'github-url' ? (env.facts.github && env.facts.github.issue_url) : (ch === 'mailto' ? (env.facts.mailto && env.facts.mailto.mailto_url) : '');
if (isSafeFeedbackOpenUrl(ch, u) && root.open) { try { root.open(u, '_blank', 'noopener,noreferrer'); } catch (e) {} }
} else { state.fbError = env.diagnostic || I18n.renderEnvelopeMessage(env, state.localePref) || env.code; }
renderPopover(); return env;
});
}
function copyFeedbackBundle() {
var pvOk = Boolean(state.fbPreview && state.fbPreview.redaction_report && state.fbPreview.redaction_report.verified);
if (!state.fbConsent || !state.fbSummary.trim() || !pvOk) return Promise.resolve(null);
var txt = (state.fbPreview.markdown_bundle || state.fbPreview.json_plaintext) || '';
if (txt && root.navigator && root.navigator.clipboard && root.navigator.clipboard.writeText) root.navigator.clipboard.writeText(txt).catch(function () {});
return submitFeedback('local-bundle', true).then(function (env) { if (env && env.ok) { state.fbNotice = tr('fb.copiedOk'); renderPopover(); } return env; });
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
function runHeal(target, extraOpts) {
var tgt = target || state.healTarget || 'api.anthropic.com:443';
state.healTarget = tgt;
var reqParams = Object.assign({
target: tgt,
timeout_ms: 1500,
actor_kind: 'human',
actor_id: 'router-ui',
reason: 'router ui self-heal'
}, extraOpts || {});
return rpc.call('heal.run', reqParams, activeLocale()).then(function (env) {
state.healEnvelope = env;
state.lastEnvelope = env;
if (env.ok && env.facts && env.facts.report) {
state.healReport = env.facts.report;
}
renderApp();
return env;
});
}
function runNetworkRecover(reason) {
var r = String(reason || 'manual').trim() || 'manual';
return rpc.call('network.recover', {
reason: r,
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = redactEnvelopeForState(env);
if (env.ok && env.facts) {
if (typeof env.facts.state_version === 'number') {
state.stateVersion = env.facts.state_version;
}
state.recoverReport = env.facts;
}
renderApp();
return env;
});
}
function refreshRules() {
return rpc.call('rules.list', {}, activeLocale()).then(function (env) {
state.lastEnvelope = redactEnvelopeForState(env);
if (env.ok && env.facts) {
if (Array.isArray(env.facts.rules)) state.userRules = env.facts.rules;
if (env.facts.node_policies && typeof env.facts.node_policies === 'object') {
state.nodePolicies = toSafeMap(env.facts.node_policies);
}
if (Array.isArray(env.facts.service_packs)) state.servicePacks = env.facts.service_packs;
if (Array.isArray(env.facts.region_groups)) state.regionGroups = env.facts.region_groups;
}
renderApp();
return env;
});
}
function setRule(condition, outbound, opts) {
var o = opts || {};
var req = {
action: 'upsert',
condition: condition,
outbound: String(outbound || 'direct'),
enabled: o.enabled !== undefined ? Boolean(o.enabled) : true,
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user',
reason: o.reason || 'router ui rule upsert'
};
if (o.id) req.id = String(o.id);
if (o.note) req.note = String(o.note);
return rpc.call('rules.set', req, activeLocale()).then(function (env) {
state.lastEnvelope = redactEnvelopeForState(env);
if (env.ok && env.facts) {
if (Array.isArray(env.facts.rules)) state.userRules = env.facts.rules;
if (env.facts.node_policies && typeof env.facts.node_policies === 'object') {
state.nodePolicies = toSafeMap(env.facts.node_policies);
}
}
renderApp();
return env;
});
}
function setNodePolicy(nodeName, policy) {
return rpc.call('rules.set', {
action: 'set_node_policy',
node_name: String(nodeName || ''),
node_policy: policy || {},
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user',
reason: 'router ui node policy update'
}, activeLocale()).then(function (env) {
state.lastEnvelope = redactEnvelopeForState(env);
if (env.ok && env.facts) {
if (Array.isArray(env.facts.rules)) state.userRules = env.facts.rules;
if (env.facts.node_policies && typeof env.facts.node_policies === 'object') {
state.nodePolicies = toSafeMap(env.facts.node_policies);
}
}
renderApp();
return env;
});
}
function runRuleTest(target, appName, opts) {
var tgt = String(target || state.ruleTestInput || '').trim();
if (!tgt) return Promise.resolve(null);
state.ruleTestInput = tgt;
var req = { target: tgt };
if (appName) req.app = appName;
if (opts && typeof opts === 'object') {
if (typeof opts.port === 'number') req.port = opts.port;
if (opts.path) req.path = String(opts.path);
if (opts.node_name) req.node_name = String(opts.node_name);
}
return rpc.call('rules.test', req, activeLocale()).then(function (env) {
state.lastEnvelope = redactEnvelopeForState(env);
if (env.ok && env.facts) {
state.ruleTestResult = env.facts;
}
renderApp();
return env;
});
}
function refreshMesh() {
var loc = activeLocale();
return Promise.all([
rpc.call('mesh.status', {}, loc),
rpc.call('mesh.peers', {}, loc),
rpc.call('liquid.status', {}, loc).catch(function () { return null; }),
rpc.call('pair.pending', { actor_kind: 'human', actor_id: 'router-ui', trust: 'trusted_user' }, loc).catch(function () { return null; }),
rpc.call('firewall.diagnose', { os: 'linux' }, loc).catch(function () { return null; })
]).then(function (res) {
if (res[0] && res[0].ok && res[0].facts && res[0].facts.mesh) {
state.meshStatus = res[0].facts.mesh;
state.exitNodeEnabled = Boolean(state.meshStatus.exit_node);
}
if (res[1] && res[1].ok && res[1].facts) {
if (Array.isArray(res[1].facts.peers)) state.meshPeers = res[1].facts.peers;
if (Array.isArray(res[1].facts.trusted_peers)) state.trustedPeers = res[1].facts.trusted_peers;
}
if (res[2] && res[2].ok && res[2].facts && res[2].facts.liquid) {
state.liquidStatus = res[2].facts.liquid;
}
if (res[3] && res[3].ok && res[3].facts && Array.isArray(res[3].facts.pending)) {
state.pendingPairs = res[3].facts.pending;
}
if (res[4] && res[4].ok && res[4].facts && res[4].facts.firewall) {
state.firewallDiag = res[4].facts.firewall;
}
renderApp();
return { statusEnv: res[0], peersEnv: res[1], liquidEnv: res[2], pendingEnv: res[3], firewallEnv: res[4] };
});
}
function runLiquidRoute(target, qosClass) {
var tgt = String(target || state.liquidTarget || 'github.com').trim();
if (!tgt) tgt = 'github.com';
var qos = qosClass || state.liquidQos || 'ControlTunnel';
state.liquidTarget = tgt;
state.liquidQos = qos;
return rpc.call('liquid.route', { target: tgt, qos_class: qos }, activeLocale()).then(function (env) {
state.lastEnvelope = env;
if (env.ok && env.facts && env.facts.decision) {
state.liquidDecision = env.facts.decision;
}
renderApp();
return env;
});
}
function setShareEgress(policy) {
return rpc.call('liquid.policy', {
share_egress: policy,
actor_kind: 'human',
actor_id: 'router-ui',
client_plane: 'user',
trust: 'trusted_user',
reason: 'router ui share_egress switch'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
if (env.ok && env.facts && env.facts.liquid) {
state.liquidStatus = env.facts.liquid;
}
renderApp();
return env;
});
}
function redactEnvelopeForState(env) {
if (!env || typeof env !== 'object') return env;
if (!env.facts || typeof env.facts !== 'object') return env;
var secretKeys = ['uri', 'pair_link', 'qr_payload', 'credential'];
var hasSecret = false;
var k;
for (k = 0; k < secretKeys.length; k += 1) {
if (Object.prototype.hasOwnProperty.call(env.facts, secretKeys[k])) hasSecret = true;
}
if (!hasSecret) return env;
var cleanFacts = Object.assign({}, env.facts);
for (k = 0; k < secretKeys.length; k += 1) {
delete cleanFacts[secretKeys[k]];
}
return Object.assign({}, env, { facts: cleanFacts });
}
function applyPairCredentialEnv(env, fallbackRelay, fallbackTtl) {
var safeEnv = redactEnvelopeForState(env);
state.lastEnvelope = safeEnv;
var cred = (env.facts && env.facts.credential && typeof env.facts.credential === 'object') ? env.facts.credential : env.facts;
if (env.ok && cred && (cred.pair_link || cred.uri)) {
ephemeralPairUri = String(cred.pair_link || cred.uri);
ephemeralPairQrSvg = QrMod.renderQrSvg(String(cred.qr_payload || ephemeralPairUri), 128);
state.pairMeta = {
relay_url: cred.relay_url || fallbackRelay || '',
token_fingerprint_sha256: cred.token_fingerprint_sha256 || '',
routing_tag: cred.routing_tag || '',
short_code: cred.short_code || '',
pair_epoch: cred.pair_epoch || 1,
never_expires: Boolean(cred.never_expires || !cred.ttl_secs),
expires_at: cred.expires_at || 0,
ttl_secs: cred.ttl_secs !== undefined ? cred.ttl_secs : (fallbackTtl || 0),
auth_domain_separated: Boolean(cred.auth_domain_separated !== false)
};
state.pairError = '';
state.copiedKey = '';
} else {
ephemeralPairUri = '';
ephemeralPairQrSvg = '';
state.pairMeta = null;
state.pairError = I18n.renderEnvelopeMessage(safeEnv, state.localePref) || safeEnv.code;
}
renderApp();
return safeEnv;
}
function createPairCode(relayUrl, ttlSecs) {
var req = {
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user',
reason: 'router ui permanent pair'
};
if (relayUrl) req.relay_url = relayUrl;
if (typeof ttlSecs === 'number' && ttlSecs > 0) req.ttl_secs = ttlSecs;
return rpc.call('pair.create', req, activeLocale()).then(function (env) {
return applyPairCredentialEnv(env, relayUrl || '', ttlSecs || 0);
});
}
function regeneratePairCode(relayUrl) {
var req = { actor_kind: 'human', actor_id: 'router-ui', trust: 'trusted_user' };
if (relayUrl) req.relay_url = relayUrl;
return rpc.call('pair.regenerate', req, activeLocale()).then(function (env) {
return applyPairCredentialEnv(env, relayUrl || '', 0);
});
}
function approvePairRequest(requestId, isOwnDevice) {
return rpc.call('pair.approve', {
request_id: String(requestId || ''),
is_own_device: Boolean(isOwnDevice),
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
return refreshMesh().then(function () { return env; });
});
}
function rejectPairRequest(requestId) {
return rpc.call('pair.reject', {
request_id: String(requestId || ''),
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
return refreshMesh().then(function () { return env; });
});
}
function disconnectPeer(peerId) {
return rpc.call('mesh.disconnect', {
peer_id: String(peerId || ''),
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
return refreshMesh().then(function () { return env; });
});
}
function reconnectPeer(peerId) {
return rpc.call('mesh.reconnect', {
peer_id: String(peerId || ''),
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
return refreshMesh().then(function () { return env; });
});
}
function forgetPeer(peerId) {
return rpc.call('mesh.forget', {
peer_id: String(peerId || ''),
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
return refreshMesh().then(function () { return env; });
});
}
function diagnoseFirewall(osName) {
return rpc.call('firewall.diagnose', { os: osName || 'linux' }, activeLocale()).then(function (env) {
state.lastEnvelope = env;
if (env.ok && env.facts && env.facts.firewall) {
state.firewallDiag = env.facts.firewall;
}
renderApp();
return env;
});
}
function recheckFirewall(osName) {
return rpc.call('firewall.recheck', { os: osName || 'linux' }, activeLocale()).then(function (env) {
state.lastEnvelope = env;
if (env.ok && env.facts && env.facts.firewall) {
state.firewallDiag = env.facts.firewall;
}
renderApp();
return env;
});
}
function dismissPairCode() {
ephemeralPairUri = '';
ephemeralPairQrSvg = '';
state.pairMeta = null;
state.pairError = '';
state.lastEnvelope = redactEnvelopeForState(state.lastEnvelope);
if (state.copiedKey === 'ephemeral-pair') state.copiedKey = '';
renderApp();
}
function exposeMeshPort(portVal, peersList, labelVal, allowHighRisk) {
var portNum = parseInt(portVal, 10);
var peersArr = Array.isArray(peersList)
? peersList
: String(peersList || '').split(',').map(function (s) { return s.trim(); }).filter(function (s) { return s.length > 0; });
return rpc.call('mesh.expose', {
port: portNum,
allowed_peers: peersArr,
label: labelVal || 'mesh-service',
allow_high_risk: Boolean(allowHighRisk),
actor_kind: 'human',
actor_id: 'router-ui',
reason: 'router ui port expose'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
state.exposeError = !env.ok;
state.exposeNotice = I18n.renderEnvelopeMessage(env, state.localePref) || (env.diagnostic || env.code);
if (env.ok) {
state.exposePort = '';
state.exposeLabel = '';
state.exposePeers = '';
state.exposeAllowHighRisk = false;
return refreshMesh().then(function () { return env; });
}
renderApp();
return env;
});
}
function importNodes(payload) {
var raw = String(payload || '').trim();
state.importText = raw;
if (!raw) return Promise.resolve(null);
if (isSubscriptionUrl(raw)) {
return rpc.call('sub.fetch', {
url: raw,
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
state.importReport = null;
state.importNotice = I18n.renderEnvelopeMessage(env, state.localePref);
if (env.ok) {
state.importText = '';
}
return sync(true).then(function () { return env; });
});
}
return rpc.call('nodes.import', {
payload: raw,
actor_kind: 'human',
actor_id: 'router-ui',
reason: 'router ui import'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
state.importNotice = I18n.renderEnvelopeMessage(env, state.localePref);
if (env.ok && env.facts) {
state.importText = '';
state.importReport = {
format: env.facts.format || 'auto',
imported: env.facts.imported || 0,
rules_imported: env.facts.rules_imported || 0,
proxy_groups_imported: env.facts.proxy_groups_imported || 0,
legacy_warnings: Array.isArray(env.facts.legacy_warnings) ? env.facts.legacy_warnings : [],
diagnostic: env.diagnostic || null
};
}
return sync(true).then(function () { return env; });
});
}
function refreshSubscription(group) {
return rpc.call('sub.refresh', {
group: String(group || ''),
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
state.importNotice = I18n.renderEnvelopeMessage(env, state.localePref);
return sync(true).then(function () { return env; });
});
}
function removeSubscription(group, removeNodes) {
return rpc.call('sub.remove', {
group: String(group === undefined || group === null ? '' : group),
remove_nodes: removeNodes !== false,
actor_kind: 'human',
actor_id: 'router-ui',
trust: 'trusted_user'
}, activeLocale()).then(function (env) {
state.lastEnvelope = env;
state.importNotice = I18n.renderEnvelopeMessage(env, state.localePref);
return sync(true).then(function () { return env; });
});
}
function handleImportFile(file) {
if (!file) return;
var MAX_IMPORT_BYTES = 16 * 1024 * 1024;
var MAX_IMAGE_DIM = 4096;
if (typeof file.size === 'number' && file.size > MAX_IMPORT_BYTES) {
state.importNotice = tr('nodes.fileTooLarge');
renderApp();
return;
}
if (file.type && file.type.indexOf('image/') === 0) {
if (typeof root.BarcodeDetector === 'function' && typeof root.createImageBitmap === 'function') {
var detector = new root.BarcodeDetector({ formats: ['qr_code'] });
var bmpRef = null;
var closeBmp = function () {
if (bmpRef && typeof bmpRef.close === 'function') {
try { bmpRef.close(); } catch (e) {}
}
bmpRef = null;
};
root.createImageBitmap(file).then(function (bmp) {
bmpRef = bmp;
if ((bmp.width && bmp.width > MAX_IMAGE_DIM) || (bmp.height && bmp.height > MAX_IMAGE_DIM)) {
closeBmp();
state.importNotice = tr('nodes.fileTooLarge');
renderApp();
return null;
}
return detector.detect(bmp);
}).then(function (codes) {
closeBmp();
if (codes === null) return;
if (codes && codes.length > 0 && codes[0].rawValue) {
state.importText = String(codes[0].rawValue).trim();
state.importNotice = '';
} else {
state.importNotice = tr('nodes.qrNotFound');
}
renderApp();
}).catch(function () {
closeBmp();
state.importNotice = tr('nodes.qrNotFound');
renderApp();
});
} else {
state.importNotice = tr('nodes.qrUnsupported');
renderApp();
}
return;
}
var reader = new FileReader();
reader.onload = function () {
state.importText = String(reader.result || '').trim();
renderApp();
};
reader.readAsText(file);
}
function bindEvents() {
if (mqDark) {
var onMq = function () { if (state.themeMode === 'system') applyThemeAtomic(); };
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
appEl.addEventListener('click', function (ev) {
var btn = ev.target && ev.target.closest ? ev.target.closest('[data-action]') : null;
if (!btn) return;
var act = btn.getAttribute('data-action');
if (act === 'play-brand-motion') {
triggerBrandMotion(btn);
return;
}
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
var ni;
for (ni = 0; ni < state.nodes.length; ni += 1) {
if (state.nodes[ni].name === out && state.nodes[ni].isInfoNode) {
return;
}
}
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
var ta = $id('router-import-input');
importNodes(ta ? ta.value : state.importText);
return;
}
if (act === 'pick-import-file') {
var fInp = $id('router-import-file');
if (fInp) fInp.click();
return;
}
if (act === 'refresh-sub') {
refreshSubscription(btn.getAttribute('data-group') || '');
return;
}
if (act === 'remove-sub') {
removeSubscription(btn.getAttribute('data-group') || '', true);
return;
}
if (act === 'clear-manual-nodes') {
removeSubscription('', true);
return;
}
if (act === 'quick-heal') {
state.tab = 'route';
renderApp();
runHeal(state.healTarget);
return;
}
if (act === 'run-heal') {
var hInp = $id('router-heal-target');
runHeal(hInp ? hInp.value : state.healTarget);
return;
}
if (act === 'hot-recover') {
runNetworkRecover('manual');
return;
}
if (act === 'run-rule-test') {
var rInp = $id('router-rule-test-input');
runRuleTest(rInp ? rInp.value : state.ruleTestInput);
return;
}
if (act === 'toggle-subnet') {
state.subnetRouterEnabled = !state.subnetRouterEnabled;
renderApp();
return;
}
if (act === 'toggle-exit-node') {
state.exitNodeEnabled = !state.exitNodeEnabled;
if (!state.exitNodeEnabled) {
state.meshStatus = Object.assign({}, state.meshStatus, { exit_node: null });
} else if (!state.meshStatus.exit_node && state.meshPeers.length > 0) {
var p0 = state.meshPeers[0];
var p0Id = (p0.identity && p0.identity.node_id) ? p0.identity.node_id : 'flx://peer/exit';
state.meshStatus = Object.assign({}, state.meshStatus, {
exit_node: {
peer_id: p0Id,
allow_lan_access: state.exitNodeAllowLan,
state: 'pending_verify'
}
});
}
renderApp();
return;
}
if (act === 'expose-port') {
var pEl = $id('router-mesh-port');
var lEl = $id('router-mesh-label');
var prEl = $id('router-mesh-peers');
var hrEl = $id('router-mesh-high-risk');
exposeMeshPort(
pEl ? pEl.value : state.exposePort,
prEl ? prEl.value : state.exposePeers,
lEl ? lEl.value : state.exposeLabel,
hrEl ? hrEl.checked : state.exposeAllowHighRisk
);
return;
}
if (act === 'set-share-egress') {
setShareEgress(btn.getAttribute('data-share') || 'auto');
return;
}
if (act === 'set-liquid-qos') {
state.liquidQos = btn.getAttribute('data-qos') || 'ControlTunnel';
renderApp();
return;
}
if (act === 'run-liquid-route') {
var lqInp = $id('router-liquid-target');
runLiquidRoute(lqInp ? lqInp.value : state.liquidTarget, state.liquidQos);
return;
}
if (act === 'create-pair') {
createPairCode();
return;
}
if (act === 'regenerate-pair') {
regeneratePairCode();
return;
}
if (act === 'pair-approve') {
approvePairRequest(btn.getAttribute('data-req-id') || '', false);
return;
}
if (act === 'pair-reject') {
rejectPairRequest(btn.getAttribute('data-req-id') || '');
return;
}
if (act === 'mesh-disconnect') {
disconnectPeer(btn.getAttribute('data-peer-id') || '');
return;
}
if (act === 'mesh-reconnect') {
reconnectPeer(btn.getAttribute('data-peer-id') || '');
return;
}
if (act === 'mesh-forget') {
forgetPeer(btn.getAttribute('data-peer-id') || '');
return;
}
if (act === 'firewall-recheck') {
recheckFirewall('linux');
return;
}
if (act === 'copy-ephemeral-pair') {
if (ephemeralPairUri && root.navigator && root.navigator.clipboard && root.navigator.clipboard.writeText) {
root.navigator.clipboard.writeText(ephemeralPairUri).catch(function () {});
}
state.copiedKey = 'ephemeral-pair';
renderApp();
return;
}
if (act === 'dismiss-pair') {
dismissPairCode();
return;
}
if (act === 'run-diag') {
var inp = $id('router-diag-url');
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
var sInp = $id('router-lang-search');
if (sInp) sInp.focus();
return;
}
if (act === 'open-theme') {
state.activePopover = 'theme';
renderPopover();
return;
}
if (act === 'open-circle-menu') {
state.activePopover = 'circle-menu';
renderPopover();
return;
}
if (act === 'open-new-circle') {
state.newCircleName = '';
state.activePopover = 'new-circle';
renderPopover();
var ncInp = $id('router-new-circle-name');
if (ncInp) ncInp.focus();
return;
}
if (act === 'toggle-circle-vpn') {
var curC = getActiveCircle();
if (!curC) return;
var curM = getCircleVpnMode(curC);
setCircleVpnShare(curC.circle_id, curM === 'disabled' ? 'exit_only' : 'disabled', getCircleVpnGroup(curC));
return;
}
if (act === 'set-circle-vpn-mode') {
var c2 = getActiveCircle();
if (!c2) return;
setCircleVpnShare(c2.circle_id, btn.getAttribute('data-vpn-mode') || 'exit_only', getCircleVpnGroup(c2));
return;
}
if (act === 'open-vpn-group-menu') {
state.activePopover = 'vpn-group-menu';
renderPopover();
return;
}
if (act === 'open-group-new') {
state.groupDraft = { isNew: true, group_id: '', name: '', node_ids: [], strategy: 'fastest', outage_policy: 'strict_hold', bindings: [], enabled: true };
state.activePopover = 'group-edit';
renderPopover();
return;
}
if (act === 'open-group-edit') {
var egId = btn.getAttribute('data-group-id');
var gi;
for (gi = 0; gi < state.outboundGroups.length; gi += 1) {
if (state.outboundGroups[gi].group_id === egId) {
var g = state.outboundGroups[gi];
state.groupDraft = {
isNew: false, group_id: g.group_id, name: g.name || g.group_id,
node_ids: (g.node_ids || []).slice(), strategy: g.strategy || 'fastest',
outage_policy: g.outage_policy || 'strict_hold', bindings: (g.bindings || []).slice(),
enabled: g.enabled !== false
};
state.activePopover = 'group-edit';
renderPopover();
break;
}
}
return;
}
if (act === 'toggle-group') {
var tgId = btn.getAttribute('data-group-id');
var ti;
for (ti = 0; ti < state.outboundGroups.length; ti += 1) {
if (state.outboundGroups[ti].group_id === tgId) {
toggleOutboundGroup(tgId, !state.outboundGroups[ti].enabled);
break;
}
}
return;
}
if (act === 'open-feedback') {
state.fbError = '';
state.fbNotice = '';
state.fbConsent = false;
state.activePopover = 'feedback';
renderPopover();
}
});
appEl.addEventListener('input', function (ev) {
var t = ev.target;
if (!t) return;
if (t.id === 'router-node-filter') {
state.nodeFilter = t.value;
var list = appEl.querySelector('.hairline-list');
if (list) list.innerHTML = buildNodeRows();
return;
}
if (t.id === 'router-diag-url') {
state.diagInput = t.value;
} else if (t.id === 'router-heal-target') {
state.healTarget = t.value;
} else if (t.id === 'router-rule-test-input') {
state.ruleTestInput = t.value;
} else if (t.id === 'router-import-input') {
state.importText = t.value;
} else if (t.id === 'router-mesh-port') {
var prevHr = Boolean(HIGH_RISK_PORTS[parseInt(state.exposePort, 10)]);
state.exposePort = t.value;
var nextHr = Boolean(HIGH_RISK_PORTS[parseInt(state.exposePort, 10)]);
if (!nextHr) state.exposeAllowHighRisk = false;
if (prevHr !== nextHr) {
renderApp();
var reEl = $id('router-mesh-port');
if (reEl) reEl.focus();
}
} else if (t.id === 'router-mesh-label') {
state.exposeLabel = t.value;
} else if (t.id === 'router-mesh-peers') {
state.exposePeers = t.value;
} else if (t.id === 'router-liquid-target') {
state.liquidTarget = t.value;
}
});
appEl.addEventListener('keydown', function (e) {
if (e.isComposing || e.keyCode === 229) return;
var t = e.target;
if (!t) return;
if (e.key === 'Enter') {
if (t.id === 'router-diag-url') {
e.preventDefault();
runDiagnose();
} else if (t.id === 'router-heal-target') {
e.preventDefault();
runHeal();
} else if (t.id === 'router-rule-test-input') {
e.preventDefault();
runRuleTest();
} else if (t.id === 'router-liquid-target') {
e.preventDefault();
runLiquidRoute();
}
} else if (e.key === 'Escape' && t.id === 'router-node-filter' && state.nodeFilter) {
e.preventDefault();
e.stopPropagation();
state.nodeFilter = '';
t.value = '';
var list = appEl.querySelector('.hairline-list');
if (list) list.innerHTML = buildNodeRows();
}
});
appEl.addEventListener('change', function (ev) {
if (ev.target && ev.target.id === 'router-mesh-high-risk') {
state.exposeAllowHighRisk = Boolean(ev.target.checked);
} else if (ev.target && ev.target.id === 'router-import-file' && ev.target.files && ev.target.files[0]) {
handleImportFile(ev.target.files[0]);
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
} else if (act === 'pick-circle') {
state.selectedCircleId = btn.getAttribute('data-circle-id') || 'personal';
state.activePopover = null;
renderApp();
renderPopover();
} else if (act === 'open-new-circle') {
state.newCircleName = '';
state.activePopover = 'new-circle';
renderPopover();
} else if (act === 'submit-new-circle') {
var ncEl = $id('router-new-circle-name');
createCircle(ncEl ? ncEl.value : state.newCircleName);
} else if (act === 'pick-vpn-group') {
var ac = getActiveCircle();
if (ac) setCircleVpnShare(ac.circle_id, getCircleVpnMode(ac) === 'disabled' ? 'exit_only' : getCircleVpnMode(ac), btn.getAttribute('data-group-id'));
state.activePopover = null;
renderPopover();
} else if (act === 'toggle-draft-node' && state.groupDraft) {
var dn = btn.getAttribute('data-node');
var idx = state.groupDraft.node_ids.indexOf(dn);
var nextList = state.groupDraft.node_ids.slice();
if (idx >= 0) nextList.splice(idx, 1);
else if (dn) nextList.push(dn);
state.groupDraft = Object.assign({}, state.groupDraft, { node_ids: nextList });
renderPopover();
} else if (act === 'set-draft-strategy' && state.groupDraft) {
state.groupDraft = Object.assign({}, state.groupDraft, { strategy: btn.getAttribute('data-strategy') || 'fastest' });
renderPopover();
} else if (act === 'set-draft-outage' && state.groupDraft) {
state.groupDraft = Object.assign({}, state.groupDraft, { outage_policy: btn.getAttribute('data-outage') || 'strict_hold' });
renderPopover();
} else if (act === 'save-draft-group' && state.groupDraft) {
var gnEl = $id('router-group-name');
if (gnEl) state.groupDraft.name = gnEl.value;
saveOutboundGroup(state.groupDraft);
} else if (act === 'delete-draft-group' && state.groupDraft && !state.groupDraft.isNew) {
deleteOutboundGroup(state.groupDraft.group_id);
} else if (act === 'set-fb-kind') {
state.fbKind = btn.getAttribute('data-fb-kind') || 'bug'; resetFbPv(); renderPopover();
} else if (act === 'toggle-fb-env') {
state.fbIncludeEnv = !state.fbIncludeEnv; resetFbPv(); renderPopover();
} else if (act === 'refresh-fb-preview') {
var fSumEl = $id('router-fb-summary');
var fConEl = $id('router-fb-contact');
if (fSumEl) state.fbSummary = fSumEl.value;
if (fConEl) state.fbContact = fConEl.value;
loadFeedbackPreview();
} else if (act === 'toggle-fb-preview') {
state.fbPreviewOpen = !state.fbPreviewOpen;
renderPopover();
} else if (act === 'toggle-fb-consent') {
state.fbConsent = !state.fbConsent;
renderPopover();
} else if (act === 'copy-fb-bundle') {
copyFeedbackBundle();
} else if (act === 'submit-fb') {
submitFeedback(btn.getAttribute('data-channel') || 'anonymous-relay');
}
});
popoverEl.addEventListener('input', function (ev) {
var tgt = ev.target;
if (!tgt) return;
if (tgt.id === 'router-lang-search') {
state.langSearch = tgt.value;
var body = popoverEl.querySelector('.popover-body');
if (body) body.innerHTML = buildLangRows();
} else if (tgt.id === 'router-new-circle-name') {
state.newCircleName = tgt.value;
var cBtn = popoverEl.querySelector('[data-action="submit-new-circle"]');
if (cBtn) cBtn.disabled = !state.newCircleName.trim();
} else if (tgt.id === 'router-group-name' && state.groupDraft) {
state.groupDraft.name = tgt.value;
var sBtn = popoverEl.querySelector('[data-action="save-draft-group"]');
if (sBtn) sBtn.disabled = !(state.groupDraft.name.trim().length > 0 && state.groupDraft.node_ids.length > 0);
} else if (tgt.id === 'router-fb-summary') {
state.fbSummary = tgt.value; resetFbPv(1);
} else if (tgt.id === 'router-fb-contact') {
state.fbContact = tgt.value; resetFbPv(1);
}
});
popoverEl.addEventListener('keydown', function (e) {
if (e.isComposing || e.keyCode === 229) return;
if (e.key === 'Escape') {
e.preventDefault();
e.stopPropagation();
state.activePopover = null;
renderPopover();
return;
}
if (e.key === 'Enter' && e.target && e.target.id === 'router-lang-search') {
var firstOpt = popoverEl.querySelector('.popover-opt[data-opt-id]');
if (firstOpt) {
e.preventDefault();
setLocalePref(firstOpt.getAttribute('data-opt-id'));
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
state.lastEnvelope = redactEnvelopeForState(RpcMod.parseEnvelope(env));
renderApp();
},
runDiagnose: runDiagnose,
runHeal: runHeal,
runNetworkRecover: runNetworkRecover,
refreshRules: refreshRules,
setRule: setRule,
setNodePolicy: setNodePolicy,
runRuleTest: runRuleTest,
refreshMesh: refreshMesh,
runLiquidRoute: runLiquidRoute,
setShareEgress: setShareEgress,
createPairCode: createPairCode,
regeneratePairCode: regeneratePairCode,
approvePairRequest: approvePairRequest,
rejectPairRequest: rejectPairRequest,
disconnectPeer: disconnectPeer,
reconnectPeer: reconnectPeer,
forgetPeer: forgetPeer,
diagnoseFirewall: diagnoseFirewall,
recheckFirewall: recheckFirewall,
dismissPairCode: dismissPairCode,
exposeMeshPort: exposeMeshPort,
importNodes: importNodes,
handleImportFile: handleImportFile,
refreshSubscription: refreshSubscription,
removeSubscription: removeSubscription,
refreshCirclesAndGroups: refreshCirclesAndGroups,
createCircle: createCircle,
selectCircle: function (circleId) {
state.selectedCircleId = String(circleId || 'personal');
renderApp();
renderPopover();
},
setCircleVpnShare: setCircleVpnShare,
setCirclesFixture: function (circles, peersByCircle, selectedId) {
if (Array.isArray(circles)) state.circles = circles;
if (peersByCircle && typeof peersByCircle === 'object') state.circlePeersByCircleId = toSafeMap(peersByCircle);
if (selectedId) state.selectedCircleId = selectedId;
renderApp();
renderPopover();
},
saveOutboundGroup: saveOutboundGroup,
toggleOutboundGroup: toggleOutboundGroup,
deleteOutboundGroup: deleteOutboundGroup,
openGroupModal: function (groupId) {
if (!groupId) {
state.groupDraft = { isNew: true, group_id: '', name: '', node_ids: [], strategy: 'fastest', outage_policy: 'strict_hold', bindings: [], enabled: true };
} else {
var k;
for (k = 0; k < state.outboundGroups.length; k += 1) {
if (state.outboundGroups[k].group_id === groupId) {
var g = state.outboundGroups[k];
state.groupDraft = { isNew: false, group_id: g.group_id, name: g.name || g.group_id, node_ids: (g.node_ids || []).slice(), strategy: g.strategy || 'fastest', outage_policy: g.outage_policy || 'strict_hold', bindings: (g.bindings || []).slice(), enabled: g.enabled !== false };
break;
}
}
}
state.activePopover = 'group-edit';
renderPopover();
},
openFeedbackDrawer: function () {
state.fbError = '';
state.fbNotice = '';
state.activePopover = 'feedback';
renderPopover();
},
setFeedbackConsent: function (val) {
state.fbConsent = Boolean(val);
renderPopover();
},
loadFeedbackPreview: loadFeedbackPreview,
submitFeedback: submitFeedback,
copyFeedbackBundle: copyFeedbackBundle,
isSafeFeedbackOpenUrl: isSafeFeedbackOpenUrl,
setHealReport: function (report, env) {
state.healReport = report || null;
if (env) state.healEnvelope = RpcMod.parseEnvelope(env);
renderApp();
},
setMeshState: function (meshStatus, peers) {
if (meshStatus) state.meshStatus = meshStatus;
if (Array.isArray(peers)) state.meshPeers = peers;
renderApp();
},
syncIncremental: function (force) {
return sync(Boolean(force));
},
getRpcCallCounts: function () {
return rpc.getCallCounts();
},
rerenderSameState: function () {
return renderApp();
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
document.addEventListener('DOMContentLoaded', createRouterConsole);
} else {
createRouterConsole();
}
})(window);
