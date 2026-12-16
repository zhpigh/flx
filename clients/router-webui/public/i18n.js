(function (root) {
'use strict';
var GLOBAL_LANGUAGES = [
['zh-Hans', '简体中文', 'Chinese (Simplified)', 'ltr', true],
['en', 'English', 'English', 'ltr', true],
['ja', '日本語', 'Japanese', 'ltr', true],
['de', 'Deutsch', 'German', 'ltr', true],
['ar', 'العربية', 'Arabic', 'rtl', true],
['zh-Hant', '繁體中文', 'Chinese (Traditional)', 'ltr', false],
['ko', '한국어', 'Korean', 'ltr', false],
['fr', 'Français', 'French', 'ltr', false],
['es', 'Español', 'Spanish', 'ltr', false],
['pt-BR', 'Português (Brasil)', 'Portuguese (Brazil)', 'ltr', false],
['pt-PT', 'Português (Portugal)', 'Portuguese (Portugal)', 'ltr', false],
['ru', 'Русский', 'Russian', 'ltr', false],
['uk', 'Українська', 'Ukrainian', 'ltr', false],
['he', 'עברית', 'Hebrew', 'rtl', false],
['fa', 'فارسی', 'Persian', 'rtl', false],
['ur', 'اردو', 'Urdu', 'rtl', false],
['hi', 'हिन्दी', 'Hindi', 'ltr', false],
['bn', 'বাংলা', 'Bengali', 'ltr', false],
['ta', 'தமிழ்', 'Tamil', 'ltr', false],
['th', 'ไทย', 'Thai', 'ltr', false],
['vi', 'Tiếng Việt', 'Vietnamese', 'ltr', false],
['id', 'Bahasa Indonesia', 'Indonesian', 'ltr', false],
['ms', 'Bahasa Melayu', 'Malay', 'ltr', false],
['tr', 'Türkçe', 'Turkish', 'ltr', false],
['pl', 'Polski', 'Polish', 'ltr', false],
['nl', 'Nederlands', 'Dutch', 'ltr', false],
['it', 'Italiano', 'Italian', 'ltr', false],
['sv', 'Svenska', 'Swedish', 'ltr', false],
['nb', 'Norsk bokmål', 'Norwegian Bokmal', 'ltr', false],
['da', 'Dansk', 'Danish', 'ltr', false],
['fi', 'Suomi', 'Finnish', 'ltr', false],
['cs', 'Čeština', 'Czech', 'ltr', false],
['el', 'Ελληνικά', 'Greek', 'ltr', false],
['hu', 'Magyar', 'Hungarian', 'ltr', false],
['ro', 'Română', 'Romanian', 'ltr', false],
['sk', 'Slovenčina', 'Slovak', 'ltr', false],
['bg', 'Български', 'Bulgarian', 'ltr', false],
['sw', 'Kiswahili', 'Swahili', 'ltr', false],
['fil', 'Filipino', 'Filipino', 'ltr', false],
['kk', 'Қазақ тілі', 'Kazakh', 'ltr', false]
];
var DICT_LOCALES = ["zh-Hans", "en", "ja", "de", "ar"];
var DICT_ROWS = [
["nav.overview","概览","Overview","概要","Übersicht","نظرة عامة"],
["nav.nodes","节点","Nodes","ノード","Knoten","العقد"],
["nav.route","诊断","Route","診断","Diagnose","التشخيص"],
["nav.mesh","组网","Mesh","メッシュ","","الربط"],
["nav.leases","AI 租约","AI Leases","AIリース","KI-Sitzungen","عقود AI"],
["nav.lan","局域网","LAN Push","LAN配信","LAN-Push","الشبكة"],
["status.connected","已保护","Protected","保護中","Geschützt","محمي"],
["status.standby","待命","Standby","待機中","Bereitschaft","انتظار"],
["cta.connect","立即连接","Connect","接続する","Verbinden","اتصال"],
["cta.disconnect","断开连接","Disconnect","切断する","Trennen","قطع الاتصال"],
["mode.rule","规则","Rule","ルール","Regeln","قواعد"],
["mode.global","全局","Global","グローバル","","شامل"],
["mode.direct","直连","Direct","直接","Direkt","مباشر"],
["row.exit","当前出口","Active Exit","現在の出口","Ausgangsknoten","عقدة الخروج"],
["row.leases","AI 临时租约","AI Temporary Leases","AI一時リース","Temporäre KI-Freigaben","تصاريح AI المؤقتة"],
["row.routeVerdict","最近路由判定","Latest Route Verdict","最新の経路判定","Letzte Pfadprüfung","آخر فحص للمسار"],
["row.lanPush","局域网与电视投送","LAN & TV Push","LAN・TV 配信","LAN- & TV-Verteilung","إرسال لأجهزة الشبكة"],
["row.switch","切换","Switch","切替","Wechseln","تبديل"],
["row.inspect","查看","Inspect","詳細","Prüfen","عرض"],
["row.diagnoseUrl","单地址诊断","Diagnose URL","URL診断","URL prüfen","فحص رابط"],
["row.openLan","扫码投送","QR Push","QR配信","QR-Code","رمز QR"],
["leases.none","当前无活跃租约","None active","稼働中のリースなし","Keine aktiven Freigaben","لا توجد تصاريح نشطة"],
["leases.statusActive","使用中","active","使用中","aktiv","نشط"],
["leases.preempt","抢占并回滚","Preempt & Rollback","奪取して復元","Sofort widerrufen","استرداد وتراجع"],
["leases.preemptShort","抢占","Preempt","奪取","Widerrufen","استرداد"],
["leases.revoke","撤销","Revoke","解除","Beenden","إلغاء"],
["leases.rollback","快照回滚","Rollback Snapshot","スナップショット復元","Schnappschuss laden","استعادة لقطة"],
["leases.auditTitle","不可变审计记录","Immutable Audit Log","監査ログ","Unveränderliches Prüfprotokoll","سجل التدقيق"],
["leases.auditEmpty","暂无变更记录","No audit entries yet","記録なし","Keine Einträge","لا توجد سجلات"],
["nodes.title","节点与订阅","Nodes & Subscriptions","ノードと購読","Knoten & Abonnements","العقد والاشتراكات"],
["nodes.autoSave","切换节点与选项即时自动生效","Node selection and toggles apply immediately","変更は保存ボタンなしで即時適用されます","Änderungen werden sofort automatisch aktiv","تُحفظ التغييرات تلقائيًا"],
["nodes.filterPlaceholder","筛选地区或节点名称","Filter region or node name","地域またはノード名で絞り込み","Region oder Knoten filtern","تصفية المنطقة أو العقدة"],
["nodes.importToggle","导入订阅或节点","Import Subscription or Node","購読・ノードを追加","Abonnement oder Knoten importieren","استيراد اشتراك أو عقدة"],
["nodes.importPlaceholder","粘贴订阅链接、节点链接或配置内容…","Paste subscription URL, node link, or config...","サブスクリプションURL、ノードリンク、または設定を貼り付け…","Abo-Link, Knoten-Link oder Konfiguration einfügen...","الصق رابط اشتراك أو رابط عقدة أو محتوى إعداد…"],
["nodes.importFileBtn","选择文件 / 二维码","Choose File / QR","ファイル / QRを選択","Datei / QR wählen","اختر ملفًا / رمز QR"],
["nodes.qrNotFound","未在图片中识别到有效二维码","No valid QR code found in image","画像からQRコードを認識できませんでした","Kein gültiger QR-Code im Bild gefunden","لم يتم العثور على رمز QR صالح"],
["nodes.fileTooLarge","文件或图片过大（上限 16 MB / 4096×4096）","File or image too large (max 16 MB / 4096×4096)","ファイルまたは画像が大きすぎます（上限 16 MB / 4096×4096）","Datei oder Bild zu groß (max. 16 MB / 4096×4096)","الملف أو الصورة كبيرة جدًا (الحد الأقصى 16 ميجابايت)"],
["nodes.qrUnsupported","当前浏览器不支持图片扫码，请粘贴文本或使用桌面端","Browser QR scan unavailable; paste link or use desktop app","ブラウザでのQR読取未対応のためリンクを貼り付けてください","QR-Scan im Browser nicht verfügbar; bitte Link einfügen","مسح QR غير مدعوم في هذا المتصفح؛ الصق الرابط مباشرة"],
["nodes.infoBadge","信息","Info","情報","Info","معلومة"],
["subs.title","已保存的订阅","Saved Subscriptions","保存済みの購読","Gespeicherte Abonnements","الاشتراكات المحفوظة"],
["subs.refresh","刷新","Refresh","更新","Aktualisieren","تحديث"],
["subs.delete","删除","Delete","削除","Löschen","حذف"],
["subs.clearManual","清空自建节点","Clear Manual Nodes","手動ノードを全削除","Eigene Knoten leeren","مسح العقد اليدوية"],
["subs.empty","暂无已保存的订阅","No saved subscriptions yet","保存済みの購読なし","Keine Abonnements","لا توجد اشتراكات"],
["subs.expires","到期 {date}","Expires {date}","期限 {date}","Ablauf {date}","ينتهي {date}"],
["err.sub_dns_failed","无法解析订阅域名 {host}，请检查网络连接或稍后重试。","Unable to resolve subscription host {host}; check your network.","購読ホスト {host} の名前解決に失敗しました。","Host {host} konnte nicht aufgelöst werden.","تعذر تحليل نطاق الاشتراك {host}."],
["err.sub_fetch_timeout","拉取订阅 {host} 超时，请稍后重试。","Timed out while fetching subscription from {host}.","{host} からの購読取得がタイムアウトしました。","Zeitüberschreitung beim Laden von {host}.","انتهت مهلة جلب الاشتراك من {host}."],
["err.sub_http_error","订阅服务器 {host} 返回了 HTTP {status} 错误。","Subscription server {host} returned HTTP {status}.","購読サーバー {host} が HTTP {status} を返しました。","Server {host} antwortete mit HTTP {status}.","أعاد خادم الاشتراك {host} خطأ HTTP {status}."],
["err.sub_ssrf_blocked","出于安全防护已拦截订阅地址 {host}。","Blocked subscription host {host} (private or reserved address).","安全保護により {host} をブロックしました。","Host {host} wurde blockiert.","تم حظر المضيف {host} لأسباب أمنية."],
["err.sub_fetch_failed","从 {host} 拉取订阅失败，请检查网络连接或订阅链接。","Failed to fetch subscription from {host}.","{host} からの購読取得に失敗しました。","Laden von {host} fehlgeschlagen.","فشل جلب الاشتراك من {host}."],
["audit.sub_removed","已删除订阅 {group}，同步清理 {count} 个节点。","Removed subscription {group} ({count} nodes removed).","購読 {group} を削除しました（{count} 件削除）。","Abonnement {group} entfernt ({count} Knoten gelöscht).","تم حذف الاشتراك {group} ({count} عقدة)."],
["nodes.importBtn","导入节点","Import","インポート","Importieren","استيراد"],
["nodes.importSummary","已解析 {format}，导入 {imported} 个节点（规则 {rules}，策略组 {groups}）","Parsed {format}: {imported} nodes ({rules} rules, {groups} groups)","{format} を解析し {imported} ノードを取込（ルール {rules}、グループ {groups}）","{format}: {imported} Knoten ({rules} Regeln, {groups} Gruppen)","{format}: {imported} عقد ({rules} قواعد)"],
["nodes.legacyWarnTitle","检测到弱加密协议，建议尽快升级","Legacy weak-crypto protocol detected","旧式弱暗号プロトコルを検出","Schwache Alt-Verschlüsselung erkannt","تحذير تشفير ضعيف"],
["nodes.legacyUpgrade","建议迁移：{upgrades}","Recommended upgrade: {upgrades}","推奨移行先：{upgrades}","Empfohlenes Upgrade: {upgrades}","الترقية المقترحة: {upgrades}"],
["nodes.advanced","高级工程参数","Advanced Engineering","高度な詳細設定","Erweiterte Netzwerkparameter","إعدادات هندسية متقدمة"],
["nodes.fakeIp","Fake-IP 虚拟地址池","Fake-IP Virtual Pool","Fake-IP 仮想アドレス","Fake-IP Adressbereich","شبكة Fake-IP"],
["nodes.sniffing","协议流量嗅探","Protocol Sniffing","プロトコル解析","Protokollerkennung","فحص البروتوكول"],
["nodes.killSwitch","断网保护开关","Kill Switch Protection","キルスイッチ保護","Kill-Switch-Schutz","مفتاح الحماية"],
["route.title","单 URL 路由诊断","Single-URL Route Diagnostics","単一 URL 経路診断","Einzel-URL-Pfaddiagnose","تشخيص المسار"],
["route.urlLabel","目标地址或域名","Target Host or URL","対象ホストまたは URL","Zieladresse oder Domäne","النطاق أو الرابط"],
["route.run","执行诊断","Run Probe","診断を実行","Prüfen","فحص"],
["route.stage.fake_ip_map","Fake-IP 映射","Fake-IP Map","Fake-IP 割当","Fake-IP-Zuordnung","تعيين Fake-IP"],
["route.stage.dns_resolve","DNS 解析","DNS Resolve","DNS 解決","DNS-Auflösung","تحليل DNS"],
["route.stage.rule_match","规则匹配","Rule Match","ルール照合","Regelzuordnung","مطابقة القاعدة"],
["route.stage.outbound_select","出口节点","Exit Node","出口ノード","Ausgangsknoten","عقدة الخروج"],
["route.stage.tcp_probe","握手探测","Handshake","ハンドシェイク","Verbindungsaufbau","المصافحة"],
["route.outcome.HEALTHY","链路健康","Healthy","正常","Stabil","سليم"],
["route.outcome.BLOCKED_BY_RULE","规则拦截","Blocked by Rule","ルール遮断","Blockiert","محظور"],
["route.outcome.PROBE_TIMEOUT","探测超时","Probe Timeout","タイムアウト","Zeitüberschreitung","انتهى الوقت"],
["route.outcome.UPSTREAM_ERROR","上游异常","Upstream Error","上流エラー","Upstream-Fehler","خطأ المصدر"],
["lan.title","局域网设备与电视一键投送","LAN Device & TV Push","LAN デバイス・TV 配信","LAN-Geräte & TV-Konfiguration","إرسال لأجهزة الشبكة والتلفاز"],
["lan.subtitle","手机或电视扫码即可导入本路由器透明/代理配置，无需手动填表。","Scan on mobile or TV to pair directly with this router gateway.","スマホやTVでQRを読み取るとルーター設定を即時適用できます。","QR-Code auf Smartphone oder TV scannen, um den Router sofort zu nutzen.","امسح الرمز لربط الهاتف أو التلفاز بالموجه مباشرة."],
["lan.allowLan","允许局域网设备接入代理","Allow LAN clients","LAN 内デバイスを許可","Lokale Netzwerkgeräte zulassen","السماح لأجهزة الشبكة"],
["lan.httpProxy","HTTP 代理端点","HTTP Proxy","HTTP プロキシ","HTTP-Proxy","وكيل HTTP"],
["lan.socksProxy","SOCKS5 代理端点","SOCKS5 Proxy","SOCKS5 プロキシ","SOCKS5-Proxy","وكيل SOCKS5"],
["lan.pacUrl","PAC 自动配置脚本","Auto PAC URL","PAC スクリプト URL","Automatische PAC-URL","رابط PAC"],
["lan.pairUri","设备配对深链","Pairing Deep Link","ペアリング URI","Kopplungslink","رابط الاقتران"],
["lan.copy","复制","Copy","コピー","Kopieren","نسخ"],
["lan.copied","已复制","Copied","コピー済み","Kopiert","تم النسخ"],
["lan.scanHint","手机 / Apple TV / Android TV 扫码配置","Scan on Phone / Apple TV / Android TV","スマホ / Apple TV / Android TV でスキャン","Für Smartphone / Apple TV / Android TV","للهاتف أو Apple TV أو Android TV"],
["theme.label","外观主题","Appearance","外観テーマ","Erscheinungsbild","المظهر"],
["theme.system","系统","System","システム","","النظام"],
["theme.light","浅色","Light","ライト","Hell","فاتح"],
["theme.dark","深色","Dark","ダーク","Dunkel","داكن"],
["theme.midnight","深海蓝","Midnight","ミッドナイト","Mitternacht","منتصف الليل"],
["theme.warm-paper","暖纸","Warm Paper","ウォーム紙","Warmpapier","ورق دافئ"],
["theme.high-contrast","高对比","High Contrast","高コントラスト","Kontrast","تباين عالٍ"],
["lang.label","界面语言","Language","表示言語","Sprache","اللغة"],
["lang.followSystem","跟随系统（{detected}）","Follow System ({detected})","システムに合わせる（{detected}）","Systemsprache ({detected})","اتباع النظام ({detected})"],
["lang.searchPlaceholder","搜索母语、英文名或代码","Search endonym, English, or code","現地語名・英語名・コードで検索","Eigenname, Englisch oder Code","ابحث بالاسم الأصلي أو الإنجليزي"],
["lang.builtinTag","内置","Built-in","内蔵","Integriert","مدمج"],
["city.tokyo","东京","Tokyo","東京","Tokio","طوكيو"],
["city.singapore","新加坡","Singapore","シンガポール","Singapur","سنغافورة"],
["city.sanjose","圣何塞","San Jose","サンノゼ","","سان خوسيه"],
["city.frankfurt","法兰克福","Frankfurt","フランクフルト","","فرانكفورت"],
["city.hongkong","香港","Hong Kong","香港","Hongkong","هونغ كونغ"],
["city.direct","直连","Direct","直接","Direkt","مباشر"],
["country.JP","日本","Japan","日本","Japan","اليابان"],
["country.SG","新加坡","Singapore","シンガポール","Singapur","سنغافورة"],
["country.US","美国","US","米国","USA","أمريكا"],
["country.DE","德国","Germany","ドイツ","Deutschland","ألمانيا"],
["country.HK","中国香港","Hong Kong","香港","Hongkong","هونغ كونغ"],
["status.running","连接保护运行中，当前为{mode}模式，主出口为 {outbound}。","Protection active in {mode} mode via {outbound}.","保護稼働中（{mode}モード / {outbound}）","Schutz aktiv im Modus {mode} über {outbound}.","الحماية نشطة في وضع {mode} عبر {outbound}."],
["heal.btn","修复网络","Fix Network","回線を修復","Netz heilen","إصلاح الشبكة"],
["heal.panelTitle","一键网络自愈","One-Click Network Self-Heal","自己修復","Selbstheilung","الإصلاح الذاتي"],
["heal.targetLabel","自愈探测目标","Heal Probe Target","修復対象","Prüfziel","الهدف"],
["heal.emptyHint","针对 8 类断网根因实测验证，未通过前绝不转绿。","Probes 8 disconnect root causes with bidirectional echo before turning green.","8種の断線原因を双方向実測。","Prüft 8 Ursachen bidirektional vor Freigabe.","فحص 8 أسباب قبل تأكيد الاتصال."],
["heal.state.pending_verify","待实测验证","Pending Check","検証待ち","Prüfung offen","بانتظار التحقق"],
["heal.state.connecting","探测中","Checking","確認中","Verbindet","فحص"],
["heal.state.healthy_verified","实测已通","Verified Healthy","実測正常","Verifiziert","موثق"],
["heal.state.captive_portal_auth","需认证门户","Portal Sign-In","ポータル必要","Portal-Login","بوابة دخول"],
["heal.state.degraded","链路降级","Degraded","劣化","Beeinträchtigt","منخفض"],
["heal.state.failed","未通过验证","Failed","失敗","Fehlgeschlagen","فشل"],
["heal.cause.udp_blocked","UDP 阻断","UDP Blocked","UDP遮断","UDP blockiert","حظر UDP"],
["heal.cause.dpi_first_packet_rst","首包 DPI 重置","DPI RST","","",""],
["heal.cause.isp_throttled","运营商限速","ISP Throttled","ISP制限","ISP-Drosselung","تقييد"],
["heal.cause.dns_poisoned","DNS 污染","DNS Poisoned","DNS汚染","DNS-Fehler","تلوث DNS"],
["heal.cause.captive_portal_detected","认证门户","Captive Portal","ポータル","","بوابة دخول"],
["heal.cause.primary_relay_down","主中继离线","Primary Relay Down","主リレー停止","Relay aus","توقف المرحل"],
["heal.cause.pmtu_blackhole","PMTU 黑洞","PMTU Blackhole","PMTU黒洞","PMTU-Blackhole","PMTU"],
["heal.cause.upstream_firewall_requires_proxy","需前置代理","Proxy Chain Needed","前置プロキシ","Proxy nötig","يتطلب وكيلاً"],
["heal.cause.all_candidates_exhausted","路径耗尽","All Paths Exhausted","全候補失敗","Pfade erschöpft","نفاد المسارات"],
["heal.tier.direct","直连","Direct","直接","Direkt","مباشر"],
["heal.tier.udp_quic","","UDP / QUIC","","",""],
["heal.tier.tcp_tls","","TCP + TLS","","",""],
["heal.tier.relay_443","443 中继","443 Relay","443リレー","443-Relay",""],
["heal.winner","胜出链路","Verified Path","採用経路","Pfad","المسار"],
["heal.portalTitle","检测到认证门户","Captive Portal Required","ポータル認証が必要","Portal-Anmeldung nötig","مصادقة مطلوبة"],
["heal.portalHint","请先完成认证，断网保护已保持开启。","Complete sign-in below; Kill Switch stays armed.","認証完了後に再検証してください。","Anmelden; Kill-Switch bleibt aktiv.","أكمل الدخول؛ الحماية مفعلة."],
["heal.killSwitchArmed","断网保护开启","Kill Switch Armed","保護維持中","Kill-Switch aktiv","الحماية مفعلة"],
["heal.verifiedBytes","双向实测","Bidirectional Echo","双方向検証","Bidirektional","تحقق ثنائي"],
["mesh.title","异地组网","Device Mesh","デバイス接続","Gerätenetz","شبكة الأجهزة"],
["mesh.subtitle","端到端加密设备身份、内网域名与默认拦截端口策略。","Encrypted device identity, local naming, and default-blocked ports.","暗号化デバイス認証・ローカル名・既定拒否ポート。","Verschlüsselte Geräteidentität, lokaler Name und gesperrte Ports.","هوية مشفرة وأسماء محلية وحظر افتراضي للمنافذ."],
["mesh.rowLabel","异地组网","Device Mesh","デバイス接続","Gerätenetz","شبكة الأجهزة"],
["mesh.open","管理组网","Manage Mesh","管理","Öffnen","إدارة"],
["mesh.identity","本机安全指纹","Device Fingerprint","デバイス指紋","Geräte-Fingerabdruck","بصمة الجهاز"],
["mesh.magicDns","内网域名","Local Domain","ローカルドメイン","Lokale Domäne","النطاق المحلي"],
["mesh.peersTitle","已配对设备","Paired Devices","ペア済みデバイス","Gekoppelte Geräte","الأجهزة المقترنة"],
["mesh.peersEmpty","暂无已配对设备，配对后即可直连。","No paired devices yet.","ペア済みデバイスなし","Keine Geräte","لا أجهزة مقترنة"],
["mesh.peersCount","{count} 台设备","{count} devices","{count} 台","{count} Geräte","{count} أجهزة"],
["mesh.truth.pending_verify","待验证","Verifying","検証待ち","Prüfung offen","انتظار"],
["mesh.truth.connecting","连接中","Connecting","接続中","Verbindet","اتصال"],
["mesh.truth.direct_verified","直连通道","Direct Connected","直接接続","Direkt verbunden","مباشر موثق"],
["mesh.truth.relayed_verified","中继通道","Relayed","リレー経由","Über Relay","مرحل موثق"],
["mesh.truth.degraded","链路降级","Degraded","劣化","Beeinträchtigt","منخفض"],
["mesh.truth.offline","已离线","Offline","オフライン","Offline","غير متصل"],
["mesh.controlsTitle","子网与出口路由","Subnet & Exit Routing","サブネットと出口","Subnetz & Ausgang","الشبكة الفرعية والخروج"],
["mesh.subnetRouter","子网路由网关","Subnet Router","サブネット","Subnetz-Router","موجه الشبكة"],
["mesh.subnetEmpty","未通告子网","No subnets advertised","未公開","Keine Subnetze","لا شبكات"],
["mesh.exitNode","加密出口节点","Encrypted Exit Node","出口ノード","Exit-Node","عقدة الخروج"],
["mesh.exitNodeNone","未启用出口节点","No exit node","未設定","Kein Exit-Node","غير مفعل"],
["mesh.aclTitle","端口访问控制（默认拒绝）","Port Access Control (Blocked by Default)","ポートアクセス制御（既定拒否）","Port-Freigabe (Standard gesperrt)","التحكم بالمنافذ (رفض افتراضي)"],
["mesh.aclSubtitle","仅放行已授权设备白名单端口，高危端口默认拦截。","Only explicitly authorized ports are open; high-risk ports are blocked by default.","許可済みポートのみ公開、高リスクポートは既定拒否。","Nur freigegebene Ports sind offen; kritische Ports bleiben gesperrt.","المنافذ الحساسة مرفوضة افتراضياً."],
["mesh.aclEmpty","无暴露端口","No exposed ports","公開ポートなし","Keine Ports","لا منافذ"],
["mesh.aclPort","端口","Port","ポート","","المنفذ"],
["mesh.aclLabel","标签","Label","名前","Dienst","التسمية"],
["mesh.aclPeers","白名单节点","Allowed Peers","許可ピア","Erlaubte Peers","الأقران"],
["mesh.aclExposeBtn","放行端口","Expose Port","公開","Freigeben","فتح"],
["mesh.aclHighRiskWarn","端口 :{port} 为高危管理端口，默认拒绝。","Port :{port} is a high-risk port denied by default.",":{port} は高リスク既定拒否ポートです。","Port :{port} ist standardmäßig gesperrt.","المنفذ :{port} عالي الخطورة."],
["mesh.aclHighRiskConfirm","确认人工放行该高危端口","Confirm manual override for high-risk port","手動公開を許可","Manuell bestätigen","تأكيد يدوي"],
["mesh.aclSigRequired","Ed25519 签名","Ed25519 Signed","Ed25519署名","Signiert","توقيع Ed25519"],
["mesh.aclAllPeers","全部已认证节点","All authenticated peers","全認証ピア","Alle Peers","كل الأقران"],
["liquid.title","自由畅联","Seamless Mesh","シームレス接続","Geräteverbund","الاتصال السلس"],
["liquid.egressSummary","{verified} 可用出口 / {paired} 已配对","{verified} verified / {paired} paired","検証済 {verified} / ペア {paired}","{verified} aktiv / {paired} gekoppelt","{verified} موثق / {paired} مقترن"],
["liquid.shareLabel","共享出口策略","Share Egress","出口共有","Ausgang teilen","مشاركة المخرج"],
["liquid.share.auto","自动","Auto","自動","Auto","تلقائي"],
["liquid.share.always","始终","Always","常時","Immer","دائماً"],
["liquid.share.off","关闭","Off","オフ","Aus","إيقاف"],
["liquid.truth.verified","通道已验证","Verified","検証済","Verifiziert","تم التحقق"],
["liquid.truth.degraded","降级","Degraded","低下","Beeinträchtigt","متدهور"],
["liquid.truth.unreachable","不可达","Unreachable","到達不可","Unerreichbar","غير متاح"],
["liquid.probeTarget","目的地寻路探针","Destination Route Probe","宛先ルート探索","Routen-Sonde","فحص المسار"],
["liquid.probeBtn","寻路","Route","探索","Prüfen","فحص"],
["liquid.probeEmpty","输入域名或 IP，实时探测当前最优路径与连通状态。","Enter a host or IP to check the fastest verified path.","ホストまたは IP を入力し最適経路を確認。","Host oder IP eingeben, um den besten Pfad zu prüfen.","أدخل نطاقاً أو عنوان IP لفحص أفضل مسار."],
["liquid.kind.local_direct","本地直连","Direct Local","ローカル直接","Lokal direkt","مباشر محلي"],
["liquid.kind.peer_single_hop_egress","信任圈单跳出口","Peer Exit","ピア出口","Peer-Ausgang","مخرج قرين"],
["liquid.kind.peer_multi_hop_cascade","多跳级联接力","Multi-Hop Relay","多段リレー","Mehr-Hop-Relay","تتابع متعدد"],
["liquid.kind.upstream_proxy","上游节点","Upstream Node","上流ノード","Upstream-Knoten","عقدة خارجية"],
["liquid.kind.pinned_bypass","防自锁直通","Protected Bypass","保護バイパス","Schutz-Bypass","تجاوز محمي"],
["liquid.kind.unreachable","不可达","Unreachable","到達不可","Unerreichbar","غير متاح"],
["liquid.reason.best_verified_peer_egress","优选已验证的信任设备出口","Best verified peer exit","検証済みの最適なデバイス出口","Bester geprüfter Geräteausgang","أفضل مخرج موثق"],
["liquid.reason.anti_self_lockout_pinned_bypass","受保护地址直通","Protected address bypass","保護アドレス直通","Geschützter Direktpfad","تجاوز عنوان محمي"],
["liquid.reason.degraded_fallback_cascade","降级备用接力路径","Fallback multi-hop path","予備マルチホップ経路","Ersatz-Mehr-Hop-Pfad","مسار احتياطي"],
["liquid.reason.no_verified_path","暂无可用已验证路径","No verified path available","検証済み経路なし","Kein geprüfter Pfad","لا يوجد مسار موثق"],
["liquid.reason.local_direct","本地直连最优","Fastest local direct path","ローカル直接接続が最適","Schnellster direkter Pfad","أسرع اتصال مباشر"],
["liquid.hops","{count} 跳","{count} hop(s)","{count} ホップ","{count} Hop(s)","{count} قفزة"],
["pair.title","设备配对","Device Pairing","デバイスペアリング","Gerätekopplung","اقتران الأجهزة"],
["pair.generate","生成配对码","Show Pair Code","コードを表示","Code anzeigen","عرض الرمز"],
["pair.copy","复制链接","Copy Link","リンクをコピー","Link kopieren","نسخ الرابط"],
["pair.copied","已复制","Copied","コピー済","Kopiert","تم النسخ"],
["pair.dismiss","关闭","Dismiss","閉じる","Schließen","إغلاق"],
["pair.regenerate","重新生成","Regenerate","再生成","Neu erzeugen","تجديد"],
["pair.permanentHint","永久有效 · 首次连接需人工审批","Permanent · First-time pairing requires approval","無期限 · 初回接続は承認が必要","Dauerhaft · Erstverbindung erfordert Freigabe","دائم · يتطلب الاقتران الأول موافقة"],
["pair.pendingTitle","待审批的配对请求","Pending Pairing Requests","承認待ちリクエスト","Ausstehende Kopplungen","طلبات الاقتران المعلقة"],
["pair.approve","同意并信任","Approve & Trust","承認して信頼","Zustimmen","موافقة وثقة"],
["pair.reject","拒绝","Decline","拒否","Ablehnen","رفض"],
["mesh.disconnect","断开","Disconnect","切断","Trennen","قطع"],
["mesh.reconnect","重新连接","Reconnect","再接続","Neu verbinden","إعادة اتصال"],
["mesh.forget","忘记设备","Forget","削除","Entfernen","نسيان"],
["mesh.state.connected","已连接","Connected","接続済み","Verbunden","متصل"],
["mesh.state.disconnected","已断开","Disconnected","切断済み","Getrennt","غير متصل"],
["fw.blockedTitle","系统防火墙可能拦截了设备连接","Firewall may be blocking connections","ファイアウォールが接続を制限中","Firewall blockiert ggf. Verbindungen","قد يحظر جدار الحماية الاتصالات"],
["fw.recheck","重新检测","Check Again","再チェック","Erneut prüfen","إعادة الفحص"],
["fw.open","防火墙畅通","Firewall Clear","ファイアウォール許可済","Firewall frei","جدار الحماية مفتوح"],
["pair.fingerprint","安全指纹","Security Fingerprint","セキュリティ指紋","Fingerabdruck","البصمة الأمنية"],
["pair.expiresIn","限时有效（{secs} 秒）","Valid for {secs}s","有効期限 {secs} 秒","Gültig {secs}s","صالح لمدة {secs} ثانية"],
["pair.domainSep","安全域校验","Domain Verified","ドメイン検証済","Domain-geprüft","تحقق آمن"],
["pair.memoryHint","本机永久配对凭证仅在安全通道下生效，随时可重新生成。","Permanent pairing credential stays protected; regenerate anytime.","無期限ペアリングコードはいつでも再生成できます。","Dauerhafter Kopplungscode; jederzeit neu erzeugbar.","رمز الاقتران الدائم محمي ويمكن تجديده في أي وقت."],
["recover.btn","快速重连","Hot Recover","即時回復","Schnell-Neustart","استعادة فورية"],
["recover.done","已刷新连接池与 DNS 缓存","Refreshed connection pool and DNS cache","接続プールと DNS を更新","Pool und DNS aktualisiert","تم تحديث الاتصالات و DNS"],
["recover.doneCount","已刷新连接池与 DNS 缓存（重置 {count} 项）","Refreshed pool and DNS cache ({count} reset)","接続プールと DNS を更新（{count} 件リセット）","Pool und DNS aktualisiert ({count} reset)","تم تحديث الاتصالات و DNS (إعادة ضبط {count})"],
["rules.panelTitle","零正则分流规则","Routing Rules","振り分けルール","Routing-Regeln","قواعد التوجيه"],
["rules.testLabel","贴任意网址测试命中","Paste any URL or domain to test","URL またはドメインをテスト","URL oder Domain testen","الصق رابطاً أو نطاقاً للاختبار"],
["rules.testBtn","测命中","Test","テスト","Testen","اختبار"],
["rules.empty","暂无自定义规则","No custom rules yet","カスタムルールなし","Keine eigenen Regeln","لا توجد قواعد مخصصة"],
["rules.count","{count} 条规则","{count} rules","{count} ルール","{count} Regeln","{count} قواعد"],
["rules.verdict","命中：{rule} → {policy}","Matched: {rule} → {policy}","一致: {rule} → {policy}","Treffer: {rule} → {policy}","مطابقة: {rule} → {policy}"],
["rules.failClosed","该地区暂无可用节点","No node in region","対象地域にノードなし","Kein Knoten in Region","لا توجد عقدة في المنطقة"],
["rules.layer.anti_self_lockout","防自锁保护","Self-Lockout Shield","自己ロック防止","Selbstsperrschutz","حماية منع الإغلاق"],
["rules.layer.node_policy","单节点专属","Node Exclusive","ノード専用","Knoten-Exklusiv","حصري للعقدة"],
["rules.layer.user_rule","精细规则","Fine-Grained Rule","詳細ルール","Feinregel","قاعدة دقيقة"],
["rules.layer.global_default","全局默认","Global Default","グローバル既定","Globaler Standard","الافتراضي العام"],
["rules.type.service_pack","内置服务","Service","サービス","Dienst","خدمة"],
["rules.type.app_process","应用","App","アプリ","App","تطبيق"],
["rules.type.domain_suffix","域名","Domain","ドメイン","Domain","نطاق"],
["rules.type.ip_cidr","网段","Network","ネットワーク","Netzwerk","شبكة"],
["rules.type.api_endpoint","API 端点","API Endpoint","API エンドポイント","API-Endpunkt","نقطة API"],
["rules.type.process_and_target","应用 + 目标","App + Target","アプリ + 接続先","App + Ziel","تطبيق + هدف"],
["rules.nodePoliciesCount","{count} 个节点专属策略","{count} node policies","{count} ノード専用ポリシー","{count} Knotenrichtlinien","{count} سياسات عقد"],
["nav.settings","设置","Settings","設定","Optionen","الإعدادات"],
["circle.personal","我的设备","My Devices","マイ端末","Meine Geräte","أجهزتي"],
["circle.new","新建圈子","New Circle","新規サークル","Neuer Kreis","دائرة جديدة"],
["circle.namePh","圈子名称（如：家人圈）","Circle name (e.g. Family)","サークル名","Kreisname","اسم الدائرة"],
["circle.isoHint","各圈子完全隔离，此圈设备看不见也无法访问你其他圈子的设备。","Circles are isolated; devices cannot see other circles.","各サークルは完全隔離されます。","Kreise sind strikt isoliert.","الدوائر معزولة تمامًا."],
["circle.vpnTitle","向此圈子共享我的 VPN","Share My VPN With Circle","このサークルにVPN共有","VPN für Kreis teilen","مشاركة VPN مع الدائرة"],
["circle.vpnSub","仅共享网络出口，不会泄露订阅链接与密钥，关闭即刻停止。","Shares exit only without exposing subscription links or keys.","出口のみ共有、購読鍵は非公開。","Nur Ausgang, keine Abo-Daten.","مخرج فقط دون كشف المفاتيح."],
["circle.vpnMode.exit_only","仅共享上网通道（推荐）","Exit Only (Recommended)","出口のみ（推奨）","Nur Ausgang","المخرج فقط"],
["circle.vpnMode.full_sub_sync","同步订阅","Sync Subscriptions","購読を同期","Abos synchron.","مزامنة الاشتراكات"],
["circle.vpnGroup","绑定出口组","Exit Group","出口グループ","Ausgangsgruppe","مجموعة الخروج"],
["circle.vpnDefault","默认共享池","Default Pool","既定プール","Standard-Pool","التجمع الافتراضي"],
["circle.vpnActive","正在共享给{name}","Sharing with {name}","{name}に共有中","Geteilt für {name}","مشاركة مع {name}"],
["circle.create","创建圈子","Create","作成","Erstellen","إنشاء"],
["grp.title","自定义出口组","Custom Exit Groups","カスタム出口組","Eigene Gruppen","مجموعات مخصصة"],
["grp.new","新建出口组","New Group","新規グループ","Neue Gruppe","مجموعة جديدة"],
["grp.edit","编辑","Edit","編集","Ändern","تعديل"],
["grp.empty","暂无自定义出口组","No custom exit groups","カスタム組なし","Keine Gruppen","لا مجموعات"],
["grp.nameLabel","出口组名称","Group Name","グループ名","Gruppenname","اسم المجموعة"],
["grp.namePh","例如：AI 专线、日韩媒体","e.g. AI Line, Media","例：AI専用","z. B. AI-Leitung","مثل: خط AI"],
["grp.nodesLabel","节点池（多选）","Node Pool","ノード選択","Knotenpool","تجمع العقد"],
["grp.poolHint","仅在所选 {count} 个节点内调度","Routes strictly within {count} nodes","{count}ノード内で切替","Nur in {count} Knoten","ضمن {count} عقد فقط"],
["grp.strategy","调度策略","Strategy","切替戦略","Strategie","الاستراتيجية"],
["grp.strat.fastest","最快优先","Fastest","最速","Schnellster","الأسرع"],
["grp.strat.failover","故障转移","Failover","切替","Ausfallsicher","تبديل تلقائي"],
["grp.strat.load_balance","负载均衡","Load Balance","分散","Lastverteilung","توازن الحمل"],
["grp.outage","全部不可用时","On Outage","全断時","Bei Ausfall","عند الانقطاع"],
["grp.out.strict_hold","严格守池","Strict Hold","プール厳守","Pool halten","التزام صارم"],
["grp.out.fallback_default","回退默认","Fallback","既定へ","Standard","افتراضي"],
["grp.nodesCount","{count} 节点","{count} nodes","{count}件","{count} Knoten","{count} عقد"],
["grp.save","保存出口组","Save Group","保存","Speichern","حفظ"],
["grp.capsule","多出口并发 · {count} 个出口组","Multi-Exit · {count} groups","マルチ出口·{count}組","Multi-Exit · {count}","مخارج متعددة · {count}"],
["grp.borrowed"," · {count} 圈子"," · {count} circles"," · {count}圏"," · {count} Kreise"," · {count} دوائر"],
["settings.fbSub","所有数据先本地脱敏并展示完整明文，勾选确认后才提交。","Sanitized locally with full plaintext preview before approval.","匿名化後に全文確認してから送信。","Lokal bereinigt mit Klartextvorschau.","تنقيح محلي مع معاينة قبل الإرسال."],
["fb.title","提交反馈","Submit Feedback","フィードバック","Feedback","إرسال ملاحظات"],
["fb.sub","严禁静默上报：请先查看下方脱敏明文，勾选确认后再提交。","Zero silent upload: inspect sanitized plaintext and confirm.","無断送信なし：匿名化全文を確認し同意。","Kein stiller Versand: Klartext bestätigen.","بلا إرسال صامت: راجع النص وأكد."],
["fb.kind.bug","问题反馈","Bug","不具合","Fehler","مشكلة"],
["fb.kind.feature","功能建议","Feature","要望","Vorschlag","اقتراح"],
["fb.kind.friction","使用卡点","Friction","卡点","Hürde","صعوبة"],
["fb.summaryPh","描述问题或建议（链接与个人路径将自动脱敏）…","Describe issue or suggestion (auto-redacted)...","問題や要望を入力（自動マスク）…","Problem oder Idee (auto-geschwärzt)...","صف المشكلة (تنقيح تلقائي)..."],
["fb.contactPh","可选联系方式（默认匿名）","Optional contact (anonymous)","連絡先（任意）","Kontakt (optional)","تواصل اختياري"],
["fb.includeEnv","附带脱敏环境摘要","Include sanitized env","匿名環境情報を添付","Umgebung beifügen","إرفاق ملخص البيئة"],
["fb.previewBtn","生成脱敏预览","Preview","プレビュー","Vorschau","معاينة"],
["fb.previewTitle","脱敏后完整明文预览","Sanitized Plaintext Preview","匿名化済み全文プレビュー","Bereinigter Klartext","معاينة النص المنقح"],
["fb.previewOk","已脱敏校验（{count} 处）","Verified ({count} stripped)","検証済（{count}件）","Geprüft ({count})","موثق ({count})"],
["fb.previewEmpty","输入描述并点击「生成脱敏预览」查看完整明文。","Enter summary and click Preview to inspect payload.","入力してプレビューを押してください。","Text eingeben und Vorschau klicken.","أدخل الوصف واضغط معاينة."],
["fb.consent","我已查看上方脱敏明文，确认不含个人隐私并同意提交","I reviewed the sanitized plaintext and consent to submit","匿名化済み全文を確認し送信に同意します","Ich habe den Klartext geprüft und stimme zu","راجعت النص المنقح وأوافق على الإرسال"],
["fb.relayBtn","一键匿名直传","Anonymous Relay","匿名送信","Anonym senden","إرسال مجهول"],
["fb.githubBtn","打开预填 GitHub","GitHub","GitHub","GitHub","GitHub"],
["fb.emailBtn","邮件","Email","メール","E-Mail","بريد"],
["fb.copyBtn","复制诊断包","Copy Bundle","コピー","Kopieren","نسخ"],
["fb.sentOk","反馈已提交（{id}）","Submitted ({id})","送信済（{id}）","Gesendet ({id})","تم الإرسال ({id})"],
["fb.copiedOk","已复制脱敏诊断包","Copied sanitized bundle","コピーしました","Paket kopiert","تم النسخ"]
];
var DICTS = {};
(function () {
var i, j;
for (j = 0; j < DICT_LOCALES.length; j += 1) DICTS[DICT_LOCALES[j]] = {};
for (i = 0; i < DICT_ROWS.length; i += 1) {
var r = DICT_ROWS[i];
for (j = 0; j < DICT_LOCALES.length; j += 1) {
if (r[j + 1]) DICTS[DICT_LOCALES[j]][r[0]] = r[j + 1];
}
}
})();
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
