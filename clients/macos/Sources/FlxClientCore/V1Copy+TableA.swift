// SPDX-License-Identifier: Apache-2.0

import Foundation

extension V1Copy {
    /// Part A packed UTF-8 table (zh\ten\tja\ttw): Navigation, Home, Topology, Proxy Nodes & Rules.
    internal static let packedA: String = """
首页	Home	ホーム	首頁
代理	Proxy	プロキシ	代理
组网	Mesh	メッシュ	組網
反馈	Feedback	フィードバック	回饋
设置	Settings	設定	設定
返回	Back	戻る	返回
通用	General	一般	一般
开放接入	Open Access	オープンアクセス	開放存取
系统权限	Permissions	システム権限	系統權限
操作日志	Activity Log	操作ログ	操作紀錄
高级	Advanced	詳細	進階
关于	About	このアプリについて	關於
快速搜索设置项	Quick search settings	設定をクイック検索	快速搜尋設定項
搜索操作记录…	Search activity log…	操作ログを検索…	搜尋操作紀錄…
总览	Overview	概要	總覽
拓扑	Topology	トポロジー	拓撲
全部测速	Test All	すべて計測	全部測速
测速中…	Testing…	計測中…	測速中…
节点与规则 ›	Nodes & Rules ›	ノードとルール ›	節點與規則 ›
尚未添加订阅或节点	No subscriptions or nodes yet	サブスクリプションやノードがありません	尚未新增訂閱或節點
当前互联网走系统原生直连	Traffic currently uses direct system connection	現在はシステムの直接接続を使用しています	目前網際網路使用系統原生直連
+ 添加订阅或节点	+ Add Subscription or Node	+ サブスク / ノードを追加	+ 新增訂閱或節點
{0} 个局域网 · {1}/{2} 台设备在线	{0} LAN · {1}/{2} online	{0} LAN · {1}/{2} オンライン	{0} 個區域網路 · {1}/{2} 台裝置在線
+ 配对设备	+ Pair Device	+ デバイスをペアリング	+ 配對裝置
管理组网 ›	Manage Mesh ›	メッシュを管理 ›	管理組網 ›
尚未配对其他设备	No paired devices yet	ペアリング済みデバイスがありません	尚未配對其他裝置
把手机、家里电脑连进同一私密虚拟局域网，随时直连互通	Connect phones and computers into one private mesh LAN	スマホやPCをプライベートLANで安全に直結	將手機與電腦連入同一私密虛擬區域網路，隨時直連互通
默认局域网	Default LAN	デフォルトLAN	預設區域網路
{0}/{1} 在线	{0}/{1} online	{0}/{1} オンライン	{0}/{1} 在線
已停用	Disabled	無効	已停用
在线	Online	オンライン	在線
离线	Offline	オフライン	離線
本机	This device	このデバイス	本機
中继转发 {0}	Relayed {0}	リレー {0}	中繼轉發 {0}
P2P直连 {0}	P2P Direct {0}	P2P 直結 {0}	P2P 直連 {0}
已复制 IP：{0}	Copied IP: {0}	IP をコピーしました: {0}	已複製 IP：{0}
点击复制 IP：{0}	Click to copy IP: {0}	クリックして IP をコピー: {0}	點擊複製 IP：{0}
点击复制 IP	Click to copy IP	クリックして IP をコピー	點擊複製 IP
代理已开启	Proxy Enabled	プロキシ有効	代理已開啟
代理已关闭	Proxy Off	プロキシ無効	代理已關閉
关闭代理	Turn off proxy	プロキシをオフ	關閉代理
开启代理	Turn on proxy	プロキシをオン	開啟代理
当前不经过代理，全部流量走系统原生直连	Proxy is off; all traffic connects directly	プロキシ無効・すべての通信は直接接続	目前不經過代理，全部流量走系統原生直連
按分流规则自动决定代理或直连	Automatically routes proxy or direct by rules	ルールに従ってプロキシと直接接続を自動振り分け	依分流規則自動決定代理或直連
全部流量经代理转发	All traffic routed through proxy	すべての通信をプロキシ経由で転送	全部流量經代理轉發
全部流量直连，不经过代理	All traffic connects directly without proxy	すべての通信を直接接続	全部流量直連，不經過代理
系统代理	System Proxy	システムプロキシ	系統代理
虚拟网卡	Virtual NIC	仮想NIC (TUN)	虛擬網卡
接管经过系统代理的应用流量	Routes apps honoring macOS System Proxy	システムプロキシ対応アプリの通信を転送	接管經過系統代理的應用流量
接管全部包括不遵循系统代理的应用流量	Routes all traffic including non-proxy apps	非対応アプリを含む全通信を仮想NICで転送	接管全部包括不遵循系統代理的應用流量
首次启用虚拟网卡需授予系统网络扩展权限	Virtual NIC requires macOS Network Extension permission	仮想NICの初回利用にはネットワーク拡張権限が必要です	首次啟用虛擬網卡需授予系統網路擴充權限
暂用系统代理	Use System Proxy	システムプロキシを使う	暫用系統代理
一键授权	Authorize	許可する	一鍵授權
代理模式	Mode	モード	代理模式
规则 · 默认	Rule · Default	ルール · 標準	規則 · 預設
{0} 条分流规则	{0} rules	{0} 件のルール	{0} 條分流規則
全部流量走代理	All via proxy	すべてプロキシ	全部流量走代理
全部流量直连	All direct	すべて直接	全部流量直連
出口范围	Exit Scope	出口範囲	出口範圍
单个指定节点	Pinned Node	単一ノード固定	單個指定節點
全部节点	All Nodes	すべてのノード	全部節點
已固定单节点	Pinned to single node	単一ノードに固定中	已固定單節點
共 {0} 个可用节点	{0} nodes available	{0} 件のノード利用可能	共 {0} 個可用節點
全部节点（{0}）	All Nodes ({0})	すべてのノード ({0})	全部節點（{0}）
节点策略	Strategy	選択戦略	節點策略
手动固定	Manual	手動固定	手動固定
故障转移	Failover	フェイルオーバー	故障轉移
速度优先	Fastest	最速優先	速度優先
固定走已指定的单节点	Always use the selected node	選択したノードを固定使用	固定走已指定的單節點
主节点异常时自动切换	Auto-switches if primary fails	障害時に自動で切替	主節點異常時自動切換
自动选择延迟最低节点	Auto-picks lowest latency node	最小遅延ノードを自動選択	自動選擇延遲最低節點
当前出口节点	Active Exit	現在の出口	目前出口節點
已关闭	Off	オフ	已關閉
开启代理后生效	Active when proxy is on	プロキシ有効時に適用	開啟代理後生效
系统原生直连	Direct System	システム直接接続	系統原生直連
设备组网	Mesh Network	メッシュネットワーク	裝置組網
点击配对新设备	Click to pair a device	クリックしてペアリング	點擊配對新裝置
{0} · 本机	{0} · This device	{0} · このデバイス	{0} · 本機
代理出口 · {0}	Proxy Exit · {0}	プロキシ出口 · {0}	代理出口 · {0}
启用后自动分流	Auto-routes when enabled	有効化後に自動振り分け	啟用後自動分流
互联网直连	Direct Internet	直接インターネット	網際網路直連
全局代理模式	Global proxy mode	グローバルモード	全域代理模式
规则直连分流	Rule direct bypass	ルール直接接続	規則直連分流
当前全部流量直连	All traffic direct	全通信が直接接続	目前全部流量直連
默认局域网 · 100.64.1.0/24	Default LAN · 100.64.1.0/24	デフォルトLAN · 100.64.1.0/24	預設區域網路 · 100.64.1.0/24
畅通	Healthy	良好	暢通
偏弱	Degraded	やや不安定	偏弱
无流量	Idle	待機	無流量
缩小	Zoom Out	縮小	縮小
点击复位缩放	Reset zoom	ズームをリセット	點擊重設縮放
放大	Zoom In	拡大	放大
复位	Reset	リセット	重設
复位视角	Reset view	表示をリセット	重設視角
节点	Nodes	ノード	節點
规则	Rules	ルール	規則
新增订阅	Add Subscription	サブスクを追加	新增訂閱
新增节点	Add Node	ノードを追加	新增節點
粘贴链接 / 扫码导入	Paste Link / Scan QR	リンク貼付 / QRスキャン	貼上連結 / 掃碼匯入
订阅管理与清理	Manage & Clean Subscriptions	サブスク管理と整理	訂閱管理與清理
新增订阅或节点	Add subscription or node	サブスクまたはノードを追加	新增訂閱或節點
全部刷新	Refresh All	すべて更新	全部重新整理
全部展开	Expand All	すべて展開	全部展開
全部收起	Collapse All	すべて折りたたむ	全部收合
新增规则	Add Rule	ルールを追加	新增規則
退出命中测试	Exit Rule Test	テストを終了	結束命中測試
命中测试	Test Rule Match	マッチテスト	命中測試
分流规则库管理	Rule Database & Rule-Sets	ルールDB管理	分流規則庫管理
暂无订阅或节点	No Subscriptions or Nodes	サブスクまたはノードがありません	暫無訂閱或節點
导入订阅链接或添加单个节点后即可启用代理	Import a subscription URL or add a node to start	サブスクURLをインポートするかノードを追加してください	匯入訂閱連結或新增單個節點後即可啟用代理
添加订阅或节点	Add Subscription or Node	サブスク / ノードを追加	新增訂閱或節點
全部订阅	All Subscriptions	全サブスク	全部訂閱
全部订阅（{0}）	All Subscriptions ({0})	全サブスク ({0})	全部訂閱（{0}）
默认排序	Default Order	標準順	預設排序
按延迟升序	Latency (Fastest)	遅延が低い順	依延遲升序
按名称排序	Name (A–Z)	名前順	依名稱排序
搜索订阅或节点...	Search subscriptions or nodes…	サブスクやノードを検索…	搜尋訂閱或節點…
没有匹配的节点	No matching nodes	一致するノードがありません	沒有符合的節點
没有匹配的订阅或节点	No matching subscriptions or nodes	一致するサブスクやノードがありません	沒有符合的訂閱或節點
手动节点	Manual Nodes	手動ノード	手動節點
{0} 节点	{0} nodes	{0} ノード	{0} 節點
{0} / {1} 节点	{0} / {1} nodes	{0} / {1} ノード	{0} / {1} 節點
出口	Exit	出口	出口
设为出口	Set as Exit	出口に設定	設為出口
立即刷新	Refresh Now	今すぐ更新	立即重新整理
编辑	Edit	編集	編輯
复制域名	Copy Host	ドメインをコピー	複製網域
已复制链接域名	Copied subscription host	ドメインをコピーしました	已複製連結網域
删除	Delete	削除	刪除
测速该订阅全部节点	Test all nodes in subscription	このサブスクの全ノードを計測	測速該訂閱全部節點
立即刷新订阅	Refresh subscription now	このサブスクを更新	立即重新整理訂閱
测速全部手动节点	Test all manual nodes	手動ノードをすべて計測	測速全部手動節點
已用 {0}/{1} GB	Used {0}/{1} GB	使用済 {0}/{1} GB	已用 {0}/{1} GB
到期 {0}	Expires {0}	期限 {0}	到期 {0}
长期有效	No expiry	無期限	長期有效
重试	Retry	再試行	重試
刷新 {0}	Updated {0}	更新 {0}	更新 {0}
刚刚	just now	たった今	剛剛
{0} 分钟前	{0}m ago	{0}分前	{0} 分鐘前
{0} 小时前	{0}h ago	{0}時間前	{0} 小時前
{0} 天前	{0}d ago	{0}日前	{0} 天前
该订阅下暂无节点	No nodes in this subscription	このサブスクにノードがありません	該訂閱下暫無節點
超时	Timeout	タイムアウト	逾時
测速	Test Latency	遅延計測	測速
复制链接	Copy Link	リンクをコピー	複製連結
已复制节点链接	Copied node link	ノードリンクをコピーしました	已複製節點連結
更多操作	More actions	その他の操作	更多操作
直连	Direct	直接	直連
拦截	Block	ブロック	攔截
点击修改连接方式与使用节点	Click to edit rule action and exit	クリックしてルールを編集	點擊修改連線方式與使用節點
未配置节点	No Nodes	ノード未設定	未設定節點
自动最优	Auto Fastest	自動最速	自動最優
默认规则	Default Rules	標準ルール	預設規則
默认规则（{0}）	Default Rules ({0})	標準ルール ({0})	預設規則（{0}）
恢复默认推荐规则	Restore Recommended Rules	推奨ルールを復元	恢復預設推薦規則
应用	App	アプリ	應用
地址	Host	アドレス	位址
输入应用名称测试命中（如 Cursor、WeChat）...	Enter app name to test (e.g. Cursor, Slack)…	アプリ名を入力してテスト (例: Cursor)…	輸入應用名稱測試命中（如 Cursor、WeChat）…
输入域名或 IP 测试命中（如 claude.ai、baidu.com）...	Enter domain or IP to test (e.g. claude.ai)…	ドメインまたはIPを入力 (例: claude.ai)…	輸入網域或 IP 測試命中（如 claude.ai、baidu.com）…
命中 #{0} · {1}	Matched #{0} · {1}	一致 #{0} · {1}	命中 #{0} · {1}
命中兜底 · {0}	Matched Fallback · {0}	フォールバック一致 · {0}	命中兜底 · {0}
退出测试	Exit test	テストを終了	結束測試
全部	All	すべて	全部
搜索规则、地址、应用或节点...	Search rules, domains, apps, or exits…	ルール・ドメイン・アプリ・ノードを検索…	搜尋規則、位址、應用或節點…
域名命中预演	Match Preview	一致プレビュー	網域命中預演
定位高亮	Highlight	ハイライト	定位高亮
+ 建规则	+ Add Rule	+ ルール作成	+ 建規則
没有匹配的规则	No matching rules	一致するルールがありません	沒有符合的規則
内置规则库（GeoSite / GeoIP）· {0}{1}	Built-in Rule DB (GeoSite / GeoIP) · {0}{1}	内蔵ルールDB (GeoSite / GeoIP) · {0}{1}	內建規則庫（GeoSite / GeoIP）· {0}{1}
 · 已关联 {0} 个远程集	 · {0} remote sets	 · リモート {0} 件	 · 已關聯 {0} 個遠端集
管理	Manage	管理	管理
检查更新	Check Updates	アップデートを確認	檢查更新
命中	Match	一致	命中
上移	Move Up	上へ移動	上移
下移	Move Down	下へ移動	下移
兜底规则	Fallback Rule	フォールバック	兜底規則
代理（默认出口）	Proxy (Default Exit)	プロキシ (標準出口)	代理（預設出口）
国内常见网站	China Direct	中国サイト直接	國內常見網站
局域网与私网	LAN & Private	LAN・プライベート	區域網路與私網
敏感直连（银行与内网）	Sensitive Direct (Banking & Intranet)	銀行・社内ネット直接	敏感直連（銀行與內網）
国外常见网站	Global Websites	海外サイト	國外常見網站
流媒体服务	Streaming Media	動画配信	串流媒體服務
AI 服务	AI Services	AI サービス	AI 服務
广告与追踪	Ads & Trackers	広告・トラッカー	廣告與追蹤
微信	WeChat	WeChat	微信
"""
}
