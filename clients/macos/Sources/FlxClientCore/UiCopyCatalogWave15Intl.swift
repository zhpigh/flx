// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 15B international UI copy tables (`ja`, `de`, `ar`).
/// Strictly zero emoji, zero competitor names, named `{var}` placeholders only.
internal enum UiCopyCatalogWave15Intl {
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
        "ja": [
            "add.placeholder": "サブスクリプションURL、ノードリンク、または設定を貼り付け…",
            "add.scan_camera": "カメラでスキャン",
            "add.choose_qr_image": "QR画像を選択",
            "add.drop_qr_hint": "QR画像をドロップして読み取り",
            "add.qr_detected": "QRコードを読み取りました",
            "add.qr_not_found": "画像内に有効なQRコードが見つかりませんでした",
            "add.qr_camera_title": "QRコードをスキャン",
            "add.qr_camera_hint": "サブスクリプションやノードのQRコードをカメラに向けてください",
            "add.qr_camera_denied": "カメラ権限がありません。システム設定で許可するかQR画像を選択してください。",
            "add.qr_camera_unavailable": "カメラが見つかりません。QR画像を選択またはドロップしてください。",
            "add.qr_close": "閉じる",
            "subs.manage": "購読管理",
            "subs.manager_title": "購読管理とクリーンアップ",
            "subs.empty": "保存済みの購読はありません。「+」から購読リンクを追加してください。",
            "subs.refresh_one": "この購読を更新",
            "subs.delete": "購読を削除",
            "subs.delete_confirm_title": "この購読を削除しますか？",
            "subs.delete_confirm_body": "「{group}」と含まれる {count} 件のノードを削除します。",
            "subs.removed": "購読 {group} を削除しました（{count} 件のノードを削除）",
            "subs.clear_manual": "手動ノードを全削除",
            "subs.clear_manual_confirm_title": "手動ノードをすべて削除しますか？",
            "subs.clear_manual_confirm_body": "未分類の手動ノード {count} 件をすべて削除します。",
            "subs.manual_cleared": "{count} 件の手動ノードを削除しました",
            "subs.clean_timeout": "タイムアウトノードを整理",
            "subs.timeout_cleaned": "{count} 件のタイムアウトノードを削除しました",
            "subs.no_timeout_nodes": "整理対象のタイムアウトノードはありません",
            "subs.expires": "期限 {date}",
            "subs.node_count": "{count} ノード",
            "subs.maintenance_section": "ノード整理",
            "subs.list_section": "保存済みの購読",
            "subs.close": "完了",
            "nodes.info_badge": "情報",
            "err.daemon_unreachable": "ローカルの flx サービスに接続できません。",
            "err.internal": "処理中にエラーが発生しました。再試行してください。",
            "err.rpc_timeout": "応答がタイムアウトしました。ネットワークを確認して再試行してください。",
            "err.next_start_daemon": "ローカルサービスの復帰を待って再試行してください。",
            "err.next_retry": "ネットワーク接続を確認して再試行してください。",
            "err.sub_dns_failed": "購読ホスト {host} の名前解決に失敗しました。ネットワークを確認してください。",
            "err.sub_fetch_timeout": "{host} からの購読取得がタイムアウトしました。",
            "err.sub_http_error": "購読サーバー {host} が HTTP {status} を返しました。",
            "err.sub_ssrf_blocked": "安全保護により購読ホスト {host} をブロックしました（非公開または予約アドレス）。",
            "err.sub_fetch_failed": "{host} からの購読取得に失敗しました。URLと接続を確認してください。"
        ],
        "de": [
            "add.placeholder": "Abo-Link, Knoten-Link oder Konfiguration einfuegen...",
            "add.scan_camera": "QR scannen",
            "add.choose_qr_image": "QR-Bild",
            "add.drop_qr_hint": "QR-Bild zum Erkennen hier ablegen",
            "add.qr_detected": "QR-Code erkannt",
            "add.qr_not_found": "Kein gueltiger QR-Code im Bild gefunden",
            "add.qr_camera_title": "QR-Code scannen",
            "add.qr_camera_hint": "Kamera auf einen Abo- oder Knoten-QR-Code richten",
            "add.qr_camera_denied": "Kamerazugriff verweigert. In den Systemeinstellungen erlauben oder ein QR-Bild waehlen.",
            "add.qr_camera_unavailable": "Keine Kamera gefunden. Bitte ein QR-Bild auswaehlen oder hineinziehen.",
            "add.qr_close": "Schliessen",
            "subs.manage": "Abonnements",
            "subs.manager_title": "Abonnements & Bereinigung",
            "subs.empty": "Noch keine gespeicherten Abonnements. Mit + einen Abo-Link hinzufuegen.",
            "subs.refresh_one": "Abonnement aktualisieren",
            "subs.delete": "Abonnement loeschen",
            "subs.delete_confirm_title": "Abonnement loeschen?",
            "subs.delete_confirm_body": "\"{group}\" und alle {count} zugehoerigen Knoten entfernen?",
            "subs.removed": "Abonnement {group} entfernt ({count} Knoten geloescht)",
            "subs.clear_manual": "Eigene Knoten leeren",
            "subs.clear_manual_confirm_title": "Eigene Knoten leeren?",
            "subs.clear_manual_confirm_body": "Alle {count} manuell hinzugefuegten Knoten entfernen?",
            "subs.manual_cleared": "{count} eigene Knoten geloescht",
            "subs.clean_timeout": "Timeout-Knoten entfernen",
            "subs.timeout_cleaned": "{count} Timeout-Knoten entfernt",
            "subs.no_timeout_nodes": "Keine Timeout-Knoten vorhanden",
            "subs.expires": "Ablauf {date}",
            "subs.node_count": "{count} Knoten",
            "subs.maintenance_section": "Knotenbereinigung",
            "subs.list_section": "Gespeicherte Abonnements",
            "subs.close": "Fertig",
            "nodes.info_badge": "Info",
            "err.daemon_unreachable": "Der lokale flx-Dienst ist derzeit nicht erreichbar.",
            "err.internal": "Die Anfrage ist fehlgeschlagen. Bitte erneut versuchen.",
            "err.rpc_timeout": "Zeitueberschreitung beim Warten auf Antwort. Bitte Netzwerk pruefen.",
            "err.next_start_daemon": "Warten Sie auf die Wiederverbindung des lokalen Dienstes.",
            "err.next_retry": "Netzwerkverbindung pruefen und erneut versuchen.",
            "err.sub_dns_failed": "Host {host} konnte nicht aufgeloest werden. Bitte Netzwerk pruefen.",
            "err.sub_fetch_timeout": "Zeitueberschreitung beim Laden des Abos von {host}.",
            "err.sub_http_error": "Abo-Server {host} antwortete mit HTTP {status}.",
            "err.sub_ssrf_blocked": "Abo-Host {host} blockiert (private oder reservierte Adresse).",
            "err.sub_fetch_failed": "Abo von {host} konnte nicht geladen werden. URL und Netzwerk pruefen."
        ],
        "ar": [
            "add.placeholder": "الصق رابط اشتراك أو رابط عقدة أو محتوى إعداد…",
            "add.scan_camera": "مسح بالكاميرا",
            "add.choose_qr_image": "صورة QR",
            "add.drop_qr_hint": "أفلت صورة QR هنا للتعرف عليها",
            "add.qr_detected": "تم التعرف على رمز QR",
            "add.qr_not_found": "لم يتم العثور على رمز QR صالح في الصورة",
            "add.qr_camera_title": "مسح رمز QR",
            "add.qr_camera_hint": "وجّه الكاميرا نحو رمز QR للاشتراك أو العقدة",
            "add.qr_camera_denied": "إذن الكاميرا غير مفعّل. فعّله من إعدادات النظام أو اختر صورة QR.",
            "add.qr_camera_unavailable": "لم يتم العثور على كاميرا. اختر صورة QR أو اسحبها هنا.",
            "add.qr_close": "إغلاق",
            "subs.manage": "الاشتراكات",
            "subs.manager_title": "إدارة الاشتراكات والتنظيف",
            "subs.empty": "لا توجد اشتراكات محفوظة بعد. اضغط + لإضافة رابط اشتراك.",
            "subs.refresh_one": "تحديث هذا الاشتراك",
            "subs.delete": "حذف الاشتراك",
            "subs.delete_confirm_title": "تأكيد حذف الاشتراك؟",
            "subs.delete_confirm_body": "سيتم حذف \"{group}\" وجميع العقد ({count}) التابعة له.",
            "subs.removed": "تم حذف الاشتراك {group} وإزالة {count} عقدة",
            "subs.clear_manual": "مسح العقد اليدوية",
            "subs.clear_manual_confirm_title": "تأكيد مسح العقد اليدوية؟",
            "subs.clear_manual_confirm_body": "سيتم حذف جميع العقد اليدوية ({count}) غير المصنّفة.",
            "subs.manual_cleared": "تم مسح {count} عقدة يدوية",
            "subs.clean_timeout": "تنظيف العقد المنتهية المهلة",
            "subs.timeout_cleaned": "تم حذف {count} عقدة منتهية المهلة",
            "subs.no_timeout_nodes": "لا توجد عقد منتهية المهلة للتنظيف",
            "subs.expires": "ينتهي {date}",
            "subs.node_count": "{count} عقدة",
            "subs.maintenance_section": "تنظيف العقد",
            "subs.list_section": "الاشتراكات المحفوظة",
            "subs.close": "تم",
            "nodes.info_badge": "معلومة",
            "err.daemon_unreachable": "خدمة flx المحلية غير متاحة حاليًا.",
            "err.internal": "فشل تنفيذ الطلب. يرجى المحاولة مرة أخرى.",
            "err.rpc_timeout": "انتهت مهلة الاستجابة. يرجى التحقق من الشبكة والمحاولة مجددًا.",
            "err.next_start_daemon": "يرجى انتظار عودة الخدمة المحلية ثم المحاولة مجددًا.",
            "err.next_retry": "تحقق من اتصال الشبكة ثم أعد المحاولة.",
            "err.sub_dns_failed": "تعذر تحليل نطاق الاشتراك {host}؛ تحقق من الشبكة وحاول لاحقًا.",
            "err.sub_fetch_timeout": "انتهت مهلة جلب الاشتراك من {host}؛ حاول مجددًا بعد قليل.",
            "err.sub_http_error": "أعاد خادم الاشتراك {host} خطأ HTTP {status}.",
            "err.sub_ssrf_blocked": "تم حظر مضيف الاشتراك {host} لأنه يشير إلى عنوان خاص أو محجوز.",
            "err.sub_fetch_failed": "تعذر جلب الاشتراك من {host}؛ تحقق من الشبكة والرابط."
        ]
    ]
}
