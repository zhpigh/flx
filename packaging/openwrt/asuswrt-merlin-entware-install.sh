#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Asuswrt-Merlin Entware installer for flx (/opt/etc/init.d/S99flx).

set -euo pipefail

ENTWARE_ROOT="${ENTWARE_ROOT:-/opt}"
FLX_VERSION="${FLX_VERSION:-0.1.0}"
FLX_REPO="${FLX_REPO:-zhpigh/flx}"

if [[ ! -d "${ENTWARE_ROOT}/etc/init.d" ]]; then
    echo "ERROR: Entware not found under ${ENTWARE_ROOT}. Install Entware via amtm first." >&2
    exit 1
fi

ARCH="$(uname -m)"
case "${ARCH}" in
    aarch64|arm64) TARGET="aarch64-unknown-linux-musl" ;;
    armv7l|armv7*) TARGET="armv7-unknown-linux-musleabihf" ;;
    x86_64)        TARGET="x86_64-unknown-linux-musl" ;;
    *)
        echo "ERROR: Unsupported Asuswrt-Merlin architecture: ${ARCH}" >&2
        exit 1
        ;;
esac

mkdir -p "${ENTWARE_ROOT}/bin" "${ENTWARE_ROOT}/etc/flx" "${ENTWARE_ROOT}/var/run/flx"
chmod 0700 "${ENTWARE_ROOT}/var/run/flx"

ASSET_URL="https://github.com/${FLX_REPO}/releases/download/v${FLX_VERSION}/flxctl-${TARGET}"
echo "Fetching ${ASSET_URL} ..."
curl -q --proto '=https' --tlsv1.2 -fsSL -- "${ASSET_URL}" -o "${ENTWARE_ROOT}/bin/flxctl"
chmod 0755 "${ENTWARE_ROOT}/bin/flxctl"

cat > "${ENTWARE_ROOT}/etc/init.d/S99flx" <<'INIT_EOF'
#!/bin/sh
ENABLED=yes
PROCS=flxctl
ARGS="--socket /opt/var/run/flx/flx.sock --token-file /opt/var/run/flx/flx.token daemon --profile /opt/etc/flx/profile.json --confirm-ms 10000"
PREARGS=""
DESC="flx network tunnel daemon"
PATH=/opt/sbin:/opt/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
. /opt/etc/init.d/rc.func
INIT_EOF

chmod 0755 "${ENTWARE_ROOT}/etc/init.d/S99flx"
echo "Installed flx for Asuswrt-Merlin Entware. Start with: ${ENTWARE_ROOT}/etc/init.d/S99flx start"
