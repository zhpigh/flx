/*
 * flx Global All-Language Registry, Live Dictionaries (zh-Hans, en, ja, de, ar),
 * Anti-Lost Endonym Search, and Dual-Layer Kernel Envelope / Triplet Renderer.
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (global) {
  'use strict';

  /*
   * Compact global registry: [bcp47, native_endonym, english_name, dir, builtin]
   * Native endonyms are NEVER translated so users can never get lost after switching scripts.
   */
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
      'app.tagline': '人机共用网络基础设施',
      'status.connected': '已保护',
      'status.standby': '待命',
      'cta.connect': '立即连接',
      'cta.disconnect': '断开连接',
      'mode.smart': '智能',
      'mode.global': '全局',
      'mode.direct': '直连',
      'mode.label': '路由模式',
      'nav.overview': '概览',
      'nav.nodes': '节点',
      'nav.route': '诊断',
      'nav.leases': 'AI 租约',
      'nav.preferences': '偏好设置',
      'nav.inspector': '检查器',
      'row.exit': '当前出口',
      'row.quality': '链路质量',
      'row.leases': 'AI 临时租约',
      'row.routeVerdict': '最近路由判定',
      'row.switchExit': '切换出口',
      'row.inspect': '查看',
      'row.openDiagnostics': '单地址诊断',
      'quality.loss': '零丢包',
      'quality.stable': '稳定直连',
      'leases.none': '当前无活跃租约',
      'leases.activeCount': '{count} 个隔离代理端口运行中',
      'leases.preempt': '抢占并回滚',
      'leases.preemptShort': '抢占',
      'leases.restoreDemo': '恢复示例租约',
      'leases.clearDemo': '切至空态',
      'leases.portLabel': '隔离代理端口',
      'leases.scopeLabel': '作用域',
      'leases.ttlLabel': '剩余租期',
      'leases.boundExit': '绑定出口',
      'nodes.searchPlaceholder': '筛选地区或节点名称',
      'nodes.advanced': '高级工程参数',
      'nodes.autoSaveHint': '所有设置即时生效',
      'nodes.mtu': '接口 MTU',
      'nodes.doh': '加密 DNS 解析器',
      'nodes.fakeIp': '虚拟地址池网段',
      'nodes.multiplex': '多路复用并发',
      'nodes.ipv6': '双栈路由支持',
      'route.urlLabel': '目标地址或域名',
      'route.profileLabel': '探测策略',
      'route.run': '执行诊断',
      'route.profileDefault': '真实链路探测',
      'route.profileBypass': '规则预演对比',
      'route.profileAiPort': '经由 AI 隔离端口探测',
      'route.stage.dns': 'DNS 解析',
      'route.stage.rule': '规则匹配',
      'route.stage.node': '出口节点',
      'route.stage.handshake': '握手连通',
      'route.nextAction': '建议动作',
      'theme.label': '外观主题',
      'theme.system': '系统',
      'theme.light': '浅色',
      'theme.dark': '深色',
      'theme.midnight': '深海蓝',
      'theme.warm-paper': '暖纸',
      'theme.high-contrast': '高对比',
      'theme.desc.system': '自动跟随系统明暗',
      'theme.desc.light': '清爽工作室亮白',
      'theme.desc.dark': '线性曜石黑',
      'theme.desc.midnight': '深海石墨蓝调',
      'theme.desc.warm-paper': '温暖护眼纸质调',
      'theme.desc.high-contrast': '无障碍超高对比',
      'lang.label': '界面语言',
      'lang.followSystem': '跟随系统（{detected}）',
      'lang.searchPlaceholder': '搜索母语名称、英文名或代码',
      'lang.builtinTag': '内置',
      'lang.onDemandTag': '按需包',
      'lang.fallbackNotice': '已启用外部语言包索引，当前按回退链渲染',
      'prefs.title': '偏好设置',
      'prefs.subtitle': '消费级选项即时自动保存，无需手动提交。',
      'prefs.close': '关闭',
      'prefs.dnsMode': '默认解析策略',
      'prefs.dnsAuto': '自适应加密解析',
      'prefs.dnsSystem': '系统默认解析',
      'prefs.leasePolicy': 'AI 代理租约上限',
      'prefs.lease15': '单次最长 15 分钟',
      'prefs.lease30': '单次最长 30 分钟',
      'prefs.leaseStrict': '每次需人工确认',
      'prefs.launchAtLogin': '开机自动静默启动',
      'prefs.allowLan': '允许局域网设备接入',
      'studio.formFactor': '终端形态',
      'studio.theme': '主题',
      'studio.language': '语言',
      'studio.leases': 'AI 租约',
      'ff.desktop': '桌面端',
      'ff.mobile': '移动端',
      'ff.tv': '电视 10-foot',
      'ff.router-compact': '路由器 800px',
      'ff.extension': '扩展 360px',
      'ext.currentTab': '当前标签页',
      'tv.dpadHint': '方向键移动焦点，回车键触发操作',
      'tv.exitsTitle': '快捷出口节点',
      'city.tokyo': '东京',
      'city.singapore': '新加坡',
      'city.sanjose': '圣何塞',
      'city.frankfurt': '法兰克福',
      'city.hongkong': '香港',
      'city.amsterdam': '阿姆斯特丹',
      'cap.ai4k': 'AI 与 4K',
      'cap.lowJitter': '低抖动',
      'cap.aiDirect': 'AI 专线',
      'cap.euCore': '欧洲骨干',
      'diag.verdict.ok': '已通过 {node} 稳定直达 {host}（{rtt} ms）',
      'diag.verdict.direct': '规则命中直连，本地直接访问 {host}（{rtt} ms）',
      'diag.action.healthy': '链路健康，无需干预',
      'diag.action.review': '如需强制代理，可在上方切换至全局模式',
      'lease.preempted': '已立即抢占代理 {agent} 的临时租约，端口 {port} 已回收并恢复人工路由策略',
      'lease.preemptedAction': '人工策略已全面接管',
      'lease.activeMsg': '代理 {agent} 正通过隔离端口 {port} 借用 {node} 路由',
      'lease.activeAction': '可随时一键抢占并回滚至人工策略',
      'stage.dnsDetail': '加密解析命中缓存，返回 {ip}',
      'stage.ruleDetail': '命中策略组 {rule}',
      'stage.nodeDetail': '选定 {node}（{proto}）',
      'stage.handshakeDetail': '加密握手成功，总计 {rtt} ms'
    },
    'en': {
      'app.tagline': 'Shared Human & AI Network Infrastructure',
      'status.connected': 'Protected',
      'status.standby': 'Standby',
      'cta.connect': 'Connect',
      'cta.disconnect': 'Disconnect',
      'mode.smart': 'Smart',
      'mode.global': 'Global',
      'mode.direct': 'Direct',
      'mode.label': 'Routing Mode',
      'nav.overview': 'Overview',
      'nav.nodes': 'Nodes',
      'nav.route': 'Route',
      'nav.leases': 'AI Leases',
      'nav.preferences': 'Preferences',
      'nav.inspector': 'Inspector',
      'row.exit': 'Active Exit',
      'row.quality': 'Link Quality',
      'row.leases': 'AI Temporary Leases',
      'row.routeVerdict': 'Latest Route Verdict',
      'row.switchExit': 'Switch Exit',
      'row.inspect': 'Inspect',
      'row.openDiagnostics': 'Diagnose URL',
      'quality.loss': '0% loss',
      'quality.stable': 'Stable relay',
      'leases.none': 'None active',
      'leases.activeCount': '{count} isolated proxy ports active',
      'leases.preempt': 'Preempt & Rollback',
      'leases.preemptShort': 'Preempt',
      'leases.restoreDemo': 'Restore Sample Lease',
      'leases.clearDemo': 'Empty State',
      'leases.portLabel': 'Isolated Port',
      'leases.scopeLabel': 'Scope',
      'leases.ttlLabel': 'Remaining TTL',
      'leases.boundExit': 'Bound Exit',
      'nodes.searchPlaceholder': 'Filter region or exit node',
      'nodes.advanced': 'Advanced Engineering',
      'nodes.autoSaveHint': 'All changes apply immediately',
      'nodes.mtu': 'Interface MTU',
      'nodes.doh': 'Encrypted DNS Resolver',
      'nodes.fakeIp': 'FakeIP Subnet',
      'nodes.multiplex': 'Multiplex Streams',
      'nodes.ipv6': 'Dual-Stack IPv6',
      'route.urlLabel': 'Target Host or URL',
      'route.profileLabel': 'Probe Profile',
      'route.run': 'Run Probe',
      'route.profileDefault': 'Live Path Probe',
      'route.profileBypass': 'Policy Dry-Run',
      'route.profileAiPort': 'Via AI Isolated Port',
      'route.stage.dns': 'DNS Lookup',
      'route.stage.rule': 'Rule Match',
      'route.stage.node': 'Exit Relay',
      'route.stage.handshake': 'Handshake',
      'route.nextAction': 'Next Action',
      'theme.label': 'Appearance',
      'theme.system': 'System',
      'theme.light': 'Light',
      'theme.dark': 'Dark',
      'theme.midnight': 'Midnight',
      'theme.warm-paper': 'Warm Paper',
      'theme.high-contrast': 'High Contrast',
      'theme.desc.system': 'Follow OS appearance',
      'theme.desc.light': 'Crisp studio daylight',
      'theme.desc.dark': 'Neutral obsidian dark',
      'theme.desc.midnight': 'Deep oceanic slate blue',
      'theme.desc.warm-paper': 'Warm low-glare alabaster',
      'theme.desc.high-contrast': 'WCAG AAA ultra contrast',
      'lang.label': 'Language',
      'lang.followSystem': 'Follow System ({detected})',
      'lang.searchPlaceholder': 'Search endonym, English name, or code',
      'lang.builtinTag': 'Built-in',
      'lang.onDemandTag': 'On-demand',
      'lang.fallbackNotice': 'External pack indexed; rendered via fallback chain',
      'prefs.title': 'Preferences',
      'prefs.subtitle': 'Consumer settings save automatically without confirmation.',
      'prefs.close': 'Close',
      'prefs.dnsMode': 'Default DNS Policy',
      'prefs.dnsAuto': 'Adaptive Encrypted DNS',
      'prefs.dnsSystem': 'System Resolver',
      'prefs.leasePolicy': 'AI Lease TTL Cap',
      'prefs.lease15': 'Up to 15 minutes',
      'prefs.lease30': 'Up to 30 minutes',
      'prefs.leaseStrict': 'Require manual approval',
      'prefs.launchAtLogin': 'Start silently at login',
      'prefs.allowLan': 'Allow LAN clients',
      'studio.formFactor': 'Form Factor',
      'studio.theme': 'Theme',
      'studio.language': 'Language',
      'studio.leases': 'AI Lease',
      'ff.desktop': 'Desktop',
      'ff.mobile': 'Mobile',
      'ff.tv': 'TV 10-foot',
      'ff.router-compact': 'Router 800px',
      'ff.extension': 'Extension 360px',
      'ext.currentTab': 'Active Tab',
      'tv.dpadHint': 'Use arrow keys to move focus, Enter to select',
      'tv.exitsTitle': 'Quick Exit Relays',
      'city.tokyo': 'Tokyo',
      'city.singapore': 'Singapore',
      'city.sanjose': 'San Jose',
      'city.frankfurt': 'Frankfurt',
      'city.hongkong': 'Hong Kong',
      'city.amsterdam': 'Amsterdam',
      'cap.ai4k': 'AI & 4K',
      'cap.lowJitter': 'Low Jitter',
      'cap.aiDirect': 'AI Express',
      'cap.euCore': 'EU Core',
      'diag.verdict.ok': 'Reached {host} cleanly via {node} ({rtt} ms)',
      'diag.verdict.direct': 'Bypassed proxy; reached {host} directly ({rtt} ms)',
      'diag.action.healthy': 'Path is healthy; no intervention required',
      'diag.action.review': 'Switch to Global mode above to force tunnel routing',
      'lease.preempted': 'Preempted lease for {agent}; closed {port} and restored human routing policy',
      'lease.preemptedAction': 'Human routing policy is fully active',
      'lease.activeMsg': 'Agent {agent} is leasing {node} via isolated port {port}',
      'lease.activeAction': 'Preempt at any time to roll back immediately',
      'stage.dnsDetail': 'Encrypted cache hit, resolved {ip}',
      'stage.ruleDetail': 'Matched policy group {rule}',
      'stage.nodeDetail': 'Selected {node} ({proto})',
      'stage.handshakeDetail': 'Encrypted handshake verified in {rtt} ms'
    },
    'ja': {
      'app.tagline': '人とAIが共有するネットワーク基盤',
      'status.connected': '保護中',
      'status.standby': '待機中',
      'cta.connect': '接続する',
      'cta.disconnect': '切断する',
      'mode.smart': 'スマート',
      'mode.global': 'グローバル',
      'mode.direct': '直接',
      'mode.label': 'ルーティングモード',
      'nav.overview': '概要',
      'nav.nodes': 'ノード',
      'nav.route': '診断',
      'nav.leases': 'AIリース',
      'nav.preferences': '環境設定',
      'nav.inspector': 'インスペクタ',
      'row.exit': '現在の出口',
      'row.quality': '回線品質',
      'row.leases': 'AI一時リース',
      'row.routeVerdict': '最新の経路判定',
      'row.switchExit': '出口を切替',
      'row.inspect': '詳細',
      'row.openDiagnostics': 'URL診断',
      'quality.loss': '損失 0%',
      'quality.stable': '安定リレー',
      'leases.none': '稼働中のリースなし',
      'leases.activeCount': '{count} 件の分離ポートが稼働中',
      'leases.preempt': '奪取して復元',
      'leases.preemptShort': '奪取',
      'leases.restoreDemo': 'サンプル復元',
      'leases.clearDemo': '空状態',
      'leases.portLabel': '分離プロキシポート',
      'leases.scopeLabel': '適用範囲',
      'leases.ttlLabel': '残り時間',
      'leases.boundExit': '割当出口',
      'nodes.searchPlaceholder': '地域またはノード名で絞り込み',
      'nodes.advanced': '高度な詳細設定',
      'nodes.autoSaveHint': '変更は即座に自動保存されます',
      'nodes.mtu': 'インターフェース MTU',
      'nodes.doh': '暗号化 DNS リゾルバ',
      'nodes.fakeIp': '仮想アドレス帯',
      'nodes.multiplex': '多重化ストリーム',
      'nodes.ipv6': 'デュアルスタック IPv6',
      'route.urlLabel': '対象ホストまたは URL',
      'route.profileLabel': '診断プロファイル',
      'route.run': '診断を実行',
      'route.profileDefault': '実経路プローブ',
      'route.profileBypass': 'ルール比較検証',
      'route.profileAiPort': 'AI分離ポート経由',
      'route.stage.dns': 'DNS 解決',
      'route.stage.rule': 'ルール照合',
      'route.stage.node': '出口ノード',
      'route.stage.handshake': 'ハンドシェイク',
      'route.nextAction': '推奨アクション',
      'theme.label': '外観テーマ',
      'theme.system': 'システム',
      'theme.light': 'ライト',
      'theme.dark': 'ダーク',
      'theme.midnight': 'ミッドナイト',
      'theme.warm-paper': 'ウォーム紙',
      'theme.high-contrast': '高コントラスト',
      'theme.desc.system': 'OS 外観に自動追従',
      'theme.desc.light': 'クリアなライト表示',
      'theme.desc.dark': '低反射オブシディアン',
      'theme.desc.midnight': '深海スレートブルー',
      'theme.desc.warm-paper': '目に優しい紙面調',
      'theme.desc.high-contrast': '超高コントラスト表示',
      'lang.label': '表示言語',
      'lang.followSystem': 'システムに合わせる（{detected}）',
      'lang.searchPlaceholder': '現地語名・英語名・コードで検索',
      'lang.builtinTag': '内蔵',
      'lang.onDemandTag': 'オンデマンド',
      'lang.fallbackNotice': '外部パック参照中（フォールバック適用）',
      'prefs.title': '環境設定',
      'prefs.subtitle': 'すべての設定は保存ボタンなしで即時反映されます。',
      'prefs.close': '閉じる',
      'prefs.dnsMode': '既定 DNS ポリシー',
      'prefs.dnsAuto': '自動暗号化 DNS',
      'prefs.dnsSystem': 'システム既定',
      'prefs.leasePolicy': 'AIリース上限時間',
      'prefs.lease15': '最大 15 分',
      'prefs.lease30': '最大 30 分',
      'prefs.leaseStrict': '都度手動承認',
      'prefs.launchAtLogin': 'ログイン時に静かに起動',
      'prefs.allowLan': 'LAN 内デバイスを許可',
      'studio.formFactor': '端末形態',
      'studio.theme': 'テーマ',
      'studio.language': '言語',
      'studio.leases': 'AIリース',
      'ff.desktop': 'デスクトップ',
      'ff.mobile': 'モバイル',
      'ff.tv': 'TV 10-foot',
      'ff.router-compact': 'ルーター 800px',
      'ff.extension': '拡張機能 360px',
      'ext.currentTab': '現在のタブ',
      'tv.dpadHint': '方向キーで移動、決定キーで操作',
      'tv.exitsTitle': 'クイック出口ノード',
      'city.tokyo': '東京',
      'city.singapore': 'シンガポール',
      'city.sanjose': 'サンノゼ',
      'city.frankfurt': 'フランクフルト',
      'city.hongkong': '香港',
      'city.amsterdam': 'アムステルダム',
      'cap.ai4k': 'AI & 4K',
      'cap.lowJitter': '低ジッター',
      'cap.aiDirect': 'AI 専用',
      'cap.euCore': '欧州基幹',
      'diag.verdict.ok': '{node} 経由で {host} へ安定到達（{rtt} ms）',
      'diag.verdict.direct': '直接ルールに一致し {host} へ到達（{rtt} ms）',
      'diag.action.healthy': '経路は正常です。操作は不要です',
      'diag.action.review': '強制経由する場合はグローバルへ切替えてください',
      'lease.preempted': '{agent} の一時リースを即時奪取し {port} を回収しました',
      'lease.preemptedAction': '人間側のルーティング方針を復元しました',
      'lease.activeMsg': '{agent} が分離ポート {port} で {node} を借用中',
      'lease.activeAction': 'いつでもワンクリックで奪取・復元できます',
      'stage.dnsDetail': '暗号化キャッシュ一致、{ip} を解決',
      'stage.ruleDetail': 'ポリシー {rule} に一致',
      'stage.nodeDetail': '{node}（{proto}）を選択',
      'stage.handshakeDetail': '暗号化ハンドシェイク完了（{rtt} ms）'
    },
    'de': {
      'app.tagline': 'Gemeinsame Netzwerkinfrastruktur',
      'status.connected': 'Gesch\u00fctzt',
      'status.standby': 'Bereitschaft',
      'cta.connect': 'Verbinden',
      'cta.disconnect': 'Trennen',
      'mode.smart': 'Regeln',
      'mode.global': 'Global',
      'mode.direct': 'Direkt',
      'mode.label': 'Weiterleitungsmodus',
      'nav.overview': '\u00dcbersicht',
      'nav.nodes': 'Knoten',
      'nav.route': 'Diagnose',
      'nav.leases': 'KI-Leases',
      'nav.preferences': 'Einstellungen',
      'nav.inspector': 'Inspektor',
      'row.exit': 'Ausgangsknoten',
      'row.quality': 'Verbindungsqualit\u00e4t',
      'row.leases': 'Tempor\u00e4re KI-Freigaben',
      'row.routeVerdict': 'Letzte Pfadpr\u00fcfung',
      'row.switchExit': 'Wechseln',
      'row.inspect': 'Pr\u00fcfen',
      'row.openDiagnostics': 'URL pr\u00fcfen',
      'quality.loss': '0% Verlust',
      'quality.stable': 'Stabile Verbindung',
      'leases.none': 'Keine aktiven Freigaben',
      'leases.activeCount': '{count} isolierte Proxy-Ports aktiv',
      'leases.preempt': 'Sofort widerrufen',
      'leases.preemptShort': 'Widerrufen',
      'leases.restoreDemo': 'Beispiel wiederherstellen',
      'leases.clearDemo': 'Leerzustand',
      'leases.portLabel': 'Isolierter Proxy-Port',
      'leases.scopeLabel': 'Geltungsbereich',
      'leases.ttlLabel': 'Restlaufzeit',
      'leases.boundExit': 'Zugeordneter Knoten',
      'nodes.searchPlaceholder': 'Region oder Knoten filtern',
      'nodes.advanced': 'Erweiterte Netzwerkparameter',
      'nodes.autoSaveHint': 'Alle \u00c4nderungen werden sofort gespeichert',
      'nodes.mtu': 'Schnittstellen-MTU',
      'nodes.doh': 'Verschl\u00fcsselter DNS-Server',
      'nodes.fakeIp': 'Virtueller Adressbereich',
      'nodes.multiplex': 'Multiplex-Verbindungen',
      'nodes.ipv6': 'Dual-Stack-Unterst\u00fctzung',
      'route.urlLabel': 'Zieladresse oder Dom\u00e4ne',
      'route.profileLabel': 'Diagnoseprofil',
      'route.run': 'Pr\u00fcfen',
      'route.profileDefault': 'Echtzeit-Pfadanalyse',
      'route.profileBypass': 'Regelwerk-Vorpr\u00fcfung',
      'route.profileAiPort': '\u00dcber KI-Isolationsport',
      'route.stage.dns': 'DNS-Aufl\u00f6sung',
      'route.stage.rule': 'Regelzuordnung',
      'route.stage.node': 'Ausgangsknoten',
      'route.stage.handshake': 'Verbindungsaufbau',
      'route.nextAction': 'Empfohlene Ma\u00dfnahme',
      'theme.label': 'Erscheinungsbild',
      'theme.system': 'System',
      'theme.light': 'Hell',
      'theme.dark': 'Dunkel',
      'theme.midnight': 'Mitternacht',
      'theme.warm-paper': 'Warmpapier',
      'theme.high-contrast': 'Kontrast',
      'theme.desc.system': 'Folgt dem Betriebssystem',
      'theme.desc.light': 'Klares Tageslicht',
      'theme.desc.dark': 'Neutrales Obsidian',
      'theme.desc.midnight': 'Tiefes Schieferblau',
      'theme.desc.warm-paper': 'Blendfreies Lesepapier',
      'theme.desc.high-contrast': 'Barrierefreier Hochkontrast',
      'lang.label': 'Anzeigesprache',
      'lang.followSystem': 'Systemsprache ({detected})',
      'lang.searchPlaceholder': 'Eigenname, Englisch oder Code suchen',
      'lang.builtinTag': 'Integriert',
      'lang.onDemandTag': 'Nachladbar',
      'lang.fallbackNotice': 'Externes Sprachpaket registriert; Fallback aktiv',
      'prefs.title': 'Systemeinstellungen',
      'prefs.subtitle': 'Alle Benutzereinstellungen werden automatisch gesichert.',
      'prefs.close': 'Schlie\u00dfen',
      'prefs.dnsMode': 'Standard-DNS-Richtlinie',
      'prefs.dnsAuto': 'Adaptives verschl\u00fcsseltes DNS',
      'prefs.dnsSystem': 'Systemaufl\u00f6sung',
      'prefs.leasePolicy': 'KI-Freigabe-Zeitlimit',
      'prefs.lease15': 'Maximal 15 Minuten',
      'prefs.lease30': 'Maximal 30 Minuten',
      'prefs.leaseStrict': 'Manuelle Best\u00e4tigung',
      'prefs.launchAtLogin': 'Beim Anmelden im Hintergrund starten',
      'prefs.allowLan': 'Lokale Netzwerkger\u00e4te zulassen',
      'studio.formFactor': 'Ger\u00e4teklasse',
      'studio.theme': 'Design',
      'studio.language': 'Sprache',
      'studio.leases': 'KI-Lease',
      'ff.desktop': 'Desktop',
      'ff.mobile': 'Mobil',
      'ff.tv': 'TV 10-foot',
      'ff.router-compact': 'Router 800px',
      'ff.extension': 'Erweiterung 360px',
      'ext.currentTab': 'Aktiver Tab',
      'tv.dpadHint': 'Pfeiltasten zum Navigieren, Eingabetaste zum Ausw\u00e4hlen',
      'tv.exitsTitle': 'Schnellauswahl Ausgangsknoten',
      'city.tokyo': 'Tokio',
      'city.singapore': 'Singapur',
      'city.sanjose': 'San Jose',
      'city.frankfurt': 'Frankfurt',
      'city.hongkong': 'Hongkong',
      'city.amsterdam': 'Amsterdam',
      'cap.ai4k': 'AI & 4K',
      'cap.lowJitter': 'Geringer Jitter',
      'cap.aiDirect': 'KI-Direkt',
      'cap.euCore': 'EU-Kernnetz',
      'diag.verdict.ok': '{host} stabil \u00fcber {node} erreicht ({rtt} ms)',
      'diag.verdict.direct': 'Regel umgangen; {host} direkt erreicht ({rtt} ms)',
      'diag.action.healthy': 'Verbindung stabil; kein Eingriff erforderlich',
      'diag.action.review': 'F\u00fcr erzwungenes Routing oben Global w\u00e4hlen',
      'lease.preempted': 'Freigabe f\u00fcr {agent} widerrufen; {port} geschlossen und Richtlinie wiederhergestellt',
      'lease.preemptedAction': 'Benutzerrichtlinie vollst\u00e4ndig wiederhergestellt',
      'lease.activeMsg': 'Agent {agent} nutzt {node} \u00fcber isolierten Port {port}',
      'lease.activeAction': 'Jederzeit mit einem Klick widerrufbar',
      'stage.dnsDetail': 'Verschl\u00fcsselter Cache-Treffer: {ip}',
      'stage.ruleDetail': 'Richtliniengruppe {rule} angewendet',
      'stage.nodeDetail': '{node} ({proto}) ausgew\u00e4hlt',
      'stage.handshakeDetail': 'Handshake in {rtt} ms best\u00e4tigt'
    },
    'ar': {
      'app.tagline': '\u0628\u0646\u064a\u0629 \u0634\u0628\u0643\u064a\u0629 \u0645\u0634\u062a\u0631\u0643\u0629 \u0644\u0644\u0625\u0646\u0633\u0627\u0646 \u0648\u0627\u0644\u0630\u0643\u0627\u0621 \u0627\u0644\u0627\u0635\u0637\u0646\u0627\u0639\u064a',
      'status.connected': '\u0645\u062d\u0645\u064a',
      'status.standby': '\u0641\u064a \u0627\u0644\u0627\u0646\u062a\u0638\u0627\u0631',
      'cta.connect': '\u0627\u062a\u0635\u0627\u0644',
      'cta.disconnect': '\u0642\u0637\u0639 \u0627\u0644\u0627\u062a\u0635\u0627\u0644',
      'mode.smart': '\u0630\u0643\u064a',
      'mode.global': '\u0634\u0627\u0645\u0644',
      'mode.direct': '\u0645\u0628\u0627\u0634\u0631',
      'mode.label': '\u0648\u0636\u0639 \u0627\u0644\u062a\u0648\u062c\u064a\u0647',
      'nav.overview': '\u0646\u0638\u0631\u0629 \u0639\u0627\u0645\u0629',
      'nav.nodes': '\u0627\u0644\u0639\u0642\u062f',
      'nav.route': '\u0627\u0644\u062a\u0634\u062e\u064a\u0635',
      'nav.leases': '\u0639\u0642\u0648\u062f AI',
      'nav.preferences': '\u0627\u0644\u062a\u0641\u0636\u064a\u0644\u0627\u062a',
      'nav.inspector': '\u0627\u0644\u0641\u0627\u062d\u0635',
      'row.exit': '\u0639\u0642\u062f\u0629 \u0627\u0644\u062e\u0631\u0648\u062c',
      'row.quality': '\u062c\u0648\u062f\u0629 \u0627\u0644\u0631\u0627\u0628\u0637',
      'row.leases': '\u062a\u0635\u0627\u0631\u064a\u062d AI \u0627\u0644\u0645\u0624\u0642\u062a\u0629',
      'row.routeVerdict': '\u0622\u062e\u0631 \u0641\u062d\u0635 \u0644\u0644\u0645\u0633\u0627\u0631',
      'row.switchExit': '\u062a\u0628\u062f\u064a\u0644',
      'row.inspect': '\u0639\u0631\u0636',
      'row.openDiagnostics': '\u0641\u062d\u0635 \u0631\u0627\u0628\u0637',
      'quality.loss': '\u0641\u0642\u062f 0%',
      'quality.stable': '\u0627\u062a\u0635\u0627\u0644 \u0645\u0633\u062a\u0642\u0631',
      'leases.none': '\u0644\u0627 \u062a\u0648\u062c\u062f \u062a\u0635\u0627\u0631\u064a\u062d \u0646\u0634\u0637\u0629',
      'leases.activeCount': '{count} \u0645\u0646\u0627\u0641\u0630 \u0645\u0639\u0632\u0648\u0644\u0629 \u0646\u0634\u0637\u0629',
      'leases.preempt': '\u0627\u0633\u062a\u0631\u062f\u0627\u062f \u0648\u062a\u0631\u0627\u062c\u0639',
      'leases.preemptShort': '\u0627\u0633\u062a\u0631\u062f\u0627\u062f',
      'leases.restoreDemo': '\u0627\u0633\u062a\u0639\u0627\u062f\u0629 \u0645\u062b\u0627\u0644',
      'leases.clearDemo': '\u062d\u0627\u0644\u0629 \u0641\u0627\u0631\u063a\u0629',
      'leases.portLabel': '\u0645\u0646\u0641\u0630 \u0645\u0639\u0632\u0648\u0644',
      'leases.scopeLabel': '\u0627\u0644\u0646\u0637\u0627\u0642',
      'leases.ttlLabel': '\u0627\u0644\u0648\u0642\u062a \u0627\u0644\u0645\u062a\u0628\u0642\u064a',
      'leases.boundExit': '\u0627\u0644\u0639\u0642\u062f\u0629 \u0627\u0644\u0645\u0631\u062a\u0628\u0637\u0629',
      'nodes.searchPlaceholder': '\u062a\u0635\u0641\u064a\u0629 \u0627\u0644\u0645\u0646\u0637\u0642\u0629 \u0623\u0648 \u0627\u0644\u0639\u0642\u062f\u0629',
      'nodes.advanced': '\u0625\u0639\u062f\u0627\u062f\u0627\u062a \u0647\u0646\u062f\u0633\u064a\u0629 \u0645\u062a\u0642\u062f\u0645\u0629',
      'nodes.autoSaveHint': '\u062a\u064f\u062d\u0641\u0638 \u0627\u0644\u062a\u063a\u064a\u064a\u0631\u0627\u062a \u062a\u0644\u0642\u0627\u0626\u064a\u064b\u0627',
      'nodes.mtu': '\u062d\u062c\u0645 MTU',
      'nodes.doh': '\u062e\u0627\u062f\u0645 DNS \u0645\u0634\u0641\u0631',
      'nodes.fakeIp': '\u0634\u0628\u0643\u0629 FakeIP',
      'nodes.multiplex': '\u062a\u0639\u062f\u062f \u0627\u0644\u0642\u0646\u0648\u0627\u062a',
      'nodes.ipv6': '\u062f\u0639\u0645 IPv6',
      'route.urlLabel': '\u0627\u0644\u0646\u0637\u0627\u0642 \u0623\u0648 \u0627\u0644\u0631\u0627\u0628\u0637',
      'route.profileLabel': '\u0646\u0645\u0637 \u0627\u0644\u0641\u062d\u0635',
      'route.run': '\u0641\u062d\u0635',
      'route.profileDefault': '\u0641\u062d\u0635 \u0627\u0644\u0645\u0633\u0627\u0631 \u0627\u0644\u0641\u0639\u0644\u064a',
      'route.profileBypass': '\u0645\u062d\u0627\u0643\u0627\u0629 \u0627\u0644\u0642\u0648\u0627\u0639\u062f',
      'route.profileAiPort': '\u0639\u0628\u0631 \u0645\u0646\u0641\u0630 AI \u0627\u0644\u0645\u0639\u0632\u0648\u0644',
      'route.stage.dns': '\u062a\u062d\u0644\u064a\u0644 DNS',
      'route.stage.rule': '\u0645\u0637\u0627\u0628\u0642\u0629 \u0627\u0644\u0642\u0627\u0639\u062f\u0629',
      'route.stage.node': '\u0639\u0642\u062f\u0629 \u0627\u0644\u062e\u0631\u0648\u062c',
      'route.stage.handshake': '\u0627\u0644\u0645\u0635\u0627\u0641\u062d\u0629',
      'route.nextAction': '\u0627\u0644\u0625\u062c\u0631\u0627\u0621 \u0627\u0644\u0645\u0642\u062a\u0631\u062d',
      'theme.label': '\u0627\u0644\u0645\u0638\u0647\u0631',
      'theme.system': '\u0627\u0644\u0646\u0638\u0627\u0645',
      'theme.light': '\u0641\u0627\u062a\u062d',
      'theme.dark': '\u062f\u0627\u0643\u0646',
      'theme.midnight': '\u0645\u0646\u062a\u0635\u0641 \u0627\u0644\u0644\u064a\u0644',
      'theme.warm-paper': '\u0648\u0631\u0642 \u062f\u0627\u0641\u0626',
      'theme.high-contrast': '\u062a\u0628\u0627\u064a\u0646 \u0639\u0627\u0644\u064d',
      'theme.desc.system': '\u0627\u062a\u0628\u0627\u0639 \u0645\u0638\u0647\u0631 \u0627\u0644\u0646\u0638\u0627\u0645',
      'theme.desc.light': '\u0646\u0647\u0627\u0631\u064a \u0646\u0642\u064a',
      'theme.desc.dark': '\u0623\u0648\u0628\u0633\u064a\u062f\u064a\u0627\u0646 \u0647\u0627\u062f\u0626',
      'theme.desc.midnight': '\u0623\u0632\u0631\u0642 \u0644\u064a\u0644\u064a \u0639\u0645\u064a\u0642',
      'theme.desc.warm-paper': '\u0648\u0631\u0642 \u0645\u0631\u064a\u062d \u0644\u0644\u0639\u064a\u0646',
      'theme.desc.high-contrast': '\u062a\u0628\u0627\u064a\u0646 \u0641\u0627\u0626\u0642 \u0644\u0644\u0648\u0635\u0648\u0644',
      'lang.label': '\u0627\u0644\u0644\u063a\u0629',
      'lang.followSystem': '\u0627\u062a\u0628\u0627\u0639 \u0627\u0644\u0646\u0638\u0627\u0645 ({detected})',
      'lang.searchPlaceholder': '\u0627\u0628\u062d\u062b \u0628\u0627\u0644\u0627\u0633\u0645 \u0627\u0644\u0623\u0635\u0644\u064a \u0623\u0648 \u0627\u0644\u0625\u0646\u062c\u0644\u064a\u0632\u064a',
      'lang.builtinTag': '\u0645\u062f\u0645\u062c',
      'lang.onDemandTag': '\u0639\u0646\u062f \u0627\u0644\u0637\u0644\u0628',
      'lang.fallbackNotice': '\u062a\u0645 \u062a\u0641\u0639\u064a\u0644 \u0633\u0644\u0633\u0644\u0629 \u0627\u0644\u0627\u062d\u062a\u064a\u0627\u0637 \u0644\u0644\u062d\u0632\u0645\u0629 \u0627\u0644\u062e\u0627\u0631\u062c\u064a\u0629',
      'prefs.title': '\u0627\u0644\u062a\u0641\u0636\u064a\u0644\u0627\u062a',
      'prefs.subtitle': '\u062a\u064f\u062d\u0641\u0638 \u0627\u0644\u0625\u0639\u062f\u0627\u062f\u0627\u062a \u062a\u0644\u0642\u0627\u0626\u064a\u064b\u0627 \u062f\u0648\u0646 \u0632\u0631 \u062d\u0641\u0638.',
      'prefs.close': '\u0625\u063a\u0644\u0627\u0642',
      'prefs.dnsMode': '\u0633\u064a\u0627\u0633\u0629 DNS',
      'prefs.dnsAuto': 'DNS \u0645\u0634\u0641\u0631 \u062a\u0643\u064a\u0641\u064a',
      'prefs.dnsSystem': '\u0645\u062d\u0644\u0644 \u0627\u0644\u0646\u0638\u0627\u0645',
      'prefs.leasePolicy': '\u062d\u062f \u0645\u062f\u0629 \u062a\u0635\u0631\u064a\u062d AI',
      'prefs.lease15': '\u062d\u062a\u0649 15 \u062f\u0642\u064a\u0642\u0629',
      'prefs.lease30': '\u062d\u062a\u0649 30 \u062f\u0642\u064a\u0642\u0629',
      'prefs.leaseStrict': '\u0645\u0648\u0627\u0641\u0642\u0629 \u064a\u062f\u0648\u064a\u0629 \u062f\u0627\u0626\u0645\u064b\u0627',
      'prefs.launchAtLogin': '\u0627\u0644\u062a\u0634\u063a\u064a\u0644 \u0628\u0635\u0645\u062a \u0639\u0646\u062f \u0627\u0644\u062f\u062e\u0648\u0644',
      'prefs.allowLan': '\u0627\u0644\u0633\u0645\u0627\u062d \u0644\u0623\u062c\u0647\u0632\u0629 \u0627\u0644\u0634\u0628\u0643\u0629 \u0627\u0644\u0645\u062d\u0644\u064a\u0629',
      'studio.formFactor': '\u0627\u0644\u062c\u0647\u0627\u0632',
      'studio.theme': '\u0627\u0644\u0645\u0638\u0647\u0631',
      'studio.language': '\u0627\u0644\u0644\u063a\u0629',
      'studio.leases': '\u062a\u0635\u0627\u0631\u064a\u062d AI',
      'ff.desktop': '\u0633\u0637\u062d \u0627\u0644\u0645\u0643\u062a\u0628',
      'ff.mobile': '\u0627\u0644\u062c\u0648\u0627\u0644',
      'ff.tv': '\u0627\u0644\u062a\u0644\u0641\u0627\u0632 10-foot',
      'ff.router-compact': '\u0627\u0644\u0645\u0648\u062c\u0647 800px',
      'ff.extension': '\u0627\u0644\u0625\u0636\u0627\u0641\u0629 360px',
      'ext.currentTab': '\u0627\u0644\u062a\u0628\u0648\u064a\u0628 \u0627\u0644\u062d\u0627\u0644\u064a',
      'tv.dpadHint': '\u0627\u0633\u062a\u062e\u062f\u0645 \u0627\u0644\u0623\u0633\u0647\u0645 \u0644\u0644\u062a\u0646\u0642\u0644 \u0648 Enter \u0644\u0644\u0627\u062e\u062a\u064a\u0627\u0631',
      'tv.exitsTitle': '\u0639\u0642\u062f \u0627\u0644\u062e\u0631\u0648\u062c \u0627\u0644\u0633\u0631\u064a\u0639\u0629',
      'city.tokyo': '\u0637\u0648\u0643\u064a\u0648',
      'city.singapore': '\u0633\u0646\u063a\u0627\u0641\u0648\u0631\u0629',
      'city.sanjose': '\u0633\u0627\u0646 \u062e\u0648\u0633\u064a\u0647',
      'city.frankfurt': '\u0641\u0631\u0627\u0646\u0643\u0641\u0648\u0631\u062a',
      'city.hongkong': '\u0647\u0648\u0646\u063a \u0643\u0648\u0646\u063a',
      'city.amsterdam': '\u0623\u0645\u0633\u062a\u0631\u062f\u0627\u0645',
      'cap.ai4k': 'AI & 4K',
      'cap.lowJitter': '\u062a\u0630\u0628\u0630\u0628 \u0645\u0646\u062e\u0641\u0636',
      'cap.aiDirect': '\u0645\u0633\u0627\u0631 AI',
      'cap.euCore': '\u0634\u0628\u0643\u0629 \u0623\u0648\u0631\u0648\u0628\u0627',
      'diag.verdict.ok': '\u062a\u0645 \u0627\u0644\u0648\u0635\u0648\u0644 \u0625\u0644\u0649 {host} \u0639\u0628\u0631 {node} ({rtt} ms)',
      'diag.verdict.direct': '\u062a\u0645 \u0627\u0644\u0648\u0635\u0648\u0644 \u0627\u0644\u0645\u0628\u0627\u0634\u0631 \u0625\u0644\u0649 {host} ({rtt} ms)',
      'diag.action.healthy': '\u0627\u0644\u0645\u0633\u0627\u0631 \u0633\u0644\u064a\u0645 \u0648\u0644\u0627 \u064a\u062d\u062a\u0627\u062c \u0625\u0644\u0649 \u062a\u062f\u062e\u0644',
      'diag.action.review': '\u0627\u0646\u062a\u0642\u0644 \u0625\u0644\u0649 \u0627\u0644\u0648\u0636\u0639 \u0627\u0644\u0634\u0627\u0645\u0644 \u0644\u0641\u0631\u0636 \u0627\u0644\u0646\u0641\u0642',
      'lease.preempted': '\u062a\u0645 \u0627\u0633\u062a\u0631\u062f\u0627\u062f \u062a\u0635\u0631\u064a\u062d {agent} \u0648\u0625\u063a\u0644\u0627\u0642 {port} \u0648\u0627\u0633\u062a\u0639\u0627\u062f\u0629 \u0627\u0644\u0633\u064a\u0627\u0633\u0629',
      'lease.preemptedAction': '\u0633\u064a\u0627\u0633\u0629 \u0627\u0644\u0645\u0633\u062a\u062e\u062f\u0645 \u0646\u0634\u0637\u0629 \u0628\u0627\u0644\u0643\u0627\u0645\u0644',
      'lease.activeMsg': '\u064a\u0633\u062a\u062e\u062f\u0645 {agent} \u0639\u0642\u062f\u0629 {node} \u0639\u0628\u0631 \u0627\u0644\u0645\u0646\u0641\u0630 {port}',
      'lease.activeAction': '\u064a\u0645\u0643\u0646\u0643 \u0627\u0644\u0627\u0633\u062a\u0631\u062f\u0627\u062f \u0641\u0648\u0631\u064b\u0627 \u0628\u0646\u0642\u0631\u0629 \u0648\u0627\u062d\u062f\u0629',
      'stage.dnsDetail': '\u062a\u062d\u0644\u064a\u0644 \u0645\u0634\u0641\u0631 \u0625\u0644\u0649 {ip}',
      'stage.ruleDetail': '\u0645\u0637\u0627\u0628\u0642\u0629 \u0645\u062c\u0645\u0648\u0639\u0629 {rule}',
      'stage.nodeDetail': '\u0627\u062e\u062a\u064a\u0627\u0631 {node} ({proto})',
      'stage.handshakeDetail': '\u062a\u0645 \u0627\u0644\u062a\u062d\u0642\u0642 \u0641\u064a {rtt} ms'
    }
  };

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
    var nav = (global.navigator && (global.navigator.language || (global.navigator.languages && global.navigator.languages[0]))) || 'zh-Hans';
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
    if (requested === 'system') {
      var sys = detectSystemLocale();
      if (DICTS[sys]) return sys;
      if (sys === 'zh-Hant') return 'zh-Hans';
      return 'en';
    }
    if (DICTS[requested]) return requested;
    if (requested === 'zh-Hant') return 'zh-Hans';
    var prefix = String(requested || '').split('-')[0];
    if (DICTS[prefix]) return prefix;
    return 'en';
  }

  function resolveDirection(requested, explicitDir) {
    if (explicitDir === 'rtl' || explicitDir === 'ltr') {
      return explicitDir;
    }
    var actual = requested === 'system' ? detectSystemLocale() : requested;
    var entry = findLanguageEntry(actual);
    if (entry) return entry.dir;
    return 'ltr';
  }

  function interpolate(template, params) {
    if (!params) return template;
    return String(template).replace(/\{([a-zA-Z0-9_]+)\}/g, function (match, key) {
      if (Object.prototype.hasOwnProperty.call(params, key) && params[key] !== undefined && params[key] !== null) {
        return String(params[key]);
      }
      return match;
    });
  }

  function t(locale, key, params) {
    var cat = resolveCatalogLocale(locale);
    var dict = DICTS[cat] || DICTS.en;
    var raw = Object.prototype.hasOwnProperty.call(dict, key)
      ? dict[key]
      : (Object.prototype.hasOwnProperty.call(DICTS.en, key) ? DICTS.en[key] : key);
    return interpolate(raw, params);
  }

  /*
   * Kernel Triplet & Dual-Layer Envelope Renderer
   * Invariant: NEVER overwrite backend-supplied localized text with hardcoded English.
   * When kernelEnvelope.active_locale matches active UI locale (or triplet has localized and
   * no locale mismatch), render triplet.localized verbatim.
   */
  function renderTriplet(triplet, activeLocale, envelopeLocale) {
    if (typeof triplet === 'string') {
      return triplet;
    }
    if (!triplet || typeof triplet !== 'object') {
      return '';
    }
    var resolvedUi = resolveCatalogLocale(activeLocale);
    var hasLocalized = typeof triplet.localized === 'string' && triplet.localized.length > 0;
    var localeMatches = !envelopeLocale || resolveCatalogLocale(envelopeLocale) === resolvedUi;

    if (hasLocalized && localeMatches) {
      return triplet.localized;
    }
    if (triplet.key) {
      return t(resolvedUi, triplet.key, triplet.params);
    }
    if (hasLocalized) {
      return triplet.localized;
    }
    return '';
  }

  function renderEnvelopeMessage(envelope, activeLocale) {
    if (!envelope) return '';
    return renderTriplet(envelope.message, activeLocale, envelope.active_locale);
  }

  function renderEnvelopeNextAction(envelope, activeLocale) {
    if (!envelope || !envelope.next_action) return '';
    return renderTriplet(envelope.next_action, activeLocale, envelope.active_locale);
  }

  function searchLanguages(query) {
    var q = String(query || '').trim().toLowerCase();
    var results = [];
    var i;
    for (i = 0; i < GLOBAL_LANGUAGES.length; i += 1) {
      var item = GLOBAL_LANGUAGES[i];
      if (!q ||
          item[0].toLowerCase().indexOf(q) !== -1 ||
          item[1].toLowerCase().indexOf(q) !== -1 ||
          item[2].toLowerCase().indexOf(q) !== -1) {
        results.push({
          code: item[0],
          endonym: item[1],
          englishName: item[2],
          dir: item[3],
          builtin: item[4]
        });
      }
    }
    return results;
  }

  global.FlxI18n = {
    GLOBAL_LANGUAGES: GLOBAL_LANGUAGES,
    BUILTIN_LOCALES: ['zh-Hans', 'en', 'ja', 'de', 'ar'],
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
})(window);
