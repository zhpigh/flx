#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Idempotent Linux installation helper for flx-daemon (least-privilege systemd + nftables TProxy).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
    echo "ERROR: install-linux.sh must be run with elevated privileges (once at install time)." >&2
    exit 1
fi

if [[ ! -c /dev/net/tun ]]; then
    echo "WARN: /dev/net/tun is absent; attempting modprobe tun..." >&2
    modprobe tun || true
fi

if ! id -u flx >/dev/null 2>&1; then
    useradd --system --no-create-home --shell /usr/sbin/nologin flx
fi

install -d -m 0750 -o flx -g flx /etc/flx
install -d -m 0700 -o flx -g flx /var/lib/flx
install -m 0644 "${ROOT_DIR}/systemd/flx-daemon.service" /etc/systemd/system/flx-daemon.service
install -m 0644 "${ROOT_DIR}/nftables/flx-tproxy.nft" /etc/flx/flx-tproxy.nft
install -d -m 0755 /usr/share/icons/hicolor/scalable/apps /usr/share/icons/hicolor/scalable/status
install -m 0644 "${ROOT_DIR}/icons/hicolor/scalable/apps/dev.flx.linux.panel.svg" /usr/share/icons/hicolor/scalable/apps/dev.flx.linux.panel.svg
install -m 0644 "${ROOT_DIR}/icons/hicolor/scalable/apps/dev.flx.linux.panel-light.svg" /usr/share/icons/hicolor/scalable/apps/dev.flx.linux.panel-light.svg
install -m 0644 "${ROOT_DIR}/icons/hicolor/scalable/status/flx-symbolic.svg" /usr/share/icons/hicolor/scalable/status/flx-symbolic.svg

systemctl daemon-reload
echo "Installed /etc/systemd/system/flx-daemon.service and /etc/flx/flx-tproxy.nft."
echo "Enable with: systemctl enable --now flx-daemon.service"
