// SPDX-License-Identifier: Apache-2.0

import Foundation

extension V1Copy {
    /// Part B packed UTF-8 table (zh\ten\tja\ttw): Mesh, Modals, Settings, Feedback, Menubar.
    internal static let packedB: String = """
编辑节点	Edit Node	ノードを編集	編輯節點
节点名称	Node Name	ノード名	節點名稱
例如：香港专线 01	e.g. Hong Kong 01	例: 香港 01	例如：香港專線 01
协议	Protocol	プロトコル	協定
服务器地址	Server Host	サーバーアドレス	伺服器位址
端口	Port	ポート	連接埠
高级协议参数与链式跳板	Advanced protocol & relay hop	詳細プロトコル設定とリレー経由	進階協定參數與鏈式跳板
UUID / 密码 / 凭据	UUID / Password / Credential	UUID / パスワード / 認証情報	UUID / 密碼 / 憑證
仅加密保存在本机钥匙串	Stored encrypted in local Keychain only	ローカルのキーチェーンに暗号化保存	僅加密儲存在本機鑰匙圈
传输与加密	Transport & Security	トランスポートと暗号化	傳輸與加密
SNI 伪装域名	TLS SNI	TLS SNI	SNI 偽裝網域
前置跳板（链式代理）	Dialer Proxy (Chain Hop)	前置プロキシ (チェーン)	前置跳板（鏈式代理）
先经另一节点转发再连此节点，用于落地解锁	Route through another node first	別のノードを経由してこのノードに接続	先經另一節點轉發再連此節點，用於落地解鎖
无（直连）	None (Direct)	なし (直接)	無（直連）
取消	Cancel	キャンセル	取消
保存	Save	保存	儲存
编辑订阅	Edit Subscription	サブスクを編集	編輯訂閱
订阅名称	Subscription Name	サブスク名	訂閱名稱
例如：主力线路	e.g. Primary Line	例: メイン回線	例如：主力線路
订阅链接	Subscription URL	サブスクURL	訂閱連結
自动刷新	Auto Refresh	自動更新	自動重新整理
每 24 小时	Every 24 hours	24時間ごと	每 24 小時
每 6 小时	Every 6 hours	6時間ごと	每 6 小時
每 1 小时	Every 1 hour	1時間ごと	每 1 小時
关闭	Off	オフ	關閉
更多拉取选项	More Fetch Options	取得オプション	更多拉取選項
更新网络路径	Fetch Path	取得経路	更新網路路徑
订阅域名被屏蔽时可切换经代理更新	Switch to Via Proxy if subscription host is blocked	ブロック時はプロキシ経由で取得	訂閱網域被封鎖時可切換經代理更新
自动	Auto	自動	自動
经代理	Via Proxy	プロキシ経由	經代理
请求标识（UA）	User-Agent	User-Agent	請求識別（UA）
兼容校验客户端类型的订阅源	For providers that check client User-Agent	クライアント種別を判定する配信元向け	相容校驗用戶端類型的訂閱來源
默认	Default	標準	預設
小火箭	Shadowrocket	Shadowrocket	Shadowrocket
当前版本	Current Version	現在のバージョン	目前版本
覆盖国内直连、海外常用、广告拦截等基础规则	Covers regional direct, global proxy, and ad blocking	国内直接・海外プロキシ・広告ブロックを網羅	涵蓋國內直連、海外常用、廣告攔截等基礎規則
立即更新	Update Now	今すぐ更新	立即更新
自动更新	Auto Update	自動更新	自動更新
每天	Daily	毎日	每天
每周	Weekly	毎週	每週
手动	Manual	手動	手動
规则库地址（支持自定义或镜像源）	Database Source URL (custom or mirror)	ルールDB URL (カスタム/ミラー対応)	規則庫位址（支援自訂或鏡像來源）
恢复默认	Reset Default	デフォルトに戻す	恢復預設
已恢复默认规则库源	Restored default rule DB URL	標準ルールDB URLに戻しました	已恢復預設規則庫來源
远程规则集（{0}）	Remote Rule-Sets ({0})	リモートルールセット ({0})	遠端規則集（{0}）
收起	Collapse	閉じる	收合
+ 新增规则集	+ Add Rule-Set	+ ルールセット追加	+ 新增規則集
规则集名称，如：游戏加速 / 公司内网	Name, e.g. Gaming / Corp Intranet	名称 (例: ゲーム / 社内LAN)	規則集名稱，如：遊戲加速 / 公司內網
添加	Add	追加	新增
暂无远程规则集，点右上角可订阅外部规则	No remote rule-sets yet. Click top-right to add.	リモートルールセットはまだありません	暫無遠端規則集，點右上角可訂閱外部規則
{0} 条	{0} rules	{0} 件	{0} 條
刷新	Refresh	更新	重新整理
内置开源规则库（GeoSite / GeoIP）	Built-in Open Rule DB (GeoSite / GeoIP)	内蔵オープンソースDB (GeoSite / GeoIP)	內建開源規則庫（GeoSite / GeoIP）
完成	Done	完了	完成
全部设备	All Devices	全デバイス	全部裝置
全部设备（{0}）	All Devices ({0})	全デバイス ({0})	全部裝置（{0}）
默认局域网（{0}）	Default LAN ({0})	デフォルトLAN ({0})	預設區域網路（{0}）
配对新设备	Pair New Device	デバイスをペアリング	配對新裝置
输入配对码	Enter Pairing Code	ペアリングコード入力	輸入配對碼
新增局域网	New LAN	新規LAN作成	新增區域網路
刷新设备状态	Refresh Devices	状態を更新	重新整理裝置狀態
扫码配对	Scan QR to Pair	QRスキャンでペアリング	掃碼配對
已断开	Offline	オフライン	已中斷
搜索设备名称或 IP...	Search device name or IP…	デバイス名またはIPを検索…	搜尋裝置名稱或 IP…
共 {0} 台 · {1} 在线 · {2} 个局域网	{0} devices · {1} online · {2} LAN	{0} 台 · {1} オンライン · {2} LAN	共 {0} 台 · {1} 在線 · {2} 個區域網路
{0} 在线 · {1} 离线	{0} online · {1} offline	{0} オンライン · {1} オフライン	{0} 在線 · {1} 離線
配对设备	Pair Device	ペアリング	配對裝置
共享内网	Subnet	サブネット	共享內網
隐身	Stealth	ステルス	隱身
复制虚拟 IP	Copy Virtual IP	仮想IPをコピー	複製虛擬 IP
没有匹配的设备	No matching devices	一致するデバイスがありません	沒有符合的裝置
当前局域网仅有本机	Only this device is in the LAN	このLANには本機のみです	目前區域網路僅有本機
配对另一台装有 flx 的设备即可组成私密虚拟局域网	Pair another device running flx to form a private mesh LAN	flx を入れた別のデバイスとペアリングしてください	配對另一台裝有 flx 的裝置即可組成私密虛擬區域網路
本机设置	This Device	本機設定	本機設定
编辑设备	Edit Device	デバイス編集	編輯裝置
设备名称	Device Name	デバイス名	裝置名稱
例如：MacBook Pro	e.g. MacBook Pro	例: MacBook Pro	例如：MacBook Pro
所属局域网与各网专属 IP	LANs & Virtual IPs	所属LANと仮想IP	所屬區域網路與專屬 IP
网络共享与隐私	Sharing & Privacy	共有とプライバシー	網路共享與隱私
允许已组网设备借道上网（出口节点）	Allow paired devices to use as Exit Node	出口ノードとして他デバイスの通信を中継	允許已組網裝置借道上網（出口節點）
已配对的手机、电脑等 flx 设备，出门在外也能经此设备访问外网	Paired devices can route internet traffic via this device	ペア済みデバイスが外出先から本機経由で接続可能	已配對的手機、電腦等裝置外出也能經此裝置存取外網
共享所在物理内网	Advertise Local Subnet	ローカルサブネット共有	共享所在實體內網
出门也能访问此设备旁边的路由器、NAS 或打印机	Access routers, NAS, or printers on this LAN remotely	外出先からルーターやNASにアクセス可能	出門也能存取此裝置旁的路由器、NAS 或印表機
例如：192.168.1.0/24（多个网段用逗号分隔）	e.g. 192.168.1.0/24 (comma-separated)	例: 192.168.1.0/24 (カンマ区切り)	例如：192.168.1.0/24（多個網段以逗號分隔）
隐身模式	Stealth Mode	ステルスモード	隱身模式
本机仍可正常连接其他设备，但拒绝其他设备主动访问本机	Outbound mesh works; inbound peer connections blocked	他デバイスへの接続は可能・外部からの接続は拒否	本機仍可正常連線其他裝置，但拒絕其他裝置主動存取本機
跟随系统	System	システム	跟隨系統
浅色	Light	ライト	淺色
深色	Dark	ダーク	深色
外观与语言	Appearance & Language	外観と言語	外觀與語言
外观	Appearance	外観	外觀
选择系统、浅色或深色模式	Choose System, Light, or Dark mode	システム・ライト・ダークを選択	選擇系統、淺色或深色模式
语言	Language	言語	語言
界面语言设置	App display language	アプリの表示言語	介面語言設定
启动与更新	Startup & Updates	起動とアップデート	啟動與更新
开机自动启动	Launch at Login	ログイン時に起動	開機自動啟動
登录 macOS 时自动在后台启动 flx	Automatically start flx in background on login	macOS ログイン時にバックグラウンドで自動起動	登入 macOS 時自動在背景啟動 flx
自动检查更新	Auto-Check Updates	自動アップデート確認	自動檢查更新
有新版本可用时在应用内提示更新	Notify in-app when a new release is available	新バージョン公開時にアプリ内で通知	有新版本可用時在應用內提示更新
日常使用保持默认即可，仅在给其他软件接代理或特殊网络环境下调整。	Defaults work for daily use; adjust only for local proxy tools or special networks.	通常はデフォルトのままで問題ありません。特殊な環境のみ調整してください。	日常使用保持預設即可，僅在給其他軟體接代理或特殊網路環境下調整。
网络与代理	Network & Proxy	ネットワークとプロキシ	網路與代理
备份与重置	Backup & Reset	バックアップとリセット	備份與重設
流量接管方式	Traffic Takeover	通信の取得方式	流量接管方式
本机代理端口	Local Proxy Port	ローカルプロキシポート	本機代理連接埠
给终端命令行、浏览器插件等手动填写本机代理地址（127.0.0.1:端口）	For terminal or browser tools (127.0.0.1:port)	ターミナルや拡張機能向けローカルアドレス (127.0.0.1:port)	供終端指令列、瀏覽器外掛手動填寫本機代理位址
复制	Copy	コピー	複製
已复制 {0}	Copied {0}	{0} をコピーしました	已複製 {0}
允许同 Wi-Fi 未装 flx 的设备经此端口代理	Allow LAN devices to use this proxy port	同一Wi-Fiの他デバイスにこのポートを公開	允許同 Wi-Fi 未裝 flx 的裝置經此連接埠代理
供 Switch、PS5、电视等无法安装 flx 的同网设备手填本机 IP 与端口使用	For consoles or TVs that cannot install flx	Switch・PS5・TV など flx 非対応機器向け	供 Switch、PS5、電視等無法安裝 flx 的同網裝置使用
加密域名解析	Encrypted DNS	暗号化 DNS	加密網域解析
用加密通道查询网址，避免运营商劫持或网页打不开	Encrypt DNS lookups to prevent hijacking	暗号化DNSで改ざんや接続障害を防止	用加密通道查詢網址，避免電信商劫持
自动（推荐）	Auto (Recommended)	自動 (推奨)	自動（推薦）
强制加密（DoH）	Force DoH	DoH を強制	強制加密（DoH）
系统	System	システム	系統
备用中转服务器	Backup Relay Server	予備リレーサーバー	備用中轉伺服器
两台设备无法直接点对点连通时，改走自建中转节点，留空则自动选择	Used when P2P fails; leave empty for auto	P2P不可時に使用。空欄で自動選択	兩台裝置無法直連時使用，留空則自動選擇
留空自动	Auto if empty	空欄で自動	留空自動
配置加密备份与换机迁移	Encrypted Backup & Migration	暗号化バックアップと移行	設定加密備份與換機遷移
将订阅、规则与组网身份打包为本机 .flxbackup 加密文件，换机一键恢复	Export subscriptions, rules, and mesh identity as .flxbackup	サブスク・ルール・メッシュIDを .flxbackup に暗号化保存	將訂閱、規則與組網身分打包為 .flxbackup 加密檔
导出	Export	書き出し	匯出
导入	Import	読み込み	匯入
重置偏好设置	Reset Preferences	設定をリセット	重設偏好設定
恢复上方所有默认项，不会删除你的订阅、节点和已配对设备	Resets preferences above without deleting nodes or devices	上の項目のみ初期化（ノードやデバイスは保持）	恢復上方所有預設項，不會刪除你的訂閱、節點和已配對裝置
全平台代理与私密设备组网	Cross-Platform Proxy & Private Mesh Network	クロスプラットフォーム プロキシ & プライベートメッシュ	全平台代理與私密裝置組網
版本	Version	バージョン	版本
已是最新	Up to Date	最新です	已是最新
当前已是最新版本	You are on the latest version	最新バージョンを使用中です	目前已是最新版本
隐私说明	Privacy	プライバシー	隱私說明
本地优先 · 零流量留存	Local-first · Zero Traffic Logging	ローカル優先 · トラフィック保存なし	本機優先 · 零流量留存
开源协议	License	ライセンス	開源授權
项目主页	Homepage	ホームページ	專案首頁
问题反馈	Feedback	フィードバック	問題回饋
提交反馈	Send Feedback	フィードバックを送る	提交回饋
接入	Connect	接続	接入
能力	Capabilities	機能	能力
权限	Permissions	権限	權限
调用记录	Audit Log	呼び出し履歴	呼叫紀錄
通过 MCP 与命令行向外部 AI 客户端及终端安全开放 flx 能力，开箱即用。	Safely expose flx to AI clients via MCP and terminal CLI out of the box.	MCP と CLI を通じて外部 AI クライアントやターミナルへ安全に開放します。	透過 MCP 與指令列向外部 AI 用戶端及終端安全開放 flx 能力。
本地直连（stdio）	Local Direct (stdio)	ローカル直結 (stdio)	本機直連（stdio）
本机 AI 直接拉起进程通信，不开放网络端口，最安全（推荐）	Local AI spawns flx directly with no open port (recommended)	ポートを開かずに直接プロセス通信（推奨）	本機 AI 直接啟動行程通訊，不開放網路連接埠（推薦）
HTTP 接口	HTTP Endpoint	HTTP エンドポイント	HTTP 介面
本机 127.0.0.1:{0} 与已勾选虚拟局域网可访问	Accessible on 127.0.0.1:{0} and selected mesh LANs	127.0.0.1:{0} と選択したLANからアクセス可能	本機 127.0.0.1:{0} 與已勾選虛擬區域網路可存取
开启后默认允许本机访问，可按虚拟局域网白名单开放	Allows localhost by default, plus optional mesh LAN allowlist	有効時はローカル許可、LANホワイトリスト指定可能	開啟後預設允許本機存取，可依虛擬區域網路白名單開放
按虚拟局域网白名单控制	Mesh LAN Allowlist	仮想LANホワイトリスト	依虛擬區域網路白名單控制
单次调用超时（秒）	Per-Call Timeout (sec)	呼び出しタイムアウト (秒)	單次呼叫逾時（秒）
防止外部 AI 测速或抓包长时间占用连接，0 表示不限时	Prevents long-running AI tool calls; 0 disables timeout	AIツールの長時間占有を防止（0で無制限）	防止外部 AI 測速或抓包長時間佔用連線，0 表示不限時
客户端接入配置	Client Integration Snippet	クライアント接続設定	用戶端接入設定
已复制 MCP 接入配置	Copied MCP config snippet	MCP 設定をコピーしました	已複製 MCP 接入設定
MCP 接入	MCP Access	MCP 接続	MCP 接入
命令行接入（CLI）	Command Line (CLI)	コマンドライン (CLI)	指令列接入（CLI）
终端命令 flx	Terminal CLI `flx`	ターミナルコマンド `flx`	終端指令 flx
已安装	Installed	インストール済	已安裝
未安装	Not Installed	未インストール	未安裝
安装后打开终端即可直接输入 flx 控制代理、测速与组网	Run `flx` directly in Terminal to control proxy, speed-test, and mesh	ターミナルから `flx` でプロキシや計測を直接操作可能	安裝後開啟終端即可直接輸入 flx 控制代理、測速與組網
卸载命令	Uninstall CLI	アンインストール	解除安裝指令
安装到终端	Install CLI	CLIをインストール	安裝到終端
已启用 {0}	Enabled {0}	{0} を有効化しました	已啟用 {0}
已停用终端命令 flx	Uninstalled terminal `flx` link	ターミナルコマンド flx を無効化しました	已停用終端指令 flx
查看代理与组网实时状态	Inspect live proxy & mesh status	プロキシとメッシュの状態を表示	檢視代理與組網即時狀態
并发测试全部节点延迟	Test latency across all nodes	全ノードの遅延を同時計測	並發測試全部節點延遲
切换分流模式（rule / global / direct）	Switch routing mode (rule / global / direct)	モード切替 (rule / global / direct)	切換分流模式（rule / global / direct）
复制命令	Copy command	コマンドをコピー	複製指令
已复制：{0}	Copied: {0}	コピーしました: {0}	已複製：{0}
读	Read	読取	讀
写	Write	書込	寫
危	High	高危険	危
搜索 62 项能力、命令或接口名…	Search 62 capabilities, commands, or RPCs…	62 件の機能・コマンドを検索…	搜尋 62 項能力、指令或介面名…
全部关闭	Disable All	すべて無効	全部關閉
全部开启	Enable All	すべて有効	全部開啟
共 {0} 组能力 · 已开启 {1} / {2} 项	{0} groups · {1} / {2} enabled	{0} グループ · {1} / {2} 有効	共 {0} 組能力 · 已開啟 {1} / {2} 項
全局默认权限	Global Default Permission	グローバル標準権限	全域預設權限
按资源访问控制	Per-Resource Overrides	リソース別アクセス制御	依資源存取控制
禁止	Deny All	禁止	禁止
只读	Read Only	読取専用	唯讀
需批准	Ask Approval	承認が必要	需核准
自动放行	Auto Allow	自動許可	自動放行
拒绝所有外部 AI/CLI 调用	Deny all external AI and CLI calls	すべての外部AI/CLI呼び出しを拒否	拒絕所有外部 AI/CLI 呼叫
仅允许查询状态、测速与日志	Allow status, latency tests, and read-only logs only	状態確認・計測・ログ閲覧のみ許可	僅允許查詢狀態、測速與日誌
写入与高危操作需经本机弹窗批准（推荐）	Writes and high-risk actions require local approval (recommended)	書込や高リスク操作は本機で承認が必要（推奨）	寫入與高危操作需經本機彈窗核准（推薦）
信任的外部客户端可直接执行已开启能力	Trusted clients can run enabled capabilities directly	信頼済みクライアントは有効な機能を直接実行可能	信任的外部用戶端可直接執行已開啟能力
跟随全局	Follow Global	グローバルに従う	跟隨全域
订阅与节点配置	Subscriptions & Nodes	サブスクとノード	訂閱與節點設定
分流规则与规则库	Routing Rules & Rule DB	ルーティングルール	分流規則與規則庫
虚拟局域网与配对设备	Mesh LAN & Paired Devices	メッシュLANとデバイス	虛擬區域網路與配對裝置
系统代理与虚拟网卡	System Proxy & Virtual NIC	システムプロキシと仮想NIC	系統代理與虛擬網卡
代理与节点	Proxy & Nodes	プロキシとノード	代理與節點
订阅管理	Subscriptions	サブスクリプション管理	訂閱管理
私密组网	Private Mesh	プライベートメッシュ	私密組網
诊断与日志	Diagnostics & Logs	診断とログ	診斷與日誌
系统、配置与备份	System, Config & Backup	システム・設定・バックアップ	系統、設定與備份
网络扩展	Network Extension	ネットワーク拡張	網路擴充
创建虚拟网卡并分配局域网 IP，承载设备组网隧道与按应用分流。	Creates virtual NIC and mesh IP for tunnels and per-app routing.	仮想NICを作成し、メッシュやアプリ別ルーティングを実現します。	建立虛擬網卡並分配區域網路 IP，承載裝置組網通道與依應用分流。
系统设置 → 通用 → 登录项与扩展 → 网络扩展	System Settings → General → Login Items & Extensions → Network Extensions	システム設定 → 一般 → ログイン項目と機能拡張 → ネットワーク拡張	系統設定 → 一般 → 登入項目與延伸功能 → 網路延伸功能
本地网络	Local Network	ローカルネットワーク	區域網路
在同一 Wi-Fi / 局域网下自动发现设备，实现毫秒级内网直连。	Discovers peers on the same Wi-Fi/LAN for millisecond direct links.	同一Wi-Fi内のデバイスを検出し、低遅延で直結します。	在同一 Wi-Fi / 區域網路下自動探索裝置，實現毫秒級內網直連。
系统设置 → 隐私与安全性 → 本地网络 → flx	System Settings → Privacy & Security → Local Network → flx	システム設定 → プライバシーとセキュリティ → ローカルネットワーク → flx	系統設定 → 隱私權與安全性 → 區域網路 → flx
允许在后台	Background Activity	バックグラウンド実行	允許在背景執行
关闭主窗口后保持组网与代理在后台持续运行，不中断连接。	Keeps proxy and mesh running smoothly after closing the window.	ウィンドウを閉じてもバックグラウンドで接続を維持します。	關閉主視窗後保持組網與代理在背景持續執行，不中斷連線。
系统设置 → 通用 → 登录项与扩展 → 允许在后台	System Settings → General → Login Items & Extensions → Allow in Background	システム設定 → 一般 → ログイン項目と機能拡張 → バックグラウンド	系統設定 → 一般 → 登入項目與延伸功能 → 允許在背景執行
摄像头	Camera	カメラ	相機
扫描订阅链接二维码或另一台设备的配对二维码。	Scans subscription or device-pairing QR codes.	サブスクやペアリング用のQRコードをスキャンします。	掃描訂閱連結二維碼或另一台裝置的配對二維碼。
系统设置 → 隐私与安全性 → 摄像头 → flx	System Settings → Privacy & Security → Camera → flx	システム設定 → プライバシーとセキュリティ → カメラ → flx	系統設定 → 隱私權與安全性 → 相機 → flx
通知	Notifications	通知	通知
新设备首次配对确认、订阅到期及流量预警提醒。	Pairing requests, subscription expiry, and traffic alerts.	ペアリング承認・サブスク期限・通信量アラートを通知します。	新裝置首次配對確認、訂閱到期及流量預警提醒。
系统设置 → 通知 → flx	System Settings → Notifications → flx	システム設定 → 通知 → flx	系統設定 → 通知 → flx
已授权	Granted	許可済	已授權
去授权	Authorize	設定を開く	去授權
刷新状态	Refresh	状態を更新	重新整理狀態
仅在使用对应功能时引导开启，启动时不打扰。	Prompted only when needed — zero nagging on launch.	必要な機能を使う時だけ案内します。	僅在使用對應功能時引導開啟，啟動時不打擾。
从系统设置切回 flx 后，权限状态会自动刷新并立即生效。	Permission status refreshes automatically when returning from System Settings.	システム設定から戻ると自動的に状態が更新されます。	從系統設定切回 flx 後，權限狀態會自動更新並立即生效。
已重新检测全部系统权限状态	Refreshed all system permission statuses	システム権限の状態を再確認しました	已重新檢測全部系統權限狀態
已验证「{0}」权限生效中	Verified “{0}” permission is active	「{0}」の権限は有効です	已驗證「{0}」權限生效中
已打开「{0}」	Opened “{0}”	「{0}」を開きました	已開啟「{0}」
点击实测该权限是否真实生效	Click to verify this permission live	クリックして権限を検証	點擊實測該權限是否真實生效
前往：{0}	Open: {0}	開く: {0}	前往：{0}
反馈与建议	Feedback & Suggestions	フィードバックと提案	回饋與建議
感谢你的反馈	Thanks for your feedback	フィードバックありがとうございます	感謝你的回饋
我们已收到这条内容，会尽快查看并持续改进。	We received your report and will review it promptly.	内容を受け付けました。改善に役立てます。	我們已收到這則內容，會盡快檢視並持續改進。
好的	OK	OK	好的
说说遇到的问题，或任何建议与想法…	Describe an issue or share any suggestion…	問題点やご提案をご記入ください…	說說遇到的問題，或任何建議與想法…
+ 添加截图	+ Add Screenshot	+ スクショを追加	+ 新增截圖
+ 添加截图 ({0}/4)	+ Add Screenshot ({0}/4)	+ スクショ ({0}/4)	+ 新增截圖 ({0}/4)
选择图片，或直接按 ⌘V 粘贴截图	Choose an image or press ⌘V to paste	画像を選択、または ⌘V で貼り付け	選擇圖片，或直接按 ⌘V 貼上截圖
联系方式（选填）	Contact (optional)	連絡先 (任意)	聯絡方式（選填）
附带基础运行信息	Include basic diagnostics	基本診断情報を含める	附帶基礎執行資訊
仅含版本、系统与异常记录，不含账号密码或浏览记录	Version, OS, and error logs only — no passwords or browsing history	バージョン・OS・エラーのみ（パスワードや履歴は含みません）	僅含版本、系統與異常紀錄，不含帳號密碼或瀏覽紀錄
查看	Preview	表示	檢視
软件版本	App Version	バージョン	軟體版本
系统环境	System	OS環境	系統環境
未开启	Off	無効	未開啟
隐私保护	Privacy	プライバシー	隱私保護
已隐藏敏感信息	Secrets redacted	機密情報は自動マスク済	已隱藏敏感資訊
发送	Send	送信	傳送
交流群	Community	コミュニティ	交流群
邮件	Email	メール	郵件
已复制邮箱：feedback@flx.dev	Copied email: feedback@flx.dev	メールをコピーしました: feedback@flx.dev	已複製信箱：feedback@flx.dev
已粘贴图片：{0}	Pasted image: {0}	画像を貼り付けました: {0}	已貼上圖片：{0}
打开主窗口	Open Main Window	メインウィンドウを開く	開啟主視窗
退出	Quit	終了	結束
已开启 · {0}	On · {0}	有効 · {0}	已開啟 · {0}
已关闭 · 系统直连	Off · Direct	無効 · 直接接続	已關閉 · 系統直連
+ 添加	+ Add	+ 追加	+ 新增
全局	Global	グローバル	全域
出口节点	Exit Node	出口ノード	出口節點
已关闭（开启代理后生效）	Off (enable proxy to activate)	無効 (プロキシONで有効)	已關閉（開啟代理後生效）
接管方式	Takeover	取得方式	接管方式
配对	Pair	ペア	配對
{0} 个局域网 · {1}/{2} 在线	{0} LAN · {1}/{2} online	{0} LAN · {1}/{2} オンライン	{0} 個區域網路 · {1}/{2} 在線
高危变更已拦截 · 需本机确认	High-risk change blocked · confirmation required	高リスク変更を保留・本機確認が必要	高危變更已攔截 · 需本機確認
更新外观主题偏好	Updated appearance preference	外観テーマを更新	更新外觀主題偏好
更新界面语言偏好	Updated language preference	表示言語を更新	更新介面語言偏好
修改本机代理端口	Updated local proxy port	ローカルプロキシポートを変更	修改本機代理連接埠
修改局域网共享代理	Updated LAN proxy sharing	LANプロキシ共有を変更	修改區域網路共享代理
修改断网保护开关	Updated kill switch	キルスイッチを変更	修改斷網保護開關
恢复配置到历史快照	Restored configuration snapshot	設定スナップショットを復元	恢復設定至歷史快照
"""
}
