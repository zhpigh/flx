// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 15B subscription management, QR import, info-node badge, and localized transport/subscription
/// error copy (`en`, `zh-Hans`, `zh-Hant`).
/// Strictly zero emoji, zero competitor names, named `{var}` placeholders only.
internal enum UiCopyCatalogWave15 {
    static var allEnglishKeys: Set<String> {
        Set(tables["en"]?.keys ?? Dictionary<String, String>().keys)
    }

    static func hasKey(_ key: String, tag: String) -> Bool {
        tables[tag]?[key] != nil
    }

    static func translate(
        key: String,
        tag: String,
        params: [String: String] = [:]
    ) -> String? {
        guard let table = tables[tag], let template = table[key] else {
            return nil
        }
        return GlobalLocaleStore.interpolate(template, params: params)
    }

    static var allTablesForAudit: [String: [String: String]] { tables }

    private static let tables: [String: [String: String]] = [
        "en": [
            "add.placeholder": "Paste a subscription URL, node link, or config...",
            "add.scan_camera": "Scan QR",
            "add.choose_qr_image": "QR Image",
            "add.drop_qr_hint": "Drop a QR image here to recognize",
            "add.qr_detected": "QR code recognized",
            "add.qr_not_found": "No valid QR code found in the image",
            "add.qr_camera_title": "Scan QR Code",
            "add.qr_camera_hint": "Point your camera at a subscription or node QR code",
            "add.qr_camera_denied": "Camera permission is off. Enable camera access in System Settings or choose a QR image.",
            "add.qr_camera_unavailable": "No camera detected. Choose or drop a QR image instead.",
            "add.qr_close": "Close",
            "subs.manage": "Subscriptions",
            "subs.manager_title": "Subscriptions & Cleanup",
            "subs.empty": "No saved subscriptions yet. Click + to add a subscription link.",
            "subs.refresh_one": "Refresh Subscription",
            "subs.delete": "Delete Subscription",
            "subs.delete_confirm_title": "Delete Subscription?",
            "subs.delete_confirm_body": "Remove \"{group}\" and all {count} node(s) in this subscription?",
            "subs.removed": "Removed subscription {group} ({count} nodes removed)",
            "subs.clear_manual": "Clear Manual Nodes",
            "subs.clear_manual_confirm_title": "Clear Manual Nodes?",
            "subs.clear_manual_confirm_body": "Remove all {count} manually added node(s)?",
            "subs.manual_cleared": "Cleared {count} manual node(s)",
            "subs.clean_timeout": "Clean Timed-Out Nodes",
            "subs.timeout_cleaned": "Removed {count} timed-out node(s)",
            "subs.no_timeout_nodes": "No timed-out nodes to clean",
            "subs.expires": "Expires {date}",
            "subs.node_count": "{count} nodes",
            "subs.maintenance_section": "Node Cleanup",
            "subs.list_section": "Saved Subscriptions",
            "subs.close": "Done",
            "nodes.info_badge": "Info",
            "err.daemon_unreachable": "Local flx service is currently unreachable.",
            "err.internal": "Request failed due to an unexpected local error. Please retry.",
            "err.rpc_timeout": "Request timed out while waiting for a response. Please check your network and retry.",
            "err.next_start_daemon": "Wait for the local service to reconnect and try again.",
            "err.next_retry": "Check your network connection and retry.",
            "err.sub_dns_failed": "Unable to resolve subscription host {host}; check your network or try again later.",
            "err.sub_fetch_timeout": "Timed out while fetching subscription from {host}; retry shortly.",
            "err.sub_http_error": "Subscription server {host} returned HTTP {status}.",
            "err.sub_ssrf_blocked": "Blocked subscription host {host} because it resolves to a private or reserved address.",
            "err.sub_fetch_failed": "Failed to fetch subscription from {host}; check network connectivity and URL."
        ],
        "zh-Hans": [
            "add.placeholder": "粘贴订阅链接、节点链接或配置内容…",
            "add.scan_camera": "摄像头扫码",
            "add.choose_qr_image": "选择二维码图片",
            "add.drop_qr_hint": "松开以识别二维码图片",
            "add.qr_detected": "已识别二维码内容",
            "add.qr_not_found": "未在图片中识别到有效二维码",
            "add.qr_camera_title": "扫描二维码",
            "add.qr_camera_hint": "将订阅或节点二维码对准摄像头",
            "add.qr_camera_denied": "未获得摄像头权限，请在系统设置中开启或改用选择二维码图片。",
            "add.qr_camera_unavailable": "未检测到可用摄像头，请改用选择或拖入二维码图片。",
            "add.qr_close": "关闭",
            "subs.manage": "管理订阅",
            "subs.manager_title": "订阅管理与清理",
            "subs.empty": "暂无已保存的订阅，点击「+」粘贴订阅链接即可添加。",
            "subs.refresh_one": "刷新此订阅",
            "subs.delete": "删除订阅",
            "subs.delete_confirm_title": "确认删除此订阅？",
            "subs.delete_confirm_body": "将同步删除「{group}」及其包含的全部 {count} 个节点。",
            "subs.removed": "已删除订阅 {group}，同步清理 {count} 个节点",
            "subs.clear_manual": "清空自建节点",
            "subs.clear_manual_confirm_title": "确认清空自建节点？",
            "subs.clear_manual_confirm_body": "将移除全部 {count} 个未分组的自建节点。",
            "subs.manual_cleared": "已清空 {count} 个自建节点",
            "subs.clean_timeout": "清理超时节点",
            "subs.timeout_cleaned": "已清理 {count} 个超时节点",
            "subs.no_timeout_nodes": "当前没有需要清理的超时节点",
            "subs.expires": "到期 {date}",
            "subs.node_count": "{count} 个节点",
            "subs.maintenance_section": "无效节点清理",
            "subs.list_section": "已保存的订阅",
            "subs.close": "完成",
            "nodes.info_badge": "信息",
            "err.daemon_unreachable": "本机 flx 服务暂不可达，请稍候重试。",
            "err.internal": "请求处理失败，请检查日志或稍后重试。",
            "err.rpc_timeout": "请求响应超时，请检查网络连接后重试。",
            "err.next_start_daemon": "请等待本机服务自动恢复后重试。",
            "err.next_retry": "请检查网络连接后重试。",
            "err.sub_dns_failed": "无法解析订阅域名 {host}，请检查网络连接或稍后重试。",
            "err.sub_fetch_timeout": "拉取订阅 {host} 超时，请稍后重试。",
            "err.sub_http_error": "订阅服务器 {host} 返回了 HTTP {status} 错误。",
            "err.sub_ssrf_blocked": "出于安全防护已拦截订阅地址 {host}（解析为非公网或受限地址）。",
            "err.sub_fetch_failed": "从 {host} 拉取订阅失败，请检查网络连接或订阅链接。"
        ],
        "zh-Hant": [
            "add.placeholder": "貼上訂閱連結、節點連結或設定內容…",
            "add.scan_camera": "鏡頭掃碼",
            "add.choose_qr_image": "選擇 QR 圖片",
            "add.drop_qr_hint": "放開以辨識 QR 圖片",
            "add.qr_detected": "已辨識 QR 內容",
            "add.qr_not_found": "未在圖片中辨識到有效 QR 碼",
            "add.qr_camera_title": "掃描 QR 碼",
            "add.qr_camera_hint": "將訂閱或節點 QR 碼對準鏡頭",
            "add.qr_camera_denied": "未取得鏡頭權限，請在系統設定中開啟或改選 QR 圖片。",
            "add.qr_camera_unavailable": "未偵測到可用鏡頭，請改用選擇或拖入 QR 圖片。",
            "add.qr_close": "關閉",
            "subs.manage": "管理訂閱",
            "subs.manager_title": "訂閱管理與清理",
            "subs.empty": "尚無已儲存的訂閱，點擊「+」貼上訂閱連結即可新增。",
            "subs.refresh_one": "重新整理此訂閱",
            "subs.delete": "刪除訂閱",
            "subs.delete_confirm_title": "確認刪除此訂閱？",
            "subs.delete_confirm_body": "將同步刪除「{group}」及其包含的全部 {count} 個節點。",
            "subs.removed": "已刪除訂閱 {group}，同步清理 {count} 個節點",
            "subs.clear_manual": "清空自建節點",
            "subs.clear_manual_confirm_title": "確認清空自建節點？",
            "subs.clear_manual_confirm_body": "將移除全部 {count} 個未分組的自建節點。",
            "subs.manual_cleared": "已清空 {count} 個自建節點",
            "subs.clean_timeout": "清理逾時節點",
            "subs.timeout_cleaned": "已清理 {count} 個逾時節點",
            "subs.no_timeout_nodes": "目前沒有需要清理的逾時節點",
            "subs.expires": "到期 {date}",
            "subs.node_count": "{count} 個節點",
            "subs.maintenance_section": "無效節點清理",
            "subs.list_section": "已儲存的訂閱",
            "subs.close": "完成",
            "nodes.info_badge": "資訊",
            "err.daemon_unreachable": "本機 flx 服務暫時無法連線，請稍後重試。",
            "err.internal": "請求處理失敗，請檢查日誌或稍後重試。",
            "err.rpc_timeout": "請求回應逾時，請檢查網路連線後重試。",
            "err.next_start_daemon": "請等待本機服務自動恢復後重試。",
            "err.next_retry": "請檢查網路連線後重試。",
            "err.sub_dns_failed": "無法解析訂閱網域 {host}，請檢查網路連線或稍後重試。",
            "err.sub_fetch_timeout": "拉取訂閱 {host} 逾時，請稍後重試。",
            "err.sub_http_error": "訂閱伺服器 {host} 回傳 HTTP {status} 錯誤。",
            "err.sub_ssrf_blocked": "基於安全防護已攔截訂閱位址 {host}（解析為非公網或受限位址）。",
            "err.sub_fetch_failed": "從 {host} 拉取訂閱失敗，請檢查網路連線或訂閱連結。"
        ]
    ]
}
