/*
 * flx Browser Extension — Global Language Registry, Live Dictionaries (zh-Hans, en, ja, de, ar),
 * External Pack Loader Interface, and Dual-Layer Kernel Envelope Renderer.
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  var GLOBAL_LANGUAGES = [
    ['zh-Hans', '\u7b80\u4f53\u4e2d\u6587', 'Chinese (Simplified)', 'ltr', true],
    ['en', 'English', 'English', 'ltr', true],
    ['ja', '\u65e5\u672c\u8a9e', 'Japanese', 'ltr', true],
    ['de', 'Deutsch', 'German', 'ltr', true],
    ['ar', '\u0627\u0644\u0639\u0631\u0628\u064a\u0629', 'Arabic', 'rtl', true],
    ['zh-Hant', '\u7e41\u9ad4\u4e2d\u6587', 'Chinese (Traditional)', 'ltr', false],
    ['ko', '\ud55c\uad6d\uc5b4', 'Korean', 'ltr', false],
    ['fr', 'Fran\u00e7ais', 'French', 'ltr', false],
    ['es', 'Espa\u00f1ol', 'Spanish', 'ltr', false],
    ['pt-BR', 'Portugu\u00eas (Brasil)', 'Portuguese (Brazil)', 'ltr', false],
    ['pt-PT', 'Portugu\u00eas (Portugal)', 'Portuguese (Portugal)', 'ltr', false],
    ['ru', '\u0420\u0443\u0441\u0441\u043a\u0438\u0439', 'Russian', 'ltr', false],
    ['uk', '\u0423\u043a\u0440\u0430\u0457\u043d\u0441\u044c\u043a\u0430', 'Ukrainian', 'ltr', false],
    ['he', '\u05e2\u05d1\u05e8\u05d9\u05ea', 'Hebrew', 'rtl', false],
    ['fa', '\u0641\u0627\u0631\u0633\u06cc', 'Persian', 'rtl', false],
    ['ur', '\u0627\u0631\u062f\u0648', 'Urdu', 'rtl', false],
    ['hi', '\u0939\u093f\u0928\u094d\u0926\u0940', 'Hindi', 'ltr', false],
    ['bn', '\u09ac\u09be\u0982\u09b2\u09be', 'Bengali', 'ltr', false],
    ['ta', '\u0ba4\u0bae\u0bbf\u0bb4\u0bcd', 'Tamil', 'ltr', false],
    ['th', '\u0e44\u0e17\u0e22', 'Thai', 'ltr', false],
    ['vi', 'Ti\u1ebfng Vi\u1ec7t', 'Vietnamese', 'ltr', false],
    ['id', 'Bahasa Indonesia', 'Indonesian', 'ltr', false],
    ['ms', 'Bahasa Melayu', 'Malay', 'ltr', false],
    ['tr', 'T\u00fcrk\u00e7e', 'Turkish', 'ltr', false],
    ['pl', 'Polski', 'Polish', 'ltr', false],
    ['nl', 'Nederlands', 'Dutch', 'ltr', false],
    ['it', 'Italiano', 'Italian', 'ltr', false],
    ['sv', 'Svenska', 'Swedish', 'ltr', false],
    ['nb', 'Norsk bokm\u00e5l', 'Norwegian Bokmal', 'ltr', false],
    ['da', 'Dansk', 'Danish', 'ltr', false],
    ['fi', 'Suomi', 'Finnish', 'ltr', false],
    ['cs', '\u010ce\u0161tina', 'Czech', 'ltr', false],
    ['el', '\u0395\u03bb\u03bb\u03b7\u03bd\u03b9\u03ba\u03ac', 'Greek', 'ltr', false],
    ['hu', 'Magyar', 'Hungarian', 'ltr', false],
    ['ro', 'Rom\u00e2n\u0103', 'Romanian', 'ltr', false],
    ['sk', 'Sloven\u010dina', 'Slovak', 'ltr', false],
    ['bg', '\u0411\u044a\u043b\u0433\u0430\u0440\u0441\u043a\u0438', 'Bulgarian', 'ltr', false],
    ['sw', 'Kiswahili', 'Swahili', 'ltr', false],
    ['fil', 'Filipino', 'Filipino', 'ltr', false],
    ['kk', '\u049a\u0430\u0437\u0430\u049b \u0442\u0456\u043b\u0456', 'Kazakh', 'ltr', false]
  ];

  var DICTS = {
    'zh-Hans': {
      'status.connected': '已保护',
      'status.standby': '待命',
      'status.lite': '独立轻模式',
      'status.linked': '守护联动',
      'cta.connect': '开启保护',
      'cta.disconnect': '暂停保护',
      'mode.rule': '规则',
      'mode.global': '全局',
      'mode.direct': '直连',
      'row.currentTab': '当前标签页',
      'row.tabExit': '标签独立出口',
      'row.exit': '全局主出口',
      'row.leases': 'AI 会话',
      'row.standaloneProxy': '独立代理端点',
      'tab.followGlobal': '跟随全局',
      'tab.directSite': '此站直连',
      'tab.tempRule': '15 分钟分流',
      'leases.none': '当前无活跃租约',
      'leases.inUse': 'AI 使用中',
      'leases.preemptShort': '抢占',
      'leases.preemptBtn': '抢占 {port}',
      'leases.activeSingle': '隔离端口 {port}',
      'leases.activeMany': '{count} 个隔离端口活跃',
      'lite.banner': '未检测到本机 flx 守护进程，当前使用浏览器原生代理。',
      'lite.connect': '连接本机守护进程',
      'lite.configure': '配置端点',
      'lite.scheme': '代理协议',
      'lite.host': '代理主机',
      'lite.port': '端口',
      'lite.autoSave': '修改即时生效，无需保存按钮',
      'theme.label': '外观主题',
      'theme.system': '系统',
      'theme.light': '浅色',
      'theme.dark': '深色',
      'theme.midnight': '深海蓝',
      'theme.warm-paper': '暖纸',
      'theme.high-contrast': '高对比',
      'lang.label': '界面语言',
      'lang.followSystem': '跟随系统（{detected}）',
      'lang.searchPlaceholder': '搜索母语、英文名或代码',
      'lang.builtinTag': '内置',
      'lang.onDemandTag': '按需包',
      'exit.popoverTitle': '选择出口节点',
      'tabExit.popoverTitle': '标签页独立出口',
      'tabExit.hint': 'Firefox 支持按标签页与容器隔离出口 IP',
      'city.tokyo': '东京',
      'city.singapore': '新加坡',
      'city.sanjose': '圣何塞',
      'city.frankfurt': '法兰克福',
      'city.hongkong': '香港',
      'city.direct': '本地直连',
      'country.JP': '日本',
      'country.SG': '新加坡',
      'country.US': '美国',
      'country.DE': '德国',
      'country.HK': '中国香港',
      'status.running': '连接保护运行中，当前为{mode}模式，主出口为 {outbound}。',
      'audit.node_selected': '已将主出口切换至 {outbound}。',
      'audit.mode_switch_confirmed': '已切换至{mode}模式。',
      'audit.human_preemption': '已抢占并回收 {count} 项代理租约',
      'audit.temp_rule_added': '已为当前站点添加临时分流规则（{ttl_secs} 秒）',
      'err.daemon_unreachable': '未连接到本机 flx 守护进程，已切至独立轻模式',
      'heal.btn': '修复',
      'heal.btnTitle': '当前网站不通一键自愈',
      'heal.state.pending_verify': '待验证',
      'heal.state.connecting': '探测中',
      'heal.state.healthy_verified': '实测已通',
      'heal.state.captive_portal_auth': '需认证门户',
      'heal.state.degraded': '链路降级',
      'heal.state.failed': '未通',
      'mesh.rowLabel': '异地组网',
      'mesh.empty': '无在线对等体',
      'mesh.popoverTitle': '异地组网与出口节点',
      'mesh.popoverHint': '将当前标签页切至已验证对等体或出口节点',
      'mesh.truth.pending_verify': '待验证',
      'mesh.truth.connecting': '连接中',
      'mesh.truth.direct_verified': '直连',
      'mesh.truth.relayed_verified': '中继',
      'mesh.truth.degraded': '降级',
      'mesh.truth.offline': '离线',
      'mesh.exitTag': '出口',
      'mesh.routedVia': '当前站点已切至组网节点 {peer}',
      'liquid.rowLabel': '自由畅联',
      'liquid.kind.local_direct': '本机直连',
      'liquid.kind.direct_local': '本机直连',
      'liquid.kind.peer_single_hop_egress': '配对出口',
      'liquid.kind.peer_multi_hop_cascade': '多跳级联',
      'liquid.kind.upstream_proxy': '上游代理',
      'liquid.kind.pinned_bypass': '防自锁直连',
      'liquid.kind.unreachable': '不可达',
      'liquid.truth.verified': '实测通',
      'liquid.truth.degraded': '降级',
      'liquid.truth.unreachable': '不可达',
      'liquid.liteFallback': '独立只读',
      'liquid.pairBtn': '配对',
      'pair.popoverTitle': '一键配对',
      'pair.hint': '仅在当前会话内存中短暂保留，绝不写入配置或日志',
      'pair.generate': '生成一次性配对码',
      'pair.regenerate': '重新生成',
      'pair.copy': '复制配对码',
      'pair.copied': '已复制',
      'pair.fingerprint': '域分离指纹',
      'pair.domain': '域分离标签',
      'pair.routingTag': '路由标签',
      'pair.relay': '中继地址',
      'pair.domainSep': '域分离已开启',
      'pair.ttl': '有效期',
      'pair.liteUnavailable': '请先连接本机守护进程以生成一次性配对码',
      'pair.ready': '已就绪（仅内存）',
      'recover.btn': '快速重连',
      'recover.btnTitle': '一键快速重连网络（刷新连接池与 DNS）',
      'recover.done': '已刷新连接池与 DNS 缓存',
      'siteRule.btn': '设规则',
      'siteRule.popoverTitle': '当前站点分流规则',
      'siteRule.hint': '1 秒为当前域名绑定地区优选或直连，无需正则',
      'siteRule.us': '美国最快',
      'siteRule.jp': '日本最快',
      'siteRule.hk': '香港最快',
      'siteRule.direct': '此站直连',
      'siteRule.testBtn': '测命中',
      'siteRule.matched': '当前命中',
      'siteRule.resolved': '实际出口',
      'siteRule.failClosed': '该地区暂无可用节点',
      'siteRule.layerLabel': '命中层级',
      'siteRule.layer.anti_self_lockout': '防自锁保护',
      'siteRule.layer.node_policy': '单节点专属',
      'siteRule.layer.user_rule': '精细规则',
      'siteRule.layer.global_default': '全局默认',
      'nodes.infoBadge': '信息',
      'audit.sub_removed': '已删除订阅 {group}，同步清理 {count} 个节点',
      'err.sub_dns_failed': '无法解析订阅域名 {host}',
      'err.sub_fetch_timeout': '拉取订阅 {host} 超时',
      'err.sub_http_error': '订阅服务器 {host} 返回 HTTP {status}',
      'err.sub_ssrf_blocked': '出于安全防护已拦截订阅地址 {host}',
      'err.sub_fetch_failed': '从 {host} 拉取订阅失败',
      'exit.tabDefault': '默认出口',
      'exit.tabGroups': '自定义出口组',
      'exit.groupsEmpty': '暂无自定义出口组',
      'exit.bindSite': '绑定当前站',
      'exit.strictHold': '严格守池',
      'exit.groupNodes': '{count} 节点',
      'exit.groupSelected': '已切换至自定义出口组 {name}。',
      'siteRule.customGroups': '自定义出口组'
    },
    'en': {
      'status.connected': 'Protected',
      'status.standby': 'Standby',
      'status.lite': 'Lite Mode',
      'status.linked': 'Daemon Linked',
      'cta.connect': 'Enable Protection',
      'cta.disconnect': 'Pause Protection',
      'mode.rule': 'Rule',
      'mode.global': 'Global',
      'mode.direct': 'Direct',
      'row.currentTab': 'Active Tab',
      'row.tabExit': 'Tab Exit Route',
      'row.exit': 'Primary Exit',
      'row.leases': 'AI sessions',
      'row.standaloneProxy': 'Standalone Proxy',
      'tab.followGlobal': 'Follow Global',
      'tab.directSite': 'Direct Site',
      'tab.tempRule': '15m Temp Rule',
      'leases.none': 'None active',
      'leases.inUse': 'AI active',
      'leases.preemptShort': 'Preempt',
      'leases.preemptBtn': 'Preempt {port}',
      'leases.activeSingle': 'Port {port}',
      'leases.activeMany': '{count} isolated ports active',
      'lite.banner': 'Local flx daemon not detected. Running via native browser proxy.',
      'lite.connect': 'Link Local Daemon',
      'lite.configure': 'Configure',
      'lite.scheme': 'Scheme',
      'lite.host': 'Host',
      'lite.port': 'Port',
      'lite.autoSave': 'Changes apply immediately without saving',
      'theme.label': 'Theme',
      'theme.system': 'System',
      'theme.light': 'Light',
      'theme.dark': 'Dark',
      'theme.midnight': 'Midnight',
      'theme.warm-paper': 'Warm Paper',
      'theme.high-contrast': 'High Contrast',
      'lang.label': 'Language',
      'lang.followSystem': 'Follow System ({detected})',
      'lang.searchPlaceholder': 'Search endonym, English, or code',
      'lang.builtinTag': 'Built-in',
      'lang.onDemandTag': 'On-demand',
      'exit.popoverTitle': 'Select Exit Node',
      'tabExit.popoverTitle': 'Per-Tab Exit Route',
      'tabExit.hint': 'Firefox isolates exit IPs per tab and container',
      'city.tokyo': 'Tokyo',
      'city.singapore': 'Singapore',
      'city.sanjose': 'San Jose',
      'city.frankfurt': 'Frankfurt',
      'city.hongkong': 'Hong Kong',
      'city.direct': 'Direct',
      'country.JP': 'Japan',
      'country.SG': 'Singapore',
      'country.US': 'US',
      'country.DE': 'Germany',
      'country.HK': 'Hong Kong',
      'status.running': 'Protection active in {mode} mode via {outbound}.',
      'audit.node_selected': 'Primary exit switched to {outbound}.',
      'audit.mode_switch_confirmed': 'Switched to {mode} mode.',
      'audit.human_preemption': 'Preempted {count} active agent leases',
      'audit.temp_rule_added': 'Added temporary split rule ({ttl_secs}s)',
      'err.daemon_unreachable': 'Local daemon unreachable; switched to standalone Lite mode',
      'heal.btn': 'Heal',
      'heal.btnTitle': 'One-click self-heal for active site',
      'heal.state.pending_verify': 'PendingVerify',
      'heal.state.connecting': 'Connecting',
      'heal.state.healthy_verified': 'HealthyVerified',
      'heal.state.captive_portal_auth': 'PortalAuth',
      'heal.state.degraded': 'Degraded',
      'heal.state.failed': 'Failed',
      'mesh.rowLabel': 'Remote Mesh',
      'mesh.empty': 'No active peers',
      'mesh.popoverTitle': 'Mesh Peers & Exit Node',
      'mesh.popoverHint': 'Route active tab through a Mesh peer or Exit Node',
      'mesh.truth.pending_verify': 'Pending',
      'mesh.truth.connecting': 'Connecting',
      'mesh.truth.direct_verified': 'Direct',
      'mesh.truth.relayed_verified': 'Relay',
      'mesh.truth.degraded': 'Degraded',
      'mesh.truth.offline': 'Offline',
      'mesh.exitTag': 'Exit',
      'mesh.routedVia': 'Active tab routed via Mesh peer {peer}',
      'liquid.rowLabel': 'Liquid Mesh',
      'liquid.kind.local_direct': 'Direct',
      'liquid.kind.direct_local': 'Direct',
      'liquid.kind.peer_single_hop_egress': 'Paired exit',
      'liquid.kind.peer_multi_hop_cascade': 'Multi-Hop',
      'liquid.kind.upstream_proxy': 'Upstream',
      'liquid.kind.pinned_bypass': 'Pinned',
      'liquid.kind.unreachable': 'Unreachable',
      'liquid.truth.verified': 'Verified',
      'liquid.truth.degraded': 'Degraded',
      'liquid.truth.unreachable': 'Down',
      'liquid.liteFallback': 'Lite read-only',
      'liquid.pairBtn': 'Pair',
      'pair.popoverTitle': 'One-Click Pair',
      'pair.hint': 'Held transiently in memory only; never persisted or logged.',
      'pair.generate': 'Generate Pair Code',
      'pair.regenerate': 'Regenerate',
      'pair.copy': 'Copy flx://pair',
      'pair.copied': 'Copied',
      'pair.fingerprint': 'Fingerprint',
      'pair.domain': 'Domain Tag',
      'pair.routingTag': 'Routing Tag',
      'pair.relay': 'Relay URL',
      'pair.domainSep': 'Domain-separated',
      'pair.ttl': 'TTL',
      'pair.liteUnavailable': 'Link the local daemon first to generate a pairing code.',
      'pair.ready': 'Ready in memory',
      'recover.btn': 'Hot Recover',
      'recover.btnTitle': 'Hot recover network (flush pool and DNS)',
      'recover.done': 'Refreshed connection pool and DNS cache',
      'siteRule.btn': 'Rule',
      'siteRule.popoverTitle': 'Site Routing Rule',
      'siteRule.hint': 'Bind this domain to a smart region or direct in one click.',
      'siteRule.us': 'US Fastest',
      'siteRule.jp': 'JP Fastest',
      'siteRule.hk': 'HK Fastest',
      'siteRule.direct': 'Direct',
      'siteRule.testBtn': 'Test Match',
      'siteRule.matched': 'Matched',
      'siteRule.resolved': 'Resolved Exit',
      'siteRule.failClosed': 'No node in region',
      'siteRule.layerLabel': 'Matched Layer',
      'siteRule.layer.anti_self_lockout': 'Self-Lockout Shield',
      'siteRule.layer.node_policy': 'Node Exclusive',
      'siteRule.layer.user_rule': 'Fine-Grained Rule',
      'siteRule.layer.global_default': 'Global Default',
      'nodes.infoBadge': 'Info',
      'audit.sub_removed': 'Removed subscription {group} ({count} nodes removed)',
      'err.sub_dns_failed': 'Unable to resolve subscription host {host}',
      'err.sub_fetch_timeout': 'Timed out fetching subscription from {host}',
      'err.sub_http_error': 'Subscription server {host} returned HTTP {status}',
      'err.sub_ssrf_blocked': 'Blocked subscription host {host} (private or reserved address)',
      'err.sub_fetch_failed': 'Failed to fetch subscription from {host}',
      'exit.tabDefault': 'Default Exit',
      'exit.tabGroups': 'Exit Groups',
      'exit.groupsEmpty': 'No custom exit groups yet',
      'exit.bindSite': 'Bind Site',
      'exit.strictHold': 'Strict Hold',
      'exit.groupNodes': '{count} nodes',
      'exit.groupSelected': 'Switched to custom exit group {name}.',
      'siteRule.customGroups': 'Custom Exit Groups'
    },
    'ja': {
      'status.connected': '保護中',
      'status.standby': '待機中',
      'status.lite': '単体ライト',
      'status.linked': 'デーモン連携',
      'cta.connect': '保護を有効化',
      'cta.disconnect': '保護を一時停止',
      'mode.rule': 'ルール',
      'mode.global': 'グローバル',
      'mode.direct': '直接',
      'row.currentTab': '現在のタブ',
      'row.tabExit': 'タブ別出口',
      'row.exit': '主出口ノード',
      'row.leases': 'AI一時リース',
      'row.standaloneProxy': '単体プロキシ',
      'tab.followGlobal': '全体に従う',
      'tab.directSite': 'このサイト直結',
      'tab.tempRule': '15分一時ルール',
      'leases.none': '稼働中のリースなし',
      'leases.inUse': 'AI 使用中',
      'leases.preemptShort': '奪取',
      'leases.preemptBtn': '奪取 {port}',
      'leases.activeSingle': '分離ポート {port}',
      'leases.activeMany': '{count} 件の分離ポート稼働中',
      'lite.banner': 'ローカル flx デーモン未検出のため標準プロキシで動作中です。',
      'lite.connect': 'ローカルデーモンに接続',
      'lite.configure': '設定',
      'lite.scheme': 'プロトコル',
      'lite.host': 'ホスト',
      'lite.port': 'ポート',
      'lite.autoSave': '変更は即座に自動反映されます',
      'theme.label': '外観テーマ',
      'theme.system': 'システム',
      'theme.light': 'ライト',
      'theme.dark': 'ダーク',
      'theme.midnight': 'ミッドナイト',
      'theme.warm-paper': 'ウォーム紙',
      'theme.high-contrast': '高コントラスト',
      'lang.label': '表示言語',
      'lang.followSystem': 'システムに合わせる（{detected}）',
      'lang.searchPlaceholder': '現地語名・英語名・コードで検索',
      'lang.builtinTag': '内蔵',
      'lang.onDemandTag': 'オンデマンド',
      'exit.popoverTitle': '出口ノードを選択',
      'tabExit.popoverTitle': 'タブ別の出口ルート',
      'tabExit.hint': 'Firefox ではタブ・コンテナごとに独立出口を利用可能',
      'city.tokyo': '東京',
      'city.singapore': 'シンガポール',
      'city.sanjose': 'サンノゼ',
      'city.frankfurt': 'フランクフルト',
      'city.hongkong': '香港',
      'city.direct': '直接接続',
      'country.JP': '日本',
      'country.SG': 'シンガポール',
      'country.US': '米国',
      'country.DE': 'ドイツ',
      'country.HK': '香港',
      'status.running': '保護稼働中（{mode}モード / {outbound}）',
      'audit.node_selected': '主出口を {outbound} に切替えました',
      'audit.mode_switch_confirmed': '{mode}モードに切り替えました',
      'audit.human_preemption': '{count} 件のAIリースを奪取しました',
      'audit.temp_rule_added': '一時ルールを追加しました（{ttl_secs} 秒）',
      'err.daemon_unreachable': 'デーモン未接続のためライトモードで動作中',
      'heal.btn': '修復',
      'heal.btnTitle': '現在のサイトをワンクリック修復',
      'heal.state.pending_verify': '検証待ち',
      'heal.state.connecting': '確認中',
      'heal.state.healthy_verified': '実測正常',
      'heal.state.captive_portal_auth': 'ポータル必要',
      'heal.state.degraded': '品質低下',
      'heal.state.failed': '失敗',
      'mesh.rowLabel': 'Remote Mesh',
      'mesh.empty': '接続ピアなし',
      'mesh.popoverTitle': 'Mesh ピア・出口ノード',
      'mesh.popoverHint': '現在のタブを Mesh ピアまたは出口ノード経由に切替',
      'mesh.truth.pending_verify': '検証待ち',
      'mesh.truth.connecting': '接続中',
      'mesh.truth.direct_verified': '直接',
      'mesh.truth.relayed_verified': 'リレー',
      'mesh.truth.degraded': '劣化',
      'mesh.truth.offline': 'オフライン',
      'mesh.exitTag': '出口',
      'mesh.routedVia': '現在のタブを Mesh 経由に設定: {peer}',
      'liquid.rowLabel': 'Liquid Mesh',
      'liquid.kind.local_direct': '直接接続',
      'liquid.kind.direct_local': '直接接続',
      'liquid.kind.peer_single_hop_egress': 'ピア出口',
      'liquid.kind.peer_multi_hop_cascade': '多段リレー',
      'liquid.kind.upstream_proxy': '上流プロキシ',
      'liquid.kind.pinned_bypass': '保護直結',
      'liquid.kind.unreachable': '到達不可',
      'liquid.truth.verified': '実測済',
      'liquid.truth.degraded': '劣化',
      'liquid.truth.unreachable': '不可',
      'liquid.liteFallback': 'ライト閲覧',
      'liquid.pairBtn': 'ペア',
      'pair.popoverTitle': 'ワンクリックペア',
      'pair.hint': 'メモリ内のみ一時保持（設定保存・ログ記録なし）',
      'pair.generate': 'ペアコード生成',
      'pair.regenerate': '再生成',
      'pair.copy': 'flx://pair をコピー',
      'pair.copied': 'コピー済',
      'pair.fingerprint': '指紋',
      'pair.domain': 'ドメイン分離',
      'pair.routingTag': 'ルーティングタグ',
      'pair.relay': 'リレーURL',
      'pair.domainSep': 'ドメイン分離済',
      'pair.ttl': '有効期限',
      'pair.liteUnavailable': 'ペアコード生成にはローカルデーモン接続が必要です',
      'pair.ready': 'メモリ保持中',
      'recover.btn': '即時回復',
      'recover.btnTitle': 'ネットワーク即時回復（接続プール・DNS更新）',
      'recover.done': '接続プールと DNS キャッシュを更新しました',
      'siteRule.btn': 'ルール',
      'siteRule.popoverTitle': 'サイト振り分けルール',
      'siteRule.hint': '現在のドメインを 1 クリックで地域最速または直接接続に設定',
      'siteRule.us': '米国最速',
      'siteRule.jp': '日本最速',
      'siteRule.hk': '香港最速',
      'siteRule.direct': '直接接続',
      'siteRule.testBtn': '一致テスト',
      'siteRule.matched': '一致ルール',
      'siteRule.resolved': '出口ノード',
      'siteRule.failClosed': '対象地域にノードなし',
      'siteRule.layerLabel': '一致レイヤー',
      'siteRule.layer.anti_self_lockout': '自己ロック防止',
      'siteRule.layer.node_policy': 'ノード専用',
      'siteRule.layer.user_rule': '詳細ルール',
      'siteRule.layer.global_default': 'グローバル既定',
      'nodes.infoBadge': '情報',
      'audit.sub_removed': '購読 {group} を削除しました（{count} 件削除）',
      'err.sub_dns_failed': '購読ホスト {host} の名前解決に失敗しました',
      'err.sub_fetch_timeout': '{host} からの購読取得がタイムアウトしました',
      'err.sub_http_error': '購読サーバー {host} が HTTP {status} を返しました',
      'err.sub_ssrf_blocked': '安全保護により {host} をブロックしました',
      'err.sub_fetch_failed': '{host} からの購読取得に失敗しました',
      'exit.tabDefault': '既定出口',
      'exit.tabGroups': 'カスタム出口組',
      'exit.groupsEmpty': 'カスタム出口組なし',
      'exit.bindSite': 'サイト割当',
      'exit.strictHold': 'プール厳守',
      'exit.groupNodes': '{count}件',
      'exit.groupSelected': '出口グループ {name} に切り替えました。',
      'siteRule.customGroups': 'カスタム出口グループ'
    },
    'de': {
      'status.connected': 'Gesch\u00fctzt',
      'status.standby': 'Bereitschaft',
      'status.lite': 'Lite-Modus',
      'status.linked': 'Daemon gekoppelt',
      'cta.connect': 'Schutz aktivieren',
      'cta.disconnect': 'Schutz pausieren',
      'mode.rule': 'Regeln',
      'mode.global': 'Global',
      'mode.direct': 'Direkt',
      'row.currentTab': 'Aktiver Tab',
      'row.tabExit': 'Tab-Ausgang',
      'row.exit': 'Hauptausgang',
      'row.leases': 'KI-Freigaben',
      'row.standaloneProxy': 'Einzel-Proxy',
      'tab.followGlobal': 'Global folgen',
      'tab.directSite': 'Direkt f\u00fcr Seite',
      'tab.tempRule': '15m Regel',
      'leases.none': 'Keine aktiven Freigaben',
      'leases.inUse': 'KI aktiv',
      'leases.preemptShort': 'Widerrufen',
      'leases.preemptBtn': 'Stopp {port}',
      'leases.activeSingle': 'Port {port}',
      'leases.activeMany': '{count} isolierte Ports aktiv',
      'lite.banner': 'Kein lokaler flx-Daemon gefunden. Browser-Proxy aktiv.',
      'lite.connect': 'Lokalen Daemon verbinden',
      'lite.configure': 'Konfigurieren',
      'lite.scheme': 'Protokoll',
      'lite.host': 'Server',
      'lite.port': 'Port',
      'lite.autoSave': '\u00c4nderungen werden sofort aktiv',
      'theme.label': 'Design',
      'theme.system': 'System',
      'theme.light': 'Hell',
      'theme.dark': 'Dunkel',
      'theme.midnight': 'Mitternacht',
      'theme.warm-paper': 'Warmpapier',
      'theme.high-contrast': 'Kontrast',
      'lang.label': 'Sprache',
      'lang.followSystem': 'Systemsprache ({detected})',
      'lang.searchPlaceholder': 'Eigenname, Englisch oder Code',
      'lang.builtinTag': 'Integriert',
      'lang.onDemandTag': 'Nachladbar',
      'exit.popoverTitle': 'Ausgangsknoten w\u00e4hlen',
      'tabExit.popoverTitle': 'Tab-Ausgangsroute',
      'tabExit.hint': 'Firefox trennt Ausgangs-IPs pro Tab und Container',
      'city.tokyo': 'Tokio',
      'city.singapore': 'Singapur',
      'city.sanjose': 'San Jose',
      'city.frankfurt': 'Frankfurt',
      'city.hongkong': 'Hongkong',
      'city.direct': 'Direkt',
      'country.JP': 'Japan',
      'country.SG': 'Singapur',
      'country.US': 'USA',
      'country.DE': 'Deutschland',
      'country.HK': 'Hongkong',
      'status.running': 'Schutz aktiv im Modus {mode} \u00fcber {outbound}.',
      'audit.node_selected': 'Hauptausgang auf {outbound} gesetzt.',
      'audit.mode_switch_confirmed': 'Auf Modus {mode} umgestellt.',
      'audit.human_preemption': '{count} aktive KI-Freigaben widerrufen',
      'audit.temp_rule_added': 'Tempor\u00e4re Regel aktiviert ({ttl_secs}s)',
      'err.daemon_unreachable': 'Daemon nicht erreichbar; Lite-Modus aktiv',
      'heal.btn': 'Heilen',
      'heal.btnTitle': 'Ein-Klick-Heilung f\u00fcr diese Seite',
      'heal.state.pending_verify': 'Offen',
      'heal.state.connecting': 'Pr\u00fcft',
      'heal.state.healthy_verified': 'Verifiziert',
      'heal.state.captive_portal_auth': 'Portal-Login',
      'heal.state.degraded': 'Beeintr\u00e4chtigt',
      'heal.state.failed': 'Fehlgeschlagen',
      'mesh.rowLabel': 'Remote Mesh',
      'mesh.empty': 'Keine Peers',
      'mesh.popoverTitle': 'Mesh-Peers & Exit-Node',
      'mesh.popoverHint': 'Aktiven Tab \u00fcber einen Mesh-Peer oder Exit-Node leiten',
      'mesh.truth.pending_verify': 'Offen',
      'mesh.truth.connecting': 'Verbindet',
      'mesh.truth.direct_verified': 'Direkt',
      'mesh.truth.relayed_verified': 'Relay',
      'mesh.truth.degraded': 'Schwach',
      'mesh.truth.offline': 'Offline',
      'mesh.exitTag': 'Exit',
      'mesh.routedVia': 'Tab \u00fcber Mesh-Peer geleitet: {peer}',
      'liquid.rowLabel': 'Liquid Mesh',
      'liquid.kind.local_direct': 'Direkt',
      'liquid.kind.direct_local': 'Direkt',
      'liquid.kind.peer_single_hop_egress': 'Peer-Exit',
      'liquid.kind.peer_multi_hop_cascade': 'Mehr-Hop',
      'liquid.kind.upstream_proxy': 'Upstream',
      'liquid.kind.pinned_bypass': 'Fixiert',
      'liquid.kind.unreachable': 'Unerreichbar',
      'liquid.truth.verified': 'Verifiziert',
      'liquid.truth.degraded': 'Schwach',
      'liquid.truth.unreachable': 'Aus',
      'liquid.liteFallback': 'Lite-Ansicht',
      'liquid.pairBtn': 'Koppeln',
      'pair.popoverTitle': 'Ein-Klick-Koppeln',
      'pair.hint': 'Nur im Speicher gehalten, nie gespeichert oder protokolliert.',
      'pair.generate': 'Kopplungscode erzeugen',
      'pair.regenerate': 'Neu erzeugen',
      'pair.copy': 'flx://pair kopieren',
      'pair.copied': 'Kopiert',
      'pair.fingerprint': 'Fingerabdruck',
      'pair.domain': 'Dom\u00e4ne',
      'pair.routingTag': 'Routing-Tag',
      'pair.relay': 'Relay-URL',
      'pair.domainSep': 'Dom\u00e4nengetrennt',
      'pair.ttl': 'G\u00fcltig',
      'pair.liteUnavailable': 'Zuerst lokalen Daemon verbinden, um zu koppeln.',
      'pair.ready': 'Im Speicher bereit',
      'recover.btn': 'Schnell-Neustart',
      'recover.btnTitle': 'Netzwerk sofort wiederherstellen (Pool & DNS)',
      'recover.done': 'Verbindungspool und DNS-Cache aktualisiert',
      'siteRule.btn': 'Regel',
      'siteRule.popoverTitle': 'Seiten-Routing-Regel',
      'siteRule.hint': 'Domain mit einem Klick einer Region oder Direkt zuordnen.',
      'siteRule.us': 'USA Schnell',
      'siteRule.jp': 'JP Schnell',
      'siteRule.hk': 'HK Schnell',
      'siteRule.direct': 'Direkt',
      'siteRule.testBtn': 'Pr\u00fcfen',
      'siteRule.matched': 'Treffer',
      'siteRule.resolved': 'Ausgang',
      'siteRule.failClosed': 'Kein Knoten in Region',
      'siteRule.layerLabel': 'Ebene',
      'siteRule.layer.anti_self_lockout': 'Selbstsperrschutz',
      'siteRule.layer.node_policy': 'Knoten-Exklusiv',
      'siteRule.layer.user_rule': 'Feinregel',
      'siteRule.layer.global_default': 'Globaler Standard',
      'nodes.infoBadge': 'Info',
      'audit.sub_removed': 'Abonnement {group} entfernt ({count} Knoten geloescht)',
      'err.sub_dns_failed': 'Host {host} konnte nicht aufgeloest werden',
      'err.sub_fetch_timeout': 'Zeitueberschreitung beim Laden von {host}',
      'err.sub_http_error': 'Server {host} antwortete mit HTTP {status}',
      'err.sub_ssrf_blocked': 'Host {host} wurde blockiert',
      'err.sub_fetch_failed': 'Laden von {host} fehlgeschlagen',
      'exit.tabDefault': 'Standard',
      'exit.tabGroups': 'Ausgangsgruppen',
      'exit.groupsEmpty': 'Keine eigenen Gruppen',
      'exit.bindSite': 'Seite binden',
      'exit.strictHold': 'Pool halten',
      'exit.groupNodes': '{count} Knoten',
      'exit.groupSelected': 'Ausgangsgruppe {name} aktiv.',
      'siteRule.customGroups': 'Eigene Gruppen'
    },
    'ar': {
      'status.connected': '\u0645\u062d\u0645\u064a',
      'status.standby': '\u0627\u0646\u062a\u0638\u0627\u0631',
      'status.lite': '\u0648\u0636\u0639 \u062e\u0641\u064a\u0641',
      'status.linked': '\u0645\u062a\u0635\u0644 \u0628\u0627\u0644\u062e\u062f\u0645\u0629',
      'cta.connect': '\u062a\u0641\u0639\u064a\u0644 \u0627\u0644\u062d\u0645\u0627\u064a\u0629',
      'cta.disconnect': '\u0625\u064a\u0642\u0627\u0641 \u0645\u0624\u0642\u062a',
      'mode.rule': '\u0642\u0648\u0627\u0639\u062f',
      'mode.global': '\u0634\u0627\u0645\u0644',
      'mode.direct': '\u0645\u0628\u0627\u0634\u0631',
      'row.currentTab': '\u0627\u0644\u062a\u0628\u0648\u064a\u0628 \u0627\u0644\u062d\u0627\u0644\u064a',
      'row.tabExit': '\u0645\u062e\u0631\u062c \u0627\u0644\u062a\u0628\u0648\u064a\u0628',
      'row.exit': '\u0639\u0642\u062f\u0629 \u0627\u0644\u062e\u0631\u0648\u062c',
      'row.leases': '\u062a\u0635\u0627\u0631\u064a\u062d AI',
      'row.standaloneProxy': '\u0648\u0643\u064a\u0644 \u0645\u0633\u062a\u0642\u0644',
      'tab.followGlobal': '\u0627\u062a\u0628\u0627\u0639 \u0627\u0644\u0639\u0627\u0645',
      'tab.directSite': '\u0645\u0628\u0627\u0634\u0631 \u0644\u0644\u0645\u0648\u0642\u0639',
      'tab.tempRule': '\u0642\u0627\u0639\u062f\u0629 15 \u062f\u0642\u064a\u0642\u0629',
      'leases.none': '\u0644\u0627 \u062a\u0648\u062c\u062f \u062a\u0635\u0627\u0631\u064a\u062d \u0646\u0634\u0637\u0629',
      'leases.inUse': 'AI \u0646\u0634\u0637',
      'leases.preemptShort': '\u0627\u0633\u062a\u0631\u062f\u0627\u062f',
      'leases.preemptBtn': '\u0627\u0633\u062a\u0631\u062f\u0627\u062f {port}',
      'leases.activeSingle': '\u0645\u0646\u0641\u0630 {port}',
      'leases.activeMany': '{count} \u0645\u0646\u0627\u0641\u0630 \u0645\u0639\u0632\u0648\u0644\u0629',
      'lite.banner': '\u0644\u0645 \u064a\u062a\u0645 \u0627\u0644\u0639\u062b\u0648\u0631 \u0639\u0644\u0649 \u062e\u062f\u0645\u0629 flx \u0627\u0644\u0645\u062d\u0644\u064a\u0629. \u064a\u0639\u0645\u0644 \u0628\u0648\u0643\u064a\u0644 \u0627\u0644\u0645\u062a\u0635\u0641\u062d.',
      'lite.connect': '\u0631\u0628\u0637 \u0627\u0644\u062e\u062f\u0645\u0629 \u0627\u0644\u0645\u062d\u0644\u064a\u0629',
      'lite.configure': '\u0625\u0639\u062f\u0627\u062f',
      'lite.scheme': '\u0627\u0644\u0628\u0631\u0648\u062a\u0648\u0643\u0648\u0644',
      'lite.host': '\u0627\u0644\u062e\u0627\u062f\u0645',
      'lite.port': '\u0627\u0644\u0645\u0646\u0641\u0630',
      'lite.autoSave': '\u062a\u064f\u0637\u0628\u0651\u0642 \u0627\u0644\u062a\u063a\u064a\u064a\u0631\u0627\u062a \u0641\u0648\u0631\u064b\u0627',
      'theme.label': '\u0627\u0644\u0645\u0638\u0647\u0631',
      'theme.system': '\u0627\u0644\u0646\u0638\u0627\u0645',
      'theme.light': '\u0641\u0627\u062a\u062d',
      'theme.dark': '\u062f\u0627\u0643\u0646',
      'theme.midnight': '\u0645\u0646\u062a\u0635\u0641 \u0627\u0644\u0644\u064a\u0644',
      'theme.warm-paper': '\u0648\u0631\u0642 \u062f\u0627\u0641\u0626',
      'theme.high-contrast': '\u062a\u0628\u0627\u064a\u0646 \u0639\u0627\u0644\u064d',
      'lang.label': '\u0627\u0644\u0644\u063a\u0629',
      'lang.followSystem': '\u0627\u062a\u0628\u0627\u0639 \u0627\u0644\u0646\u0638\u0627\u0645 ({detected})',
      'lang.searchPlaceholder': '\u0627\u0628\u062d\u062b \u0628\u0627\u0644\u0627\u0633\u0645 \u0627\u0644\u0623\u0635\u0644\u064a \u0623\u0648 \u0627\u0644\u0625\u0646\u062c\u0644\u064a\u0632\u064a',
      'lang.builtinTag': '\u0645\u062f\u0645\u062c',
      'lang.onDemandTag': '\u0639\u0646\u062f \u0627\u0644\u0637\u0644\u0628',
      'exit.popoverTitle': '\u0627\u062e\u062a\u0631 \u0639\u0642\u062f\u0629 \u0627\u0644\u062e\u0631\u0648\u062c',
      'tabExit.popoverTitle': '\u0645\u0633\u0627\u0631 \u0627\u0644\u062a\u0628\u0648\u064a\u0628 \u0627\u0644\u0645\u0633\u062a\u0642\u0644',
      'tabExit.hint': '\u064a\u0639\u0632\u0644 Firefox \u0639\u0646\u0648\u0627\u0646 \u0627\u0644\u062e\u0631\u0648\u062c \u0644\u0643\u0644 \u062a\u0628\u0648\u064a\u0628',
      'city.tokyo': '\u0637\u0648\u0643\u064a\u0648',
      'city.singapore': '\u0633\u0646\u063a\u0627\u0641\u0648\u0631\u0629',
      'city.sanjose': '\u0633\u0627\u0646 \u062e\u0648\u0633\u064a\u0647',
      'city.frankfurt': '\u0641\u0631\u0627\u0646\u0643\u0641\u0648\u0631\u062a',
      'city.hongkong': '\u0647\u0648\u0646\u063a \u0643\u0648\u0646\u063a',
      'city.direct': '\u0645\u0628\u0627\u0634\u0631',
      'status.running': '\u0627\u0644\u062d\u0645\u0627\u064a\u0629 \u0646\u0634\u0637\u0629 \u0641\u064a \u0648\u0636\u0639 {mode} \u0639\u0628\u0631 {outbound}.',
      'audit.node_selected': '\u062a\u0645 \u0627\u062e\u062a\u064a\u0627\u0631 \u0639\u0642\u062f\u0629 {outbound}.',
      'audit.mode_switch_confirmed': '\u062a\u0645 \u0627\u0644\u062a\u0628\u062f\u064a\u0644 \u0625\u0644\u0649 \u0648\u0636\u0639 {mode}.',
      'audit.human_preemption': '\u062a\u0645 \u0627\u0633\u062a\u0631\u062f\u0627\u062f {count} \u0645\u0646 \u062a\u0635\u0627\u0631\u064a\u062d AI',
      'audit.temp_rule_added': '\u062a\u0645\u062a \u0625\u0636\u0627\u0641\u0629 \u0642\u0627\u0639\u062f\u0629 \u0645\u0624\u0642\u062a\u0629 ({ttl_secs}s)',
      'err.daemon_unreachable': '\u062a\u0639\u0630\u0631 \u0627\u0644\u0627\u062a\u0635\u0627\u0644 \u0628\u0627\u0644\u062e\u062f\u0645\u0629 \u0627\u0644\u0645\u062d\u0644\u064a\u0629',
      'heal.btn': '\u0625\u0635\u0644\u0627\u062d',
      'heal.btnTitle': '\u0625\u0635\u0644\u0627\u062d \u0627\u062a\u0635\u0627\u0644 \u0627\u0644\u0645\u0648\u0642\u0639 \u0627\u0644\u062d\u0627\u0644\u064a',
      'heal.state.pending_verify': '\u0628\u0627\u0646\u062a\u0638\u0627\u0631 \u0627\u0644\u062a\u062d\u0642\u0642',
      'heal.state.connecting': '\u0641\u062d\u0635',
      'heal.state.healthy_verified': '\u0645\u0648\u062b\u0642',
      'heal.state.captive_portal_auth': '\u0628\u0648\u0627\u0628\u0629 \u062f\u062e\u0648\u0644',
      'heal.state.degraded': '\u0645\u0646\u062e\u0641\u0636',
      'heal.state.failed': '\u0641\u0634\u0644',
      'mesh.rowLabel': 'Remote Mesh',
      'mesh.empty': '\u0644\u0627 \u064a\u0648\u062c\u062f \u0623\u0642\u0631\u0627\u0646',
      'mesh.popoverTitle': '\u0623\u0642\u0631\u0627\u0646 Mesh \u0648\u0639\u0642\u062f\u0629 \u0627\u0644\u062e\u0631\u0648\u062c',
      'mesh.popoverHint': '\u062a\u0648\u062c\u064a\u0647 \u0627\u0644\u062a\u0628\u0648\u064a\u0628 \u0627\u0644\u062d\u0627\u0644\u064a \u0639\u0628\u0631 \u0642\u0631\u064a\u0646 Mesh',
      'mesh.truth.pending_verify': '\u0627\u0646\u062a\u0638\u0627\u0631',
      'mesh.truth.connecting': '\u0627\u062a\u0635\u0627\u0644',
      'mesh.truth.direct_verified': '\u0645\u0628\u0627\u0634\u0631',
      'mesh.truth.relayed_verified': '\u0645\u0631\u062d\u0644',
      'mesh.truth.degraded': '\u0645\u0646\u062e\u0641\u0636',
      'mesh.truth.offline': '\u063a\u064a\u0631 \u0645\u062a\u0635\u0644',
      'mesh.exitTag': '\u0645\u062e\u0631\u062c',
      'mesh.routedVia': '\u062a\u0645 \u062a\u0648\u062c\u064a\u0647 \u0627\u0644\u062a\u0628\u0648\u064a\u0628 \u0639\u0628\u0631 {peer}',
      'liquid.rowLabel': '\u0627\u0644\u0634\u0628\u0643\u0629 \u0627\u0644\u0633\u0627\u0626\u0644\u0629',
      'liquid.kind.local_direct': '\u0645\u0628\u0627\u0634\u0631',
      'liquid.kind.direct_local': '\u0645\u0628\u0627\u0634\u0631',
      'liquid.kind.peer_single_hop_egress': '\u0645\u062e\u0631\u062c \u0642\u0631\u064a\u0646',
      'liquid.kind.peer_multi_hop_cascade': '\u0645\u062a\u0639\u062f\u062f \u0627\u0644\u0642\u0641\u0632\u0627\u062a',
      'liquid.kind.upstream_proxy': '\u0648\u0643\u064a\u0644 \u0639\u0644\u0648\u064a',
      'liquid.kind.pinned_bypass': '\u0645\u062b\u0628\u0651\u062a',
      'liquid.kind.unreachable': '\u063a\u064a\u0631 \u0645\u062a\u0627\u062d',
      'liquid.truth.verified': '\u0645\u0648\u062b\u0642',
      'liquid.truth.degraded': '\u0645\u0646\u062e\u0641\u0636',
      'liquid.truth.unreachable': '\u0645\u062a\u0648\u0642\u0641',
      'liquid.liteFallback': '\u0642\u0631\u0627\u0621\u0629 \u0641\u0642\u0637',
      'liquid.pairBtn': '\u0625\u0642\u0631\u0627\u0646',
      'pair.popoverTitle': '\u0625\u0642\u0631\u0627\u0646 \u0628\u0646\u0642\u0631\u0629 \u0648\u0627\u062d\u062f\u0629',
      'pair.hint': '\u064a\u064f\u062d\u0641\u0638 \u0641\u064a \u0627\u0644\u0630\u0627\u0643\u0631\u0629 \u0641\u0642\u0637 \u0648\u0644\u0627 \u064a\u064f\u0633\u062c\u0651\u0644 \u0623\u0628\u062f\u064b\u0627.',
      'pair.generate': '\u0625\u0646\u0634\u0627\u0621 \u0631\u0645\u0632 \u0625\u0642\u0631\u0627\u0646',
      'pair.regenerate': '\u0625\u0639\u0627\u062f\u0629 \u0625\u0646\u0634\u0627\u0621',
      'pair.copy': '\u0646\u0633\u062e flx://pair',
      'pair.copied': '\u062a\u0645 \u0627\u0644\u0646\u0633\u062e',
      'pair.fingerprint': '\u0627\u0644\u0628\u0635\u0645\u0629',
      'pair.domain': '\u0648\u0633\u0645 \u0627\u0644\u0646\u0637\u0627\u0642',
      'pair.routingTag': '\u0648\u0633\u0645 \u0627\u0644\u062a\u0648\u062c\u064a\u0647',
      'pair.relay': '\u0631\u0627\u0628\u0637 \u0627\u0644\u062a\u0631\u062d\u064a\u0644',
      'pair.domainSep': '\u0645\u0641\u0635\u0648\u0644 \u0627\u0644\u0646\u0637\u0627\u0642',
      'pair.ttl': '\u0627\u0644\u0635\u0644\u0627\u062d\u064a\u0629',
      'pair.liteUnavailable': '\u0627\u0631\u0628\u0637 \u0627\u0644\u062e\u062f\u0645\u0629 \u0627\u0644\u0645\u062d\u0644\u064a\u0629 \u0623\u0648\u0644\u0627\u064b \u0644\u0625\u0646\u0634\u0627\u0621 \u0631\u0645\u0632 \u0627\u0644\u0625\u0642\u0631\u0627\u0646.',
      'pair.ready': '\u062c\u0627\u0647\u0632 \u0641\u064a \u0627\u0644\u0630\u0627\u0643\u0631\u0629',
      'recover.btn': '\u0627\u0633\u062a\u0639\u0627\u062f\u0629',
      'recover.btnTitle': '\u0627\u0633\u062a\u0639\u0627\u062f\u0629 \u0627\u0644\u0634\u0628\u0643\u0629 \u0627\u0644\u0641\u0648\u0631\u064a\u0629',
      'recover.done': '\u062a\u0645 \u062a\u062d\u062f\u064a\u062b \u062a\u062c\u0645\u0639 \u0627\u0644\u0627\u062a\u0635\u0627\u0644\u0627\u062a \u0648 DNS',
      'siteRule.btn': '\u0642\u0627\u0639\u062f\u0629',
      'siteRule.popoverTitle': '\u0642\u0627\u0639\u062f\u0629 \u062a\u0648\u062c\u064a\u0647 \u0627\u0644\u0645\u0648\u0642\u0639',
      'siteRule.hint': '\u0627\u0631\u0628\u0637 \u0647\u0630\u0627 \u0627\u0644\u0646\u0637\u0627\u0642 \u0628\u0645\u0646\u0637\u0642\u0629 \u0623\u0648 \u0627\u062a\u0635\u0627\u0644 \u0645\u0628\u0627\u0634\u0631 \u0628\u0646\u0642\u0631\u0629 \u0648\u0627\u062d\u062f\u0629.',
      'siteRule.us': '\u0623\u0645\u0631\u064a\u0643\u0627 \u0627\u0644\u0623\u0633\u0631\u0639',
      'siteRule.jp': '\u0627\u0644\u064a\u0627\u0628\u0627\u0646 \u0627\u0644\u0623\u0633\u0631\u0639',
      'siteRule.hk': '\u0647\u0648\u0646\u063a \u0643\u0648\u0646\u063a',
      'siteRule.direct': '\u0645\u0628\u0627\u0634\u0631',
      'siteRule.testBtn': '\u0627\u062e\u062a\u0628\u0627\u0631',
      'siteRule.matched': '\u0627\u0644\u0645\u0637\u0627\u0628\u0642\u0629',
      'siteRule.resolved': '\u0627\u0644\u0645\u062e\u0631\u062c',
      'siteRule.failClosed': '\u0644\u0627 \u062a\u0648\u062c\u062f \u0639\u0642\u062f\u0629 \u0645\u062a\u0627\u062d\u0629',
      'siteRule.layerLabel': '\u0627\u0644\u0637\u0628\u0642\u0629',
      'siteRule.layer.anti_self_lockout': '\u062d\u0645\u0627\u064a\u0629 \u0645\u0646\u0639 \u0627\u0644\u0625\u063a\u0644\u0627\u0642',
      'siteRule.layer.node_policy': '\u062d\u0635\u0631\u064a \u0644\u0644\u0639\u0642\u062f\u0629',
      'siteRule.layer.user_rule': '\u0642\u0627\u0639\u062f\u0629 \u062f\u0642\u064a\u0642\u0629',
      'siteRule.layer.global_default': '\u0627\u0644\u0627\u0641\u062a\u0631\u0627\u0636\u064a \u0627\u0644\u0639\u0627\u0645',
      'nodes.infoBadge': '\u0645\u0639\u0644\u0648\u0645\u0629',
      'audit.sub_removed': '\u062a\u0645 \u062d\u0630\u0641 \u0627\u0644\u0627\u0634\u062a\u0631\u0627\u0643 {group} ({count} \u0639\u0642\u062f\u0629)',
      'err.sub_dns_failed': '\u062a\u0639\u0630\u0631 \u062a\u062d\u0644\u064a\u0644 \u0646\u0637\u0627\u0642 \u0627\u0644\u0627\u0634\u062a\u0631\u0627\u0643 {host}',
      'err.sub_fetch_timeout': '\u0627\u0646\u062a\u0647\u062a \u0645\u0647\u0644\u0629 \u062c\u0644\u0628 \u0627\u0644\u0627\u0634\u062a\u0631\u0627\u0643 \u0645\u0646 {host}',
      'err.sub_http_error': '\u0623\u0639\u0627\u062f \u062e\u0627\u062f\u0645 \u0627\u0644\u0627\u0634\u062a\u0631\u0627\u0643 {host} \u062e\u0637\u0623 HTTP {status}',
      'err.sub_ssrf_blocked': '\u062a\u0645 \u062d\u0638\u0631 \u0627\u0644\u0645\u0636\u064a\u0641 {host} \u0644\u0623\u0633\u0628\u0627\u0628 \u0623\u0645\u0646\u064a\u0629',
      'err.sub_fetch_failed': '\u0641\u0634\u0644 \u062c\u0644\u0628 \u0627\u0644\u0627\u0634\u062a\u0631\u0627\u0643 \u0645\u0646 {host}',
      'exit.tabDefault': '\u0627\u0644\u0645\u062e\u0631\u062c \u0627\u0644\u0627\u0641\u062a\u0631\u0627\u0636\u064a',
      'exit.tabGroups': '\u0645\u062c\u0645\u0648\u0639\u0627\u062a \u0627\u0644\u062e\u0631\u0648\u062c',
      'exit.groupsEmpty': '\u0644\u0627 \u062a\u0648\u062c\u062f \u0645\u062c\u0645\u0648\u0639\u0627\u062a \u0645\u062e\u0635\u0635\u0629',
      'exit.bindSite': '\u0631\u0628\u0637 \u0627\u0644\u0645\u0648\u0642\u0639',
      'exit.strictHold': '\u0627\u0644\u062a\u0632\u0627\u0645 \u0635\u0627\u0631\u0645',
      'exit.groupNodes': '{count} \u0639\u0642\u062f',
      'exit.groupSelected': '\u062a\u0645 \u0627\u0644\u062a\u0628\u062f\u064a\u0644 \u0625\u0644\u0649 {name}.',
      'siteRule.customGroups': '\u0645\u062c\u0645\u0648\u0639\u0627\u062a \u0645\u062e\u0635\u0635\u0629'
    },
    'zh-Hant': {
      'status.connected': '已保護',
      'status.standby': '待命',
      'status.lite': '獨立輕模式',
      'status.linked': '守護連動',
      'cta.connect': '開啟保護',
      'cta.disconnect': '暫停保護',
      'mode.rule': '規則',
      'mode.global': '全域',
      'mode.direct': '直連',
      'status.running': '連線保護運行中，目前為{mode}模式，主出口為 {outbound}。',
      'audit.node_selected': '已將主出口切換至 {outbound}。',
      'audit.mode_switch_confirmed': '已切換至{mode}模式。'
    }
  };

  var externalPacks = {};

  function registerLanguagePack(localeCode, dictionary) {
    if (!localeCode || !dictionary || typeof dictionary !== 'object') return false;
    externalPacks[localeCode] = dictionary;
    return true;
  }

  function loadExternalPack(localeCode, url) {
    if (typeof fetch !== 'function' || !url) {
      return Promise.resolve(false);
    }
    return fetch(url)
      .then(function (resp) {
        if (!resp.ok) return null;
        return resp.json();
      })
      .then(function (dict) {
        if (dict && typeof dict === 'object') {
          registerLanguagePack(localeCode, dict);
          return true;
        }
        return false;
      })
      .catch(function () {
        return false;
      });
  }

  function findLanguageEntry(bcp47) {
    var i;
    for (i = 0; i < GLOBAL_LANGUAGES.length; i += 1) {
      if (GLOBAL_LANGUAGES[i][0] === bcp47) {
        return {
          code: GLOBAL_LANGUAGES[i][0],
          endonym: GLOBAL_LANGUAGES[i][1],
          englishName: GLOBAL_LANGUAGES[i][2],
          dir: GLOBAL_LANGUAGES[i][3],
          builtin: GLOBAL_LANGUAGES[i][4]
        };
      }
    }
    return null;
  }

  function detectSystemLocale() {
    var nav = (typeof navigator !== 'undefined' && (navigator.language || (navigator.languages && navigator.languages[0]))) || 'zh-Hans';
    var lower = String(nav).toLowerCase();
    if (lower.indexOf('zh') === 0) {
      if (lower.indexOf('tw') !== -1 || lower.indexOf('hk') !== -1 || lower.indexOf('hant') !== -1) {
        return 'zh-Hant';
      }
      return 'zh-Hans';
    }
    if (lower.indexOf('ja') === 0) return 'ja';
    if (lower.indexOf('de') === 0) return 'de';
    if (lower.indexOf('ar') === 0) return 'ar';
    if (lower.indexOf('en') === 0) return 'en';
    var base = lower.split('-')[0];
    var i;
    for (i = 0; i < GLOBAL_LANGUAGES.length; i += 1) {
      if (GLOBAL_LANGUAGES[i][0].toLowerCase() === lower || GLOBAL_LANGUAGES[i][0].toLowerCase() === base) {
        return GLOBAL_LANGUAGES[i][0];
      }
    }
    return 'en';
  }

  function resolveCatalogLocale(requested) {
    var target = requested === 'system' ? detectSystemLocale() : String(requested || 'en');
    if (externalPacks[target] || DICTS[target]) return target;
    if (target === 'zh-Hant') return 'zh-Hans';
    var prefix = target.split('-')[0];
    if (externalPacks[prefix] || DICTS[prefix]) return prefix;
    return 'en';
  }

  function resolveDirection(requested, explicitDir) {
    if (explicitDir === 'rtl' || explicitDir === 'ltr') return explicitDir;
    var actual = requested === 'system' ? detectSystemLocale() : requested;
    var entry = findLanguageEntry(actual);
    return entry ? entry.dir : 'ltr';
  }

  function interpolate(template, params) {
    if (!params) return String(template || '');
    return String(template || '').replace(/\{([a-zA-Z0-9_]+)\}/g, function (match, key) {
      if (Object.prototype.hasOwnProperty.call(params, key) && params[key] !== undefined && params[key] !== null) {
        return String(params[key]);
      }
      return match;
    });
  }

  function t(locale, key, params) {
    var cat = resolveCatalogLocale(locale);
    var dict = externalPacks[cat] || DICTS[cat] || DICTS.en;
    var raw;
    if (Object.prototype.hasOwnProperty.call(dict, key)) {
      raw = dict[key];
    } else if (cat === 'zh-Hant' && Object.prototype.hasOwnProperty.call(DICTS['zh-Hans'], key)) {
      raw = DICTS['zh-Hans'][key];
    } else if (Object.prototype.hasOwnProperty.call(DICTS.en, key)) {
      raw = DICTS.en[key];
    } else {
      raw = key;
    }
    return interpolate(raw, params);
  }

  function localizeKnownParams(uiCat, params) {
    if (!params || typeof params !== 'object') return params;
    if (params.mode === 'rule' || params.mode === 'global' || params.mode === 'direct') {
      var copy = Object.assign({}, params);
      copy.mode = t(uiCat, 'mode.' + params.mode);
      return copy;
    }
    return params;
  }

  /*
   * Dual-Layer Kernel Envelope Renderer:
   * Supports BOTH flx-daemon native ResponseEnvelope (`message: string, message_key, params, active_locale`)
   * AND Triplet format (`message: { key, params, localized }`).
   * Invariant: when active_locale matches UI locale, backend localized text is rendered verbatim.
   */
  function renderTriplet(triplet, activeLocale, envelopeLocale, fallbackKey, fallbackParams) {
    var uiCat = resolveCatalogLocale(activeLocale);
    var localeMatches = !envelopeLocale || resolveCatalogLocale(envelopeLocale) === uiCat;
    var locFallbackParams = localizeKnownParams(uiCat, fallbackParams);

    if (typeof triplet === 'string' && triplet.length > 0) {
      if (localeMatches) {
        return triplet;
      }
      if (fallbackKey) {
        return t(uiCat, fallbackKey, locFallbackParams);
      }
      return triplet;
    }
    if (triplet && typeof triplet === 'object') {
      var hasLoc = typeof triplet.localized === 'string' && triplet.localized.length > 0;
      if (hasLoc && localeMatches) {
        return triplet.localized;
      }
      if (triplet.key) {
        return t(uiCat, triplet.key, localizeKnownParams(uiCat, triplet.params || fallbackParams));
      }
      if (hasLoc) {
        return triplet.localized;
      }
    }
    if (fallbackKey) {
      return t(uiCat, fallbackKey, locFallbackParams);
    }
    return '';
  }

  function renderEnvelopeMessage(envelope, activeLocale) {
    if (!envelope || typeof envelope !== 'object') return '';
    return renderTriplet(
      envelope.message,
      activeLocale,
      envelope.active_locale,
      envelope.message_key,
      envelope.params
    );
  }

  function renderEnvelopeNextAction(envelope, activeLocale) {
    if (!envelope || !envelope.next_action) return '';
    return renderTriplet(envelope.next_action, activeLocale, envelope.active_locale);
  }

  function searchLanguages(query) {
    var q = String(query || '').trim().toLowerCase();
    var out = [];
    var i;
    for (i = 0; i < GLOBAL_LANGUAGES.length; i += 1) {
      var row = GLOBAL_LANGUAGES[i];
      if (!q ||
          row[0].toLowerCase().indexOf(q) !== -1 ||
          row[1].toLowerCase().indexOf(q) !== -1 ||
          row[2].toLowerCase().indexOf(q) !== -1) {
        out.push({
          code: row[0],
          endonym: row[1],
          englishName: row[2],
          dir: row[3],
          builtin: row[4]
        });
      }
    }
    return out;
  }

  var api = {
    GLOBAL_LANGUAGES: GLOBAL_LANGUAGES,
    BUILTIN_LOCALES: ['zh-Hans', 'en', 'ja', 'de', 'ar'],
    registerLanguagePack: registerLanguagePack,
    loadExternalPack: loadExternalPack,
    findLanguageEntry: findLanguageEntry,
    detectSystemLocale: detectSystemLocale,
    resolveCatalogLocale: resolveCatalogLocale,
    resolveDirection: resolveDirection,
    t: t,
    renderTriplet: renderTriplet,
    renderEnvelopeMessage: renderEnvelopeMessage,
    renderEnvelopeNextAction: renderEnvelopeNextAction,
    searchLanguages: searchLanguages
  };

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api;
  }
  root.FlxExtI18n = api;
})(typeof window !== 'undefined' ? window : globalThis);
