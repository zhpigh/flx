#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Wave 30 (Sovereign Feedback) & Wave 31 (Multi-Circle + Outbound Groups) models for Linux/FreeBSD."""

from __future__ import annotations

import json
import re
import urllib.parse
from dataclasses import dataclass
from typing import Dict, List, Optional, Sequence, Tuple

from flx_wave18_models import OutboundNode

FEEDBACK_SCHEMA_VERSION = "sovereign.feedback.v1"
DEFAULT_GITHUB_REPO = "flx-network/flx"
DEFAULT_FEEDBACK_EMAIL = "feedback@flx.network"
DEFAULT_RELAY_URL = "https://feedback.flx.network/v1/submit"
MAX_ANONYMOUS_PAYLOAD_BYTES = 16384
MAX_SUMMARY_CHARS = 500
MAX_GITHUB_URL_LEN = 2000
MAX_MAILTO_URL_LEN = 1800

VPN_SHARE_MODES: Tuple[str, ...] = ("disabled", "exit_only", "full_sub_sync")
GROUP_STRATEGIES: Tuple[str, ...] = ("fastest", "failover", "load_balance")
OUTAGE_POLICIES: Tuple[str, ...] = ("strict_hold", "fallback_default")
FEEDBACK_KINDS: Tuple[str, ...] = ("bug", "feature", "friction", "crash")
FEEDBACK_CHANNELS: Tuple[str, ...] = ("anonymous-relay", "github-url", "mailto", "local-bundle", "dry-run")
STRICT_HOLD_REJECT_OUTBOUND = "reject:strict_hold"

