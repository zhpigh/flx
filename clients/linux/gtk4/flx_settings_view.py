#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Pushed 6-tab Settings view (General / Open Access / Permissions / Logs / Advanced / About) for Linux GTK4."""

from __future__ import annotations

from typing import Any, Callable, Dict, List

from flx_i18n_packs import ensure_pack_async
from flx_i18n_ui import build_language_selector_model
from flx_v1_models import LINUX_SYSTEM_PERMISSIONS, V1_SETTINGS_TABS
from flx_v1_state import FlxDesktopState


def build_settings_view_model(state: FlxDesktopState) -> Dict[str, Any]:
    """Declarative 6-tab pushed Settings model for Linux Desktop."""
    t = state.t
    tab_labels = {
        "general": t("通用", "General"),
        "open_access": t("开放接入", "Open Access"),
        "permissions": t("系统权限", "Permissions"),
        "logs": t("操作日志", "Activity Log"),
        "advanced": t("高级", "Advanced"),
        "about": t("关于", "About"),
    }
    return {
        "back_label": t("返回", "Back"),
        "active_tab": state.settings_tab,
        "tabs": [
            {"id": tid, "label": tab_labels[tid], "selected": state.settings_tab == tid}
            for tid in V1_SETTINGS_TABS
        ],
        "general": {
            "startup": [
                {"id": "launch_at_login", "label": t("开机自启动", "Launch at Login"), "value": state.general_prefs["launch_at_login"]},
                {"id": "silent_to_tray", "label": t("静默启动到菜单栏", "Start Minimized to Tray"), "value": state.general_prefs["silent_to_tray"]},
                {"id": "on_close_action", "label": t("关闭主窗口时", "When Closing Window"), "value": state.general_prefs["on_close_action"]},
                {"id": "tray_show_speed", "label": t("菜单栏显示实时网速", "Show Live Speed in Tray"), "value": state.general_prefs["tray_show_speed"]},
            ],
            "language": build_language_selector_model(state.locale_preference, state.locale),
        },
        "open_access": {
            "subtab": state.open_access_subtab,
            "subtabs": [
                {"id": "connect", "label": t("接入", "Connect")},
                {"id": "capabilities", "label": t("能力", "Capabilities")},
                {"id": "permissions", "label": t("权限", "Permissions")},
            ],
            "stdio_enabled": state.open_access.stdio_enabled,
            "http_enabled": state.open_access.http_enabled,
            "http_port": state.open_access.http_port,
            "timeout_sec": state.open_access.timeout_sec,
            "http_lan_circles": list(state.open_access.http_lan_circles),
        },
        "permissions": list(LINUX_SYSTEM_PERMISSIONS),
        "audit_count": len(state.audit_log),
        "advanced": dict(state.advanced_prefs),
        "about": {
            "version": "1.0.0",
            "privacy": t(
                "订阅地址、节点凭据、组网私钥与 AI API Key 均加密保存在本机系统钥匙串，不经过任何云端账号同步。",
                "Subscriptions, credentials, mesh private keys, and AI API keys stay encrypted locally with zero cloud sync.",
            ),
        },
    }


