/*
 * flx Router Web Console — Global Language Registry, Live Dictionaries (zh-Hans, en, ja, de, ar),
 * External On-Demand Pack Hook, and Dual-Layer Kernel Envelope / Triplet Renderer.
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
      'nav.overview': '概览',
      'nav.nodes': '节点',
      'nav.route': '诊断',
      'nav.leases': 'AI 租约',
      'nav.lan': '局域网',
      'status.connected': '已保护',
      'status.standby': '待命',
      'cta.connect': '立即连接',
      'cta.disconnect': '断开连接',
      'mode.rule': '规则',
      'mode.global': '全局',
      'mode.direct': '直连',
      'row.exit': '当前出口',
      'row.leases': 'AI 临时租约',
      'row.routeVerdict': '最近路由判定',
      'row.lanPush': '局域网与电视投送',
      'row.switch': '切换',
      'row.inspect': '查看',
      'row.diagnoseUrl': '单地址诊断',
      'row.openLan': '扫码投送',
      'leases.none': '当前无活跃租约',
      'leases.preempt': '抢占并回滚',
      'leases.preemptShort': '抢占',
      'leases.revoke': '撤销',
      'leases.rollback': '快照回滚',
      'leases.auditTitle': '不可变审计记录',
      'leases.auditEmpty': '暂无变更记录',
      'nodes.title': '节点与订阅',
      'nodes.autoSave': '切换节点与选项即时自动生效',
      'nodes.filterPlaceholder': '筛选地区或节点名称',
      'nodes.importToggle': '导入订阅或节点链接',
      'nodes.importLabel': '节点分享链接 / Clash YAML / Sing-box JSON',
      'nodes.importBtn': '导入节点',
      'nodes.advanced': '高级工程参数',
      'nodes.fakeIp': 'Fake-IP 虚拟地址池',
      'nodes.sniffing': '协议流量嗅探',
      'nodes.killSwitch': '断网保护开关',
      'route.title': '单 URL 路由诊断',
      'route.urlLabel': '目标地址或域名',
      'route.run': '执行诊断',
      'route.stage.fake_ip_map': 'Fake-IP 映射',
      'route.stage.dns_resolve': 'DNS 解析',
      'route.stage.rule_match': '规则匹配',
      'route.stage.outbound_select': '出口节点',
      'route.stage.tcp_probe': '握手探测',
      'route.outcome.HEALTHY': '链路健康',
      'route.outcome.BLOCKED_BY_RULE': '规则拦截',
      'route.outcome.PROBE_TIMEOUT': '探测超时',
      'route.outcome.UPSTREAM_ERROR': '上游异常',
      'lan.title': '局域网设备与电视一键投送',
      'lan.subtitle': '手机或电视扫码即可导入本路由器透明/代理配置，无需手动填表。',
      'lan.allowLan': '允许局域网设备接入代理',
      'lan.httpProxy': 'HTTP 代理端点',
      'lan.socksProxy': 'SOCKS5 代理端点',
      'lan.pacUrl': 'PAC 自动配置脚本',
      'lan.pairUri': '设备配对深链',
      'lan.copy': '复制',
      'lan.copied': '已复制',
      'lan.scanHint': '手机 / Apple TV / Android TV 扫码配置',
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
      'city.tokyo': '东京',
      'city.singapore': '新加坡',
      'city.sanjose': '圣何塞',
      'city.frankfurt': '法兰克福',
      'city.hongkong': '香港',
      'city.direct': '直连',
      'status.running': '控制平面运行中，当前模式为 {mode}，主出站为 {outbound}。'
    },
    'en': {
      'nav.overview': 'Overview',
      'nav.nodes': 'Nodes',
      'nav.route': 'Route',
      'nav.leases': 'AI Leases',
      'nav.lan': 'LAN Push',
      'status.connected': 'Protected',
      'status.standby': 'Standby',
      'cta.connect': 'Connect',
      'cta.disconnect': 'Disconnect',
      'mode.rule': 'Rule',
      'mode.global': 'Global',
      'mode.direct': 'Direct',
      'row.exit': 'Active Exit',
      'row.leases': 'AI Temporary Leases',
      'row.routeVerdict': 'Latest Route Verdict',
      'row.lanPush': 'LAN & TV Push',
      'row.switch': 'Switch',
      'row.inspect': 'Inspect',
      'row.diagnoseUrl': 'Diagnose URL',
      'row.openLan': 'QR Push',
      'leases.none': 'None active',
      'leases.preempt': 'Preempt & Rollback',
      'leases.preemptShort': 'Preempt',
      'leases.revoke': 'Revoke',
      'leases.rollback': 'Rollback Snapshot',
      'leases.auditTitle': 'Immutable Audit Log',
      'leases.auditEmpty': 'No audit entries yet',
      'nodes.title': 'Nodes & Subscriptions',
      'nodes.autoSave': 'Node selection and toggles apply immediately',
      'nodes.filterPlaceholder': 'Filter region or node name',
      'nodes.importToggle': 'Import Subscription or Share URI',
      'nodes.importLabel': 'Share URIs / Clash YAML / Sing-box JSON',
      'nodes.importBtn': 'Import',
      'nodes.advanced': 'Advanced Engineering',
      'nodes.fakeIp': 'Fake-IP Virtual Pool',
      'nodes.sniffing': 'Protocol Sniffing',
      'nodes.killSwitch': 'Kill Switch Protection',
      'route.title': 'Single-URL Route Diagnostics',
      'route.urlLabel': 'Target Host or URL',
      'route.run': 'Run Probe',
      'route.stage.fake_ip_map': 'Fake-IP Map',
      'route.stage.dns_resolve': 'DNS Resolve',
      'route.stage.rule_match': 'Rule Match',
      'route.stage.outbound_select': 'Exit Node',
      'route.stage.tcp_probe': 'Handshake',
      'route.outcome.HEALTHY': 'Healthy',
      'route.outcome.BLOCKED_BY_RULE': 'Blocked by Rule',
      'route.outcome.PROBE_TIMEOUT': 'Probe Timeout',
      'route.outcome.UPSTREAM_ERROR': 'Upstream Error',
      'lan.title': 'LAN Device & TV Push',
      'lan.subtitle': 'Scan on mobile or TV to pair directly with this router gateway.',
      'lan.allowLan': 'Allow LAN clients',
      'lan.httpProxy': 'HTTP Proxy',
      'lan.socksProxy': 'SOCKS5 Proxy',
      'lan.pacUrl': 'Auto PAC URL',
      'lan.pairUri': 'Pairing Deep Link',
      'lan.copy': 'Copy',
      'lan.copied': 'Copied',
      'lan.scanHint': 'Scan on Phone / Apple TV / Android TV',
      'theme.label': 'Appearance',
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
      'city.tokyo': 'Tokyo',
      'city.singapore': 'Singapore',
      'city.sanjose': 'San Jose',
      'city.frankfurt': 'Frankfurt',
      'city.hongkong': 'Hong Kong',
      'city.direct': 'Direct',
      'status.running': 'Control plane is running in {mode} mode via {outbound}.'
    },
    'ja': {
      'nav.overview': '概要',
      'nav.nodes': 'ノード',
      'nav.route': '診断',
      'nav.leases': 'AIリース',
      'nav.lan': 'LAN配信',
      'status.connected': '保護中',
      'status.standby': '待機中',
      'cta.connect': '接続する',
      'cta.disconnect': '切断する',
      'mode.rule': 'ルール',
      'mode.global': 'グローバル',
      'mode.direct': '直接',
      'row.exit': '現在の出口',
      'row.leases': 'AI一時リース',
      'row.routeVerdict': '最新の経路判定',
      'row.lanPush': 'LAN・TV 配信',
      'row.switch': '切替',
      'row.inspect': '詳細',
      'row.diagnoseUrl': 'URL診断',
      'row.openLan': 'QR配信',
      'leases.none': '稼働中のリースなし',
      'leases.preempt': '奪取して復元',
      'leases.preemptShort': '奪取',
      'leases.revoke': '解除',
      'leases.rollback': 'スナップショット復元',
      'leases.auditTitle': '監査ログ',
      'leases.auditEmpty': '記録なし',
      'nodes.title': 'ノードと購読',
      'nodes.autoSave': '変更は保存ボタンなしで即時適用されます',
      'nodes.filterPlaceholder': '地域またはノード名で絞り込み',
      'nodes.importToggle': '購読・URI をインポート',
      'nodes.importLabel': '共有 URI / Clash YAML / Sing-box JSON',
      'nodes.importBtn': 'インポート',
      'nodes.advanced': '高度な詳細設定',
      'nodes.fakeIp': 'Fake-IP 仮想アドレス',
      'nodes.sniffing': 'プロトコル解析',
      'nodes.killSwitch': 'キルスイッチ保護',
      'route.title': '単一 URL 経路診断',
      'route.urlLabel': '対象ホストまたは URL',
      'route.run': '診断を実行',
      'route.stage.fake_ip_map': 'Fake-IP 割当',
      'route.stage.dns_resolve': 'DNS 解決',
      'route.stage.rule_match': 'ルール照合',
      'route.stage.outbound_select': '出口ノード',
      'route.stage.tcp_probe': 'ハンドシェイク',
      'route.outcome.HEALTHY': '正常',
      'route.outcome.BLOCKED_BY_RULE': 'ルール遮断',
      'route.outcome.PROBE_TIMEOUT': 'タイムアウト',
      'route.outcome.UPSTREAM_ERROR': '上流エラー',
      'lan.title': 'LAN デバイス・TV 配信',
      'lan.subtitle': 'スマホやTVでQRを読み取るとルーター設定を即時適用できます。',
      'lan.allowLan': 'LAN 内デバイスを許可',
      'lan.httpProxy': 'HTTP プロキシ',
      'lan.socksProxy': 'SOCKS5 プロキシ',
      'lan.pacUrl': 'PAC スクリプト URL',
      'lan.pairUri': 'ペアリング URI',
      'lan.copy': 'コピー',
      'lan.copied': 'コピー済み',
      'lan.scanHint': 'スマホ / Apple TV / Android TV でスキャン',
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
      'city.tokyo': '東京',
      'city.singapore': 'シンガポール',
      'city.sanjose': 'サンノゼ',
      'city.frankfurt': 'フランクフルト',
      'city.hongkong': '香港',
      'city.direct': '直接',
      'status.running': '制御プレーン稼働中（{mode} / {outbound}）'
    },
    'de': {
      'nav.overview': '\u00dcbersicht',
      'nav.nodes': 'Knoten',
      'nav.route': 'Diagnose',
      'nav.leases': 'KI-Leases',
      'nav.lan': 'LAN-Push',
      'status.connected': 'Gesch\u00fctzt',
      'status.standby': 'Bereitschaft',
      'cta.connect': 'Verbinden',
      'cta.disconnect': 'Trennen',
      'mode.rule': 'Regeln',
      'mode.global': 'Global',
      'mode.direct': 'Direkt',
      'row.exit': 'Ausgangsknoten',
      'row.leases': 'Tempor\u00e4re KI-Freigaben',
      'row.routeVerdict': 'Letzte Pfadpr\u00fcfung',
      'row.lanPush': 'LAN- & TV-Verteilung',
      'row.switch': 'Wechseln',
      'row.inspect': 'Pr\u00fcfen',
      'row.diagnoseUrl': 'URL pr\u00fcfen',
      'row.openLan': 'QR-Code',
      'leases.none': 'Keine aktiven Freigaben',
      'leases.preempt': 'Sofort widerrufen',
      'leases.preemptShort': 'Widerrufen',
      'leases.revoke': 'Beenden',
      'leases.rollback': 'Schnappschuss laden',
      'leases.auditTitle': 'Unver\u00e4nderliches Pr\u00fcfprotokoll',
      'leases.auditEmpty': 'Keine Eintr\u00e4ge',
      'nodes.title': 'Knoten & Abonnements',
      'nodes.autoSave': '\u00c4nderungen werden sofort automatisch aktiv',
      'nodes.filterPlaceholder': 'Region oder Knoten filtern',
      'nodes.importToggle': 'Abonnement oder Link importieren',
      'nodes.importLabel': 'Share-URIs / Clash YAML / Sing-box JSON',
      'nodes.importBtn': 'Importieren',
      'nodes.advanced': 'Erweiterte Netzwerkparameter',
      'nodes.fakeIp': 'Fake-IP Adressbereich',
      'nodes.sniffing': 'Protokollerkennung',
      'nodes.killSwitch': 'Kill-Switch-Schutz',
      'route.title': 'Einzel-URL-Pfaddiagnose',
      'route.urlLabel': 'Zieladresse oder Dom\u00e4ne',
      'route.run': 'Pr\u00fcfen',
      'route.stage.fake_ip_map': 'Fake-IP-Zuordnung',
      'route.stage.dns_resolve': 'DNS-Aufl\u00f6sung',
      'route.stage.rule_match': 'Regelzuordnung',
      'route.stage.outbound_select': 'Ausgangsknoten',
      'route.stage.tcp_probe': 'Verbindungsaufbau',
      'route.outcome.HEALTHY': 'Stabil',
      'route.outcome.BLOCKED_BY_RULE': 'Blockiert',
      'route.outcome.PROBE_TIMEOUT': 'Zeit\u00fcberschreitung',
      'route.outcome.UPSTREAM_ERROR': 'Upstream-Fehler',
      'lan.title': 'LAN-Ger\u00e4te & TV-Konfiguration',
      'lan.subtitle': 'QR-Code auf Smartphone oder TV scannen, um den Router sofort zu nutzen.',
      'lan.allowLan': 'Lokale Netzwerkger\u00e4te zulassen',
      'lan.httpProxy': 'HTTP-Proxy',
      'lan.socksProxy': 'SOCKS5-Proxy',
      'lan.pacUrl': 'Automatische PAC-URL',
      'lan.pairUri': 'Kopplungslink',
      'lan.copy': 'Kopieren',
      'lan.copied': 'Kopiert',
      'lan.scanHint': 'F\u00fcr Smartphone / Apple TV / Android TV',
      'theme.label': 'Erscheinungsbild',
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
      'city.tokyo': 'Tokio',
      'city.singapore': 'Singapur',
      'city.sanjose': 'San Jose',
      'city.frankfurt': 'Frankfurt',
      'city.hongkong': 'Hongkong',
      'city.direct': 'Direkt',
      'status.running': 'Steuerebene aktiv im Modus {mode} \u00fcber {outbound}.'
    },
    'ar': {
      'nav.overview': '\u0646\u0638\u0631\u0629 \u0639\u0627\u0645\u0629',
      'nav.nodes': '\u0627\u0644\u0639\u0642\u062f',
      'nav.route': '\u0627\u0644\u062a\u0634\u062e\u064a\u0635',
      'nav.leases': '\u0639\u0642\u0648\u062f AI',
      'nav.lan': '\u0627\u0644\u0634\u0628\u0643\u0629',
      'status.connected': '\u0645\u062d\u0645\u064a',
      'status.standby': '\u0627\u0646\u062a\u0638\u0627\u0631',
      'cta.connect': '\u0627\u062a\u0635\u0627\u0644',
      'cta.disconnect': '\u0642\u0637\u0639 \u0627\u0644\u0627\u062a\u0635\u0627\u0644',
      'mode.rule': '\u0642\u0648\u0627\u0639\u062f',
      'mode.global': '\u0634\u0627\u0645\u0644',
      'mode.direct': '\u0645\u0628\u0627\u0634\u0631',
      'row.exit': '\u0639\u0642\u062f\u0629 \u0627\u0644\u062e\u0631\u0648\u062c',
      'row.leases': '\u062a\u0635\u0627\u0631\u064a\u062d AI \u0627\u0644\u0645\u0624\u0642\u062a\u0629',
      'row.routeVerdict': '\u0622\u062e\u0631 \u0641\u062d\u0635 \u0644\u0644\u0645\u0633\u0627\u0631',
      'row.lanPush': '\u0625\u0631\u0633\u0627\u0644 \u0644\u0623\u062c\u0647\u0632\u0629 \u0627\u0644\u0634\u0628\u0643\u0629',
      'row.switch': '\u062a\u0628\u062f\u064a\u0644',
      'row.inspect': '\u0639\u0631\u0636',
      'row.diagnoseUrl': '\u0641\u062d\u0635 \u0631\u0627\u0628\u0637',
      'row.openLan': '\u0631\u0645\u0632 QR',
      'leases.none': '\u0644\u0627 \u062a\u0648\u062c\u062f \u062a\u0635\u0627\u0631\u064a\u062d \u0646\u0634\u0637\u0629',
      'leases.preempt': '\u0627\u0633\u062a\u0631\u062f\u0627\u062f \u0648\u062a\u0631\u0627\u062c\u0639',
      'leases.preemptShort': '\u0627\u0633\u062a\u0631\u062f\u0627\u062f',
      'leases.revoke': '\u0625\u0644\u063a\u0627\u0621',
      'leases.rollback': '\u0627\u0633\u062a\u0639\u0627\u062f\u0629 \u0644\u0642\u0637\u0629',
      'leases.auditTitle': '\u0633\u062c\u0644 \u0627\u0644\u062a\u062f\u0642\u064a\u0642',
      'leases.auditEmpty': '\u0644\u0627 \u062a\u0648\u062c\u062f \u0633\u062c\u0644\u0627\u062a',
      'nodes.title': '\u0627\u0644\u0639\u0642\u062f \u0648\u0627\u0644\u0627\u0634\u062a\u0631\u0627\u0643\u0627\u062a',
      'nodes.autoSave': '\u062a\u064f\u062d\u0641\u0638 \u0627\u0644\u062a\u063a\u064a\u064a\u0631\u0627\u062a \u062a\u0644\u0642\u0627\u0626\u064a\u064b\u0627',
      'nodes.filterPlaceholder': '\u062a\u0635\u0641\u064a\u0629 \u0627\u0644\u0645\u0646\u0637\u0642\u0629 \u0623\u0648 \u0627\u0644\u0639\u0642\u062f\u0629',
      'nodes.importToggle': '\u0627\u0633\u062a\u064a\u0631\u0627\u062f \u0631\u0648\u0627\u0628\u0637 \u0623\u0648 \u0627\u0634\u062a\u0631\u0627\u0643',
      'nodes.importLabel': 'Share URI / Clash YAML / Sing-box JSON',
      'nodes.importBtn': '\u0627\u0633\u062a\u064a\u0631\u0627\u062f',
      'nodes.advanced': '\u0625\u0639\u062f\u0627\u062f\u0627\u062a \u0647\u0646\u062f\u0633\u064a\u0629 \u0645\u062a\u0642\u062f\u0645\u0629',
      'nodes.fakeIp': '\u0634\u0628\u0643\u0629 Fake-IP',
      'nodes.sniffing': '\u0641\u062d\u0635 \u0627\u0644\u0628\u0631\u0648\u062a\u0648\u0643\u0648\u0644',
      'nodes.killSwitch': '\u0645\u0641\u062a\u0627\u062d \u0627\u0644\u062d\u0645\u0627\u064a\u0629',
      'route.title': '\u062a\u0634\u062e\u064a\u0635 \u0627\u0644\u0645\u0633\u0627\u0631',
      'route.urlLabel': '\u0627\u0644\u0646\u0637\u0627\u0642 \u0623\u0648 \u0627\u0644\u0631\u0627\u0628\u0637',
      'route.run': '\u0641\u062d\u0635',
      'route.stage.fake_ip_map': '\u062a\u0639\u064a\u064a\u0646 Fake-IP',
      'route.stage.dns_resolve': '\u062a\u062d\u0644\u064a\u0644 DNS',
      'route.stage.rule_match': '\u0645\u0637\u0627\u0628\u0642\u0629 \u0627\u0644\u0642\u0627\u0639\u062f\u0629',
      'route.stage.outbound_select': '\u0639\u0642\u062f\u0629 \u0627\u0644\u062e\u0631\u0648\u062c',
      'route.stage.tcp_probe': '\u0627\u0644\u0645\u0635\u0627\u0641\u062d\u0629',
      'route.outcome.HEALTHY': '\u0633\u0644\u064a\u0645',
      'route.outcome.BLOCKED_BY_RULE': '\u0645\u062d\u0638\u0648\u0631',
      'route.outcome.PROBE_TIMEOUT': '\u0627\u0646\u062a\u0647\u0649 \u0627\u0644\u0648\u0642\u062a',
      'route.outcome.UPSTREAM_ERROR': '\u062e\u0637\u0623 \u0627\u0644\u0645\u0635\u062f\u0631',
      'lan.title': '\u0625\u0631\u0633\u0627\u0644 \u0644\u0623\u062c\u0647\u0632\u0629 \u0627\u0644\u0634\u0628\u0643\u0629 \u0648\u0627\u0644\u062a\u0644\u0641\u0627\u0632',
      'lan.subtitle': '\u0627\u0645\u0633\u062d \u0627\u0644\u0631\u0645\u0632 \u0644\u0631\u0628\u0637 \u0627\u0644\u0647\u0627\u062a\u0641 \u0623\u0648 \u0627\u0644\u062a\u0644\u0641\u0627\u0632 \u0628\u0627\u0644\u0645\u0648\u062c\u0647 \u0645\u0628\u0627\u0634\u0631\u0629.',
      'lan.allowLan': '\u0627\u0644\u0633\u0645\u0627\u062d \u0644\u0623\u062c\u0647\u0632\u0629 \u0627\u0644\u0634\u0628\u0643\u0629',
      'lan.httpProxy': '\u0648\u0643\u064a\u0644 HTTP',
      'lan.socksProxy': '\u0648\u0643\u064a\u0644 SOCKS5',
      'lan.pacUrl': '\u0631\u0627\u0628\u0637 PAC',
      'lan.pairUri': '\u0631\u0627\u0628\u0637 \u0627\u0644\u0627\u0642\u062a\u0631\u0627\u0646',
      'lan.copy': '\u0646\u0633\u062e',
      'lan.copied': '\u062a\u0645 \u0627\u0644\u0646\u0633\u062e',
      'lan.scanHint': '\u0644\u0644\u0647\u0627\u062a\u0641 \u0623\u0648 Apple TV \u0623\u0648 Android TV',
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
      'city.tokyo': '\u0637\u0648\u0643\u064a\u0648',
      'city.singapore': '\u0633\u0646\u063a\u0627\u0641\u0648\u0631\u0629',
      'city.sanjose': '\u0633\u0627\u0646 \u062e\u0648\u0633\u064a\u0647',
      'city.frankfurt': '\u0641\u0631\u0627\u0646\u0643\u0641\u0648\u0631\u062a',
      'city.hongkong': '\u0647\u0648\u0646\u063a \u0643\u0648\u0646\u063a',
      'city.direct': '\u0645\u0628\u0627\u0634\u0631',
      'status.running': '\u0627\u0644\u062e\u062f\u0645\u0629 \u0646\u0634\u0637\u0629 \u0641\u064a \u0648\u0636\u0639 {mode} \u0639\u0628\u0631 {outbound}.'
    }
  };

  var externalPacks = {};

  function registerLanguagePack(code, dict) {
    if (!code || !dict || typeof dict !== 'object') return false;
    externalPacks[code] = dict;
    return true;
  }

  function loadExternalPack(code, url) {
    if (typeof fetch !== 'function' || !url) return Promise.resolve(false);
    return fetch(url)
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (d) { return d ? registerLanguagePack(code, d) : false; })
      .catch(function () { return false; });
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
      return (lower.indexOf('tw') !== -1 || lower.indexOf('hk') !== -1 || lower.indexOf('hant') !== -1) ? 'zh-Hant' : 'zh-Hans';
    }
    if (lower.indexOf('ja') === 0) return 'ja';
    if (lower.indexOf('de') === 0) return 'de';
    if (lower.indexOf('ar') === 0) return 'ar';
    if (lower.indexOf('en') === 0) return 'en';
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
    return String(template || '').replace(/\{([a-zA-Z0-9_]+)\}/g, function (m, k) {
      return Object.prototype.hasOwnProperty.call(params, k) && params[k] !== undefined && params[k] !== null
        ? String(params[k])
        : m;
    });
  }

  function t(locale, key, params) {
    var cat = resolveCatalogLocale(locale);
    var dict = externalPacks[cat] || DICTS[cat] || DICTS.en;
    var raw = Object.prototype.hasOwnProperty.call(dict, key)
      ? dict[key]
      : (Object.prototype.hasOwnProperty.call(DICTS.en, key) ? DICTS.en[key] : key);
    return interpolate(raw, params);
  }

  function renderTriplet(triplet, activeLocale, envelopeLocale, fallbackKey, fallbackParams) {
    var uiCat = resolveCatalogLocale(activeLocale);
    var matches = !envelopeLocale || resolveCatalogLocale(envelopeLocale) === uiCat;

    if (typeof triplet === 'string' && triplet.length > 0) {
      if (matches) return triplet;
      return fallbackKey ? t(uiCat, fallbackKey, fallbackParams) : triplet;
    }
    if (triplet && typeof triplet === 'object') {
      var hasLoc = typeof triplet.localized === 'string' && triplet.localized.length > 0;
      if (hasLoc && matches) return triplet.localized;
      if (triplet.key) return t(uiCat, triplet.key, triplet.params || fallbackParams);
      if (hasLoc) return triplet.localized;
    }
    return fallbackKey ? t(uiCat, fallbackKey, fallbackParams) : '';
  }

  function renderEnvelopeMessage(envelope, activeLocale) {
    if (!envelope || typeof envelope !== 'object') return '';
    return renderTriplet(envelope.message, activeLocale, envelope.active_locale, envelope.message_key, envelope.params);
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
      if (!q || row[0].toLowerCase().indexOf(q) !== -1 || row[1].toLowerCase().indexOf(q) !== -1 || row[2].toLowerCase().indexOf(q) !== -1) {
        out.push({ code: row[0], endonym: row[1], englishName: row[2], dir: row[3], builtin: row[4] });
      }
    }
    return out;
  }

  root.FlxRouterI18n = {
    GLOBAL_LANGUAGES: GLOBAL_LANGUAGES,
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
})(window);
