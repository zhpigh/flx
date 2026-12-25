#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Zero-Tab Feedback modal (screenshots, diagnostics redaction preview, submit & thank-you) for Linux GTK4."""

from __future__ import annotations

from typing import Any, Dict

from flx_v1_state import FlxDesktopState
from flx_wave3031_models import build_feedback_preview


def build_feedback_view_model(state: FlxDesktopState) -> Dict[str, Any]:
    """Declarative Feedback modal model aligned with `flx-design.html`."""
    t = state.t
    draft = state.feedback_draft
    preview = build_feedback_preview("bug", draft.text or "diagnostic-check", locale=state.locale, theme=state.theme_id)
    return {
        "title": t("反馈与建议", "Feedback & Suggestions"),
        "placeholder": t("描述你遇到的问题或建议...", "Describe the issue or suggestion..."),
        "max_screenshots": draft.MAX_SCREENSHOTS,
        "screenshots": list(draft.screenshots),
        "include_diagnostics": draft.include_diagnostics,
        "redaction_verified": bool(preview and preview.redaction.verified),
        "can_submit": draft.can_submit,
        "channels": [
            {"id": "github", "label": "GitHub Issue"},
            {"id": "telegram", "label": "Telegram"},
            {"id": "email", "label": "feedback@flx.dev"},
        ],
    }


def build_gtk_feedback_view(gtk: Any, state: FlxDesktopState) -> Any:
    """Build complete interactive GTK4 Feedback modal/page with redacted preview & thank-you state."""
    t = state.t
    model = build_feedback_view_model(state)
    root = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=12, hexpand=True)
    for edge, px in (("top", 18), ("bottom", 18), ("start", 22), ("end", 22)):
        getattr(root, f"set_margin_{edge}")(px)

    submitted_box = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=10)
    submitted_box.add_css_class("flx-card")
    submitted_box.append(gtk.Label(label=t("感谢你的反馈", "Thank you for your feedback"), xalign=0.5))
    ok_done = gtk.Button(label=t("好的", "Done"))
    ok_done.add_css_class("flx-cta")
    submitted_box.append(ok_done)
    submitted_box.set_visible(False)

    form_box = gtk.Box(orientation=gtk.Orientation.VERTICAL, spacing=10)
    form_box.add_css_class("flx-card")
    form_box.append(gtk.Label(label=model["title"], xalign=0.0))

    tv = gtk.TextView()
    tv.set_size_request(-1, 110)
    tv.add_css_class("flx-input")
    form_box.append(tv)

    # Screenshots row (max 4)
    shot_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    shot_lbl = gtk.Label(label=f"{len(state.feedback_draft.screenshots)} / 4", xalign=0.0, hexpand=True)
    add_shot = gtk.Button(label=f"+ {t('添加截图', 'Add Screenshot')}")
    add_shot.add_css_class("flx-pill")

    def _add_shot(_b: Any) -> None:
        if len(state.feedback_draft.screenshots) < 4:
            state.feedback_draft.add_screenshot(f"capture-{len(state.feedback_draft.screenshots) + 1}.png")
            shot_lbl.set_label(f"{len(state.feedback_draft.screenshots)} / 4")

    add_shot.connect("clicked", _add_shot)
    shot_row.append(add_shot)
    shot_row.append(shot_lbl)
    form_box.append(shot_row)

    # Optional contact
    contact = gtk.Entry(placeholder_text=t("联系方式（选填）", "Contact (optional)"))
    contact.add_css_class("flx-input")
    form_box.append(contact)

    # Diagnostics toggle + redacted preview
    diag_row = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    diag_row.append(gtk.Label(label=t("附带脱敏诊断信息", "Include Redacted Diagnostics"), xalign=0.0, hexpand=True))
    diag_sw = gtk.Switch(active=state.feedback_draft.include_diagnostics)
    diag_sw.connect("notify::active", lambda s, _p: setattr(state.feedback_draft, "include_diagnostics", bool(s.get_active())))
    diag_row.append(diag_sw)
    form_box.append(diag_row)

    prev_lbl = gtk.Label(label="", xalign=0.0, wrap=True)
    prev_lbl.set_visible(False)
    prev_btn = gtk.Button(label=t("预览脱敏信息", "Preview Redacted Payload"))

    def _toggle_preview(_b: Any) -> None:
        buf = tv.get_buffer()
        txt = buf.get_text(buf.get_start_iter(), buf.get_end_iter(), True)
        pv = build_feedback_preview("bug", txt or "diagnostics", locale=state.locale, theme=state.theme_id)
        prev_lbl.set_label(pv.json_plaintext[:300] if pv else "")
        prev_lbl.set_visible(not prev_lbl.get_visible())

    prev_btn.connect("clicked", _toggle_preview)
    form_box.append(prev_btn)
    form_box.append(prev_lbl)

    # External channels + Submit
    foot = gtk.Box(orientation=gtk.Orientation.HORIZONTAL, spacing=8)
    for ch in model["channels"]:
        cb = gtk.Button(label=ch["label"])
        cb.add_css_class("flx-pill")
        cb.connect("clicked", lambda _b, lbl=ch["label"]: state.show_toast(state.tf("已复制：{0}", "Copied: {0}", lbl)))
        foot.append(cb)
    foot.append(gtk.Box(hexpand=True))

    sub_btn = gtk.Button(label=t("提交反馈", "Submit Feedback"))
    sub_btn.add_css_class("flx-cta")

    def _submit(_b: Any) -> None:
        buf = tv.get_buffer()
        state.feedback_draft.text = buf.get_text(buf.get_start_iter(), buf.get_end_iter(), True)
        state.feedback_draft.contact = contact.get_text()
        if not state.feedback_draft.can_submit:
            state.show_toast(t("请先填写反馈内容或添加截图", "Enter feedback text or attach a screenshot"))
            return
        state.record_audit("feedback.submit", f"diag={state.feedback_draft.include_diagnostics}")
        form_box.set_visible(False)
        submitted_box.set_visible(True)

    def _reset(_b: Any) -> None:
        state.feedback_draft.text = ""
        state.feedback_draft.screenshots.clear()
        submitted_box.set_visible(False)
        form_box.set_visible(True)

    sub_btn.connect("clicked", _submit)
    ok_done.connect("clicked", _reset)
    foot.append(sub_btn)
    form_box.append(foot)

    root.append(form_box)
    root.append(submitted_box)
    return root