_PEM_RE = re.compile(
    r"-----BEGIN [A-Za-z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Za-z0-9 ]*PRIVATE KEY-----",
    re.IGNORECASE,
)
_PROXY_URI_RE = re.compile(
    r"\b(?:vless|vmess|trojan|ss|ssr|hysteria2|hy2|tuic|anytls|flx|socks5h?|ssh|tls)://\S+",
    re.IGNORECASE,
)
_HTTP_URL_RE = re.compile(r"https?://\S+", re.IGNORECASE)
_BEARER_RE = re.compile(r"\bBearer\s+[A-Za-z0-9._~+/=-]{8,}", re.IGNORECASE)
_KV_SECRET_RE = re.compile(r"(\b(?:password|passwd|secret|api_key|apikey)\s*=\s*)\S+", re.IGNORECASE)
_TOKEN_RE = re.compile(r"\b(?:ghp_[A-Za-z0-9]{12,}|sk-[A-Za-z0-9]{16,})\b")
_WG_KEY_RE = re.compile(r"\b[A-Za-z0-9+/]{43}=")
_UUID_RE = re.compile(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b")
_UNIX_USER_PATH_RE = re.compile(r"(/(?:Users|home)/)[^/\s\"']+")
_WIN_USER_PATH_RE = re.compile(r"([A-Za-z]:\\Users\\)[^\\\s\"']+")
_IPV4_PORT_RE = re.compile(
    r"\b(?:(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\.){3}(?:25[0-5]|2[0-4]\d|[01]?\d\d?)(?::\d{1,5})?\b"
)


@dataclass(frozen=True)
class Circle:
    circle_id: str
    display_name: str
    enabled: bool = True
    subnet_slot: int = 1
    subnet_cidr: str = "100.64.1.0/24"
    gateway_ip: str = "100.64.1.1"
    dns_suffix: str = "personal.flx"
    isolation_policy: str = "hard_isolated"
    vpn_share_mode: str = "disabled"
    vpn_share_target_group_id: Optional[str] = None
    peer_count: int = 0

    @property
    def is_personal(self) -> bool:
        return self.circle_id == "personal"

    @property
    def is_vpn_share_enabled(self) -> bool:
        return self.vpn_share_mode != "disabled"

    @property
    def exposes_subscription_secrets(self) -> bool:
        return self.vpn_share_mode == "full_sub_sync"

    @staticmethod
    def default_personal() -> "Circle":
        return Circle(circle_id="personal", display_name="Personal")

    @staticmethod
    def create_isolated(circle_id: str, display_name: str, slot: int) -> "Circle":
        safe = max(2, min(250, slot))
        return Circle(
            circle_id=circle_id,
            display_name=display_name,
            subnet_slot=safe,
            subnet_cidr=f"100.64.{safe}.0/24",
            gateway_ip=f"100.64.{safe}.1",
            dns_suffix=f"{circle_id}.flx",
            isolation_policy="hard_isolated",
            vpn_share_mode="disabled",
        )


@dataclass(frozen=True)
class OutboundGroup:
    group_id: str
    name: str
    node_ids: Tuple[str, ...]
    kind: str = "named"
    enabled: bool = True
    strategy: str = "fastest"
    outage_policy: str = "strict_hold"
    bindings: Tuple[str, ...] = ()

    @property
    def is_strict_hold(self) -> bool:
        return self.outage_policy == "strict_hold"

    def resolve_exit(self, nodes: Sequence[OutboundNode], default_outbound: str) -> str:
        if not self.enabled:
            return default_outbound
        pool = [
            n for n in nodes
            if n.name in self.node_ids and n.last_rtt_ms is not None and n.last_rtt_ms > 0 and not n.is_info_placeholder
        ]
        if not pool:
            return STRICT_HOLD_REJECT_OUTBOUND if self.is_strict_hold else default_outbound
        if self.strategy == "fastest":
            return min(pool, key=lambda n: n.last_rtt_ms or 10**9).name
        return pool[0].name


@dataclass(frozen=True)
class ActiveExitSummary:
    active_group_count: int
    borrowed_circle_count: int
    ephemeral_pool_active: bool
    capsule_visible: bool

    @staticmethod
    def compute(groups: Sequence[OutboundGroup], circles: Sequence[Circle]) -> "ActiveExitSummary":
        active_g = sum(1 for g in groups if g.enabled and len(g.node_ids) > 0)
        ephemeral = any(g.enabled and g.kind == "ephemeral_pool" and len(g.node_ids) > 0 for g in groups)
        shared_c = sum(1 for c in circles if c.enabled and c.is_vpn_share_enabled)
        return ActiveExitSummary(
            active_group_count=active_g,
            borrowed_circle_count=shared_c,
            ephemeral_pool_active=ephemeral,
            capsule_visible=(active_g > 0 or shared_c > 0 or ephemeral),
        )


@dataclass(frozen=True)
class FeedbackRedactionReport:
    urls_stripped: int
    secrets_stripped: int
    paths_stripped: int
    ips_stripped: int
    verified: bool = True

    @property
    def total_redactions(self) -> int:
        return self.urls_stripped + self.secrets_stripped + self.paths_stripped + self.ips_stripped


@dataclass(frozen=True)
class FeedbackPreview:
    id: str
    schema_version: str
    kind: str
    sanitized_summary: str
    json_plaintext: str
    markdown_bundle: str
    redaction: FeedbackRedactionReport
    relay_endpoint: str
    relay_bytes: int
    relay_within_limit: bool
    github_issue_url: str
    mailto_url: str


def should_show_circle_switcher(circles: Sequence[Circle]) -> bool:
    return len(circles) > 1


def _fnv64(seed: str) -> int:
    h = 0xCBF29CE484222325
    for b in seed.encode("utf-8"):
        h ^= b
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def _capped_url(prefix: str, body: str, max_len: int) -> str:
    budget = max(0, max_len - len(prefix))
    enc = urllib.parse.quote(body, safe="")
    if len(enc) <= budget:
        return prefix + enc
    clipped = enc[:budget]
    while clipped.endswith("%") or (len(clipped) >= 2 and clipped[-2] == "%"):
        clipped = clipped[:-1]
    return prefix + clipped


def build_feedback_preview(
    kind: str,
    raw_summary: str,
    locale: str = "en",
    theme: str = "system",
    known_hosts: Sequence[str] = (),
) -> Optional[FeedbackPreview]:
    trimmed = (raw_summary or "").strip()
    if not trimmed:
        return None
    norm_kind = kind if kind in FEEDBACK_KINDS else "bug"
    urls = 0
    secrets = 0
    paths = 0
    ips = 0
    text = trimmed

    text, n = _PEM_RE.subn("[REDACTED_PRIVATE_KEY]", text)
    secrets += n
    text, n = _PROXY_URI_RE.subn("[REDACTED_PROXY_URI]", text)
    urls += n
    text, n = _HTTP_URL_RE.subn("[REDACTED_SUB_URL]", text)
    urls += n
    text, n = _BEARER_RE.subn("[REDACTED_AUTH]", text)
    secrets += n
    text, n = _KV_SECRET_RE.subn(r"\1[REDACTED_SECRET]", text)
    secrets += n
    text, n = _TOKEN_RE.subn("[REDACTED_TOKEN]", text)
    secrets += n
    text, n = _WG_KEY_RE.subn("[REDACTED_WG_KEY]", text)
    secrets += n
    text, n = _UUID_RE.subn("[REDACTED_UUID]", text)
    secrets += n
    text, n = _UNIX_USER_PATH_RE.subn(r"\1[REDACTED_USER]", text)
    paths += n
    text, n = _WIN_USER_PATH_RE.subn(r"\1[REDACTED_USER]", text)
    paths += n
    text, n = _IPV4_PORT_RE.subn("[REDACTED_IP]", text)
    ips += n
    for host in known_hosts:
        if host and len(host) >= 4 and host in text:
            text = text.replace(host, "[REDACTED_NODE_HOST]")
            ips += 1
    if len(text) > MAX_SUMMARY_CHARS:
        text = text[:MAX_SUMMARY_CHARS]

    fid = f"fb_{_fnv64(norm_kind + ':' + text):016x}"
    report = FeedbackRedactionReport(urls, secrets, paths, ips, True)
    payload = {
        "schema": FEEDBACK_SCHEMA_VERSION,
        "id": fid,
        "source": "in_app",
        "product": "flx",
        "kind": norm_kind,
        "summary": text,
        "env": {"app_version": "0.1.0", "os": "linux", "locale": locale, "theme": theme},
        "redaction_verified": True,
    }
    json_text = json.dumps(payload, ensure_ascii=False, separators=(",", ":"), sort_keys=True)
    md = (
        f"## [flx][{norm_kind}] {text}\n\n"
        f"- Schema: `{FEEDBACK_SCHEMA_VERSION}`\n"
        f"- ID: `{fid}`\n"
        f"- Redaction Verified: `true`\n\n"
        f"### Sanitized Payload (`{FEEDBACK_SCHEMA_VERSION}`)\n```json\n{json_text}\n```\n"
    )
    relay_bytes = len(json_text.encode("utf-8"))
    gh_prefix = (
        f"https://github.com/{DEFAULT_GITHUB_REPO}/issues/new?labels={norm_kind}"
        f"&title={urllib.parse.quote(f'[flx][{norm_kind}] {text[:80]}', safe='')}&body="
    )
    mail_prefix = (
        f"mailto:{DEFAULT_FEEDBACK_EMAIL}?subject="
        f"{urllib.parse.quote(f'[flx][{norm_kind}][{fid}]', safe='')}&body="
    )
    return FeedbackPreview(
        id=fid,
        schema_version=FEEDBACK_SCHEMA_VERSION,
        kind=norm_kind,
        sanitized_summary=text,
        json_plaintext=json_text,
        markdown_bundle=md,
        redaction=report,
        relay_endpoint=DEFAULT_RELAY_URL,
        relay_bytes=relay_bytes,
        relay_within_limit=relay_bytes <= MAX_ANONYMOUS_PAYLOAD_BYTES,
        github_issue_url=_capped_url(gh_prefix, md, MAX_GITHUB_URL_LEN),
        mailto_url=_capped_url(mail_prefix, md, MAX_MAILTO_URL_LEN),
    )


def check_feedback_consent_gate(user_consented: bool, channel: str, preview: Optional[FeedbackPreview]) -> Tuple[bool, str]:
    if not user_consented:
        return False, "UNAUTHORIZED:ConsentRequired"
    if preview is None or not preview.redaction.verified:
        return False, "INVALID_ARGUMENT:PreviewRequired"
    if channel == "anonymous-relay" and not preview.relay_within_limit:
        return False, "INVALID_ARGUMENT:PayloadTooLarge"
    return True, "OK"


WAVE3031_COPY: Dict[str, Dict[str, str]] = {
    "en": {
        "circle_title": "Mesh Circle",
        "vpn_share": "VPN Share",
        "groups_title": "Custom Outbound Groups",
        "strict_hold": "StrictHold (Fail-closed if pool offline)",
        "feedback_title": "Sovereign Feedback",
        "feedback_subtitle": "Zero silent reporting. Mandatory local redaction preview & explicit consent.",
    },
    "zh-Hans": {
        "circle_title": "畅联圈子（硬隔离）",
        "vpn_share": "按圈子共享 VPN",
        "groups_title": "自定义出口组",
        "strict_hold": "StrictHold 守池（全节点离线阻断防泄露）",
        "feedback_title": "主权脱敏反馈",
        "feedback_subtitle": "零静默上报：强制本地脱敏预览并经显式确认后方可提交。",
    },
    "ja": {"circle_title": "メッシュサークル", "vpn_share": "VPN 共有", "groups_title": "カスタム出口グループ", "strict_hold": "StrictHold", "feedback_title": "匿名フィードバック", "feedback_subtitle": "無断送信ゼロ・必須プレビューと明示的同意。"},
    "ko": {"circle_title": "메시 서클", "vpn_share": "VPN 공유", "groups_title": "사용자 지정 출구 그룹", "strict_hold": "StrictHold", "feedback_title": "익명 피드백", "feedback_subtitle": "무단 전송 없음 · 필수 마스킹 미리보기 및 명시적 동의."},
    "de": {"circle_title": "Mesh-Kreis", "vpn_share": "VPN-Freigabe", "groups_title": "Ausgangsgruppen", "strict_hold": "StrictHold", "feedback_title": "Anonymes Feedback", "feedback_subtitle": "Keine stille Telemetrie. Pflichtvorschau und explizite Zustimmung."},
    "es": {"circle_title": "Círculo Mesh", "vpn_share": "Compartir VPN", "groups_title": "Grupos de Salida", "strict_hold": "StrictHold", "feedback_title": "Comentarios Anónimos", "feedback_subtitle": "Cero telemetría silenciosa. Vista previa obligatoria y consentimiento."},
}


def resolve_wave3031_copy(locale: str) -> Dict[str, str]:
    norm = (locale or "en").replace("_", "-")
    if norm in WAVE3031_COPY:
        return WAVE3031_COPY[norm]
    if norm.startswith("zh"):
        return WAVE3031_COPY["zh-Hans"]
    base = norm.split("-")[0]
    return WAVE3031_COPY.get(base, WAVE3031_COPY["en"])