def build_gtk_settings_view(
    gtk: Any,
    state: FlxDesktopState,
    on_back: Callable[[], None],
    on_apply_theme: Callable[[str], None],
    on_locale_changed: Callable[[str], None],
) -> Any:
    """Build full pushed 6-tab GTK4 Settings screen (`← 返回` + 6 tabs + 30-lang picker + spinner)."""
    t = state.t
    model = build_settings_view_model(state)
    shell = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=0, hexpand=True, vexpand=True)

    # Left settings sidebar
    side = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
    side.add_css_class("flx-sidebar")
    side.set_size_request(164, -1)
    for edge, px in (("top", 12), ("bottom", 12), ("start", 8), ("end", 8)):
        getattr(side, f"set_margin_{edge}")(px)

    back_b = gtk.Button(label=f"← {model['back_label']}")
    back_b.add_css_class("flx-nav-item")
    back_b.connect("clicked", lambda _b: on_back())
    side.append(back_b)

    for tab in model["tabs"]:
        tb = gtk.Button(label=tab["label"])
        tb.add_css_class("flx-nav-item")
        if tab["selected"]:
            tb.add_css_class("flx-nav-active")
        tb.connect("clicked", lambda _b, tid=tab["id"]: (setattr(state, "settings_tab", tid), state.notify()))
        side.append(tb)
    shell.append(side)

    # Right tab content
    body = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=12, hexpand=True)
    for edge, px in (("top", 18), ("bottom", 18), ("start", 22), ("end", 22)):
        getattr(body, f"set_margin_{edge}")(px)

    cur = state.settings_tab
    if cur == "general":
        # Startup & Tray card (Desktop-only controls)
        card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        card.add_css_class("flx-card")
        for key, lbl in (
            ("launch_at_login", t("开机自启动", "Launch at Login")),
            ("silent_to_tray", t("静默启动到菜单栏", "Start Minimized to Tray")),
            ("tray_show_speed", t("菜单栏显示实时网速", "Show Live Speed in Tray")),
        ):
            r = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
            r.append(gtk.Label(label=lbl, xalign=0.0, hexpand=True))
            sw = gtk.Switch(active=bool(state.general_prefs[key]))
            sw.connect("notify::active", lambda s, _p, k=key: state.general_prefs.__setitem__(k, bool(s.get_active())))
            r.append(sw)
            card.append(r)

        close_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        close_row.append(gtk.Label(label=t("关闭主窗口时", "When Closing Window"), xalign=0.0, hexpand=True))
        for cid, clbl in (("tray", t("驻留菜单栏", "Minimize to Tray")), ("quit", t("直接退出", "Quit App"))):
            cb = gtk.Button(label=clbl)
            if state.general_prefs["on_close_action"] == cid:
                cb.add_css_class("flx-seg-active")
            cb.connect("clicked", lambda _b, v=cid: (state.general_prefs.__setitem__("on_close_action", v), state.notify()))
            close_row.append(cb)
        card.append(close_row)
        body.append(card)

        # Appearance + 30-option Language Picker with monochrome Gtk.Spinner
        lang_card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        lang_card.add_css_class("flx-card")
        app_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        app_row.append(gtk.Label(label=t("外观", "Appearance"), xalign=0.0, hexpand=True))
        for tid, tlbl in (("system", t("系统", "System")), ("light", t("浅色", "Light")), ("dark", t("深色", "Dark"))):
            ab = gtk.Button(label=tlbl)
            if state.theme_id == tid:
                ab.add_css_class("flx-seg-active")
            ab.connect("clicked", lambda _b, x=tid: on_apply_theme(x))
            app_row.append(ab)
        lang_card.append(app_row)

        lang_model = model["general"]["language"]
        lang_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        lang_row.append(gtk.Label(label=t("语言", "Language"), xalign=0.0, hexpand=True))
        spinner = gtk.Spinner()
        spinner.set_visible(bool(lang_model["show_spinner"]))
        if lang_model["show_spinner"]:
            spinner.start()
        lang_row.append(spinner)

        lang_btn = gtk.MenuButton(label=next((o["label"] for o in lang_model["options"] if o["selected"]), "System") + " ⌄")
        lpop = gtk.Popover()
        lbox = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=2)
        for opt in lang_model["options"]:
            ob = gtk.Button(label=opt["label"])
            def _pick_lang(_b: Any, code: str = opt["code"], p: Any = lpop) -> None:
                p.popdown()
                state.locale_preference = code
                spinner.set_visible(True)
                spinner.start()
                started = ensure_pack_async(code, lambda _ok: on_locale_changed(code))
                if not started:
                    spinner.stop()
                    spinner.set_visible(False)
                    on_locale_changed(code)
            ob.connect("clicked", _pick_lang)
            lbox.append(ob)
        lscroll = gtk.ScrolledWindow(child=lbox)
        lscroll.set_size_request(200, 260)
        lpop.set_child(lscroll)
        lang_btn.set_popover(lpop)
        lang_row.append(lang_btn)
        lang_card.append(lang_row)
        body.append(lang_card)

    elif cur == "open_access":
        oa = model["open_access"]
        seg = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=4)
        seg.add_css_class("flx-track")
        for st in oa["subtabs"]:
            sb = gtk.Button(label=st["label"])
            if oa["subtab"] == st["id"]:
                sb.add_css_class("flx-seg-active")
            sb.connect("clicked", lambda _b, sid=st["id"]: (setattr(state, "open_access_subtab", sid), state.notify()))
            seg.append(sb)
        body.append(seg)
        card = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        card.add_css_class("flx-card")
        card.append(gtk.Label(label=f"MCP stdio: {'ON' if oa['stdio_enabled'] else 'OFF'} · HTTP :{oa['http_port']} · {oa['timeout_sec']}s", xalign=0.0))
        cp_b = gtk.Button(label=t("复制接入地址", "Copy Endpoint"))
        cp_b.connect("clicked", lambda _b: state.show_toast(f"http://127.0.0.1:{oa['http_port']}/mcp"))
        card.append(cp_b)
        body.append(card)

    elif cur == "permissions":
        for perm in model["permissions"]:
            pc = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=4)
            pc.add_css_class("flx-card")
            pc.append(gtk.Label(label=f"{perm['title']} ({perm['technical_key']})", xalign=0.0))
            pc.append(gtk.Label(label=perm["detail"], xalign=0.0, wrap=True))
            body.append(pc)

    elif cur == "logs":
        bar = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        bar.append(gtk.Entry(hexpand=True, placeholder_text=t("搜索操作日志...", "Search activity log...")))
        exp_b = gtk.Button(label=t("导出日志", "Export Log"))
        exp_b.connect("clicked", lambda _b: state.show_toast(t("已导出脱敏操作日志", "Exported redacted activity log")))
        bar.append(exp_b)
        body.append(bar)
        for ent in state.audit_log[:20]:
            er = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
            er.add_css_class("flx-card")
            er.append(gtk.Label(label=f"[{ent.timestamp}] {ent.actor} · {ent.action}: {ent.detail}", xalign=0.0, hexpand=True))
            body.append(er)

    elif cur == "advanced":
        adv = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        adv.add_css_class("flx-card")
        adv.append(gtk.Label(label=f"DNS: {state.advanced_prefs['dns_mode']} · Port: {state.advanced_prefs['proxy_port']}", xalign=0.0))
        brow = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
        b_exp = gtk.Button(label=t("导出备份 (.flxbackup)", "Export Backup (.flxbackup)"))
        b_exp.connect("clicked", lambda _b: state.show_toast(t("备份已导出", "Backup exported")))
        b_imp = gtk.Button(label=t("导入备份", "Import Backup"))
        b_imp.connect("clicked", lambda _b: state.show_toast(t("备份已导入", "Backup imported")))
        b_rst = gtk.Button(label=t("恢复默认设置", "Reset Defaults"))
        b_rst.add_css_class("flx-danger")
        b_rst.connect("clicked", lambda _b: state.show_toast(t("已恢复默认设置", "Defaults restored")))
        brow.append(b_exp)
        brow.append(b_imp)
        brow.append(b_rst)
        adv.append(brow)
        body.append(adv)

    else:  # about
        ab = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=8)
        ab.add_css_class("flx-card")
        ab.append(gtk.Label(label=f"flx v{model['about']['version']}", xalign=0.0))
        ab.append(gtk.Label(label=model["about"]["privacy"], xalign=0.0, wrap=True))
        body.append(ab)

    scroll = gtk.ScrolledWindow(hexpand=True, vexpand=True, child=body)
    shell.append(scroll)
    return shell
