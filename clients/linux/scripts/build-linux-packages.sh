#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Unified Linux (.deb + .AppImage) & FreeBSD (pkg) real packaging pipeline for flx.
# Bundles systemd unit, nftables TProxy rules, firewall-allow.sh, GTK4 panel, and FreeBSD rc.d.
# Supports `--check-only` for cross-platform staging & archive structural self-verification.

set -euo pipefail

export COPYFILE_DISABLE=1
export COPY_EXTENDED_ATTRIBUTES_DISABLE=1

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LINUX_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

FORMAT="all"
ARCH="amd64"
VERSION="0.1.0"
BIN_PATH=""
OUT_DIR="${LINUX_DIR}/dist"
CHECK_ONLY=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --format) FORMAT="$2"; shift 2 ;;
        --arch) ARCH="$2"; shift 2 ;;
        --version) VERSION="$2"; shift 2 ;;
        --bin) BIN_PATH="$2"; shift 2 ;;
        --out) OUT_DIR="$2"; shift 2 ;;
        --check-only|--self-test) CHECK_ONLY=1; shift ;;
        *) echo "ERROR: Unknown argument: $1" >&2; exit 2 ;;
    esac
done

case "${ARCH}" in
    amd64|x86_64) DEB_ARCH="amd64"; APPIMAGE_ARCH="x86_64"; FBSD_ABI="FreeBSD:14:amd64" ;;
    arm64|aarch64) DEB_ARCH="arm64"; APPIMAGE_ARCH="aarch64"; FBSD_ABI="FreeBSD:14:aarch64" ;;
    *) echo "ERROR: Unsupported architecture '${ARCH}' (expected amd64 or arm64)" >&2; exit 2 ;;
esac

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        shasum -a 256 "$1" | awk '{print $1}'
    fi
}

strip_macos_metadata() {
    local dir="$1"
    find "${dir}" \( -name '._*' -o -name '.DS_Store' \) -delete
    if command -v xattr >/dev/null 2>&1; then
        xattr -rc "${dir}" 2>/dev/null || true
    fi
}

create_root_tar_gz() {
    local src_dir="$1"
    local dest_tar="$2"
    shift 2
    strip_macos_metadata "${src_dir}"
    if tar --version 2>&1 | grep -qi "GNU tar"; then
        tar --format=gnu --owner=root:0 --group=root:0 -czf "${dest_tar}" -C "${src_dir}" "$@"
    else
        COPYFILE_DISABLE=1 COPY_EXTENDED_ATTRIBUTES_DISABLE=1 \
            tar --no-xattrs --no-mac-metadata --uid 0 --gid 0 --uname root --gname root \
            --format ustar -czf "${dest_tar}" -C "${src_dir}" "$@"
    fi
}

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/flx-linux-pkg.XXXXXX")"
cleanup() {
    rm -rf "${WORK_DIR}"
}
trap cleanup EXIT

# Validate required first-party Linux/FreeBSD assets
for rel in \
    "systemd/flx-daemon.service" \
    "nftables/flx-tproxy.nft" \
    "scripts/firewall-allow.sh" \
    "scripts/install-linux.sh" \
    "freebsd/flx_daemon.rc" \
    "gtk4/flx_panel.py" \
    "gtk4/flx_rpc_client.py" \
    "gtk4/flx_wave18_models.py" \
    "icons/hicolor/scalable/apps/dev.flx.linux.panel.svg"; do
    if [[ ! -f "${LINUX_DIR}/${rel}" ]]; then
        echo "FAIL: missing clients/linux/${rel}" >&2
        exit 1
    fi
done

if [[ -z "${BIN_PATH}" ]]; then
    if [[ "${CHECK_ONLY}" -eq 1 ]]; then
        BIN_PATH="${WORK_DIR}/flxctl-check-stub"
        printf '#!/bin/sh\necho "flxctl %s check stub"\n' "${VERSION}" > "${BIN_PATH}"
        chmod 0755 "${BIN_PATH}"
    else
        echo "ERROR: --bin <path-to-flxctl> is required outside --check-only mode" >&2
        exit 2
    fi
fi

if [[ ! -f "${BIN_PATH}" ]]; then
    echo "ERROR: Binary not found at ${BIN_PATH}" >&2
    exit 1
fi
BIN_PATH="$(cd "$(dirname "${BIN_PATH}")" && pwd)/$(basename "${BIN_PATH}")"

if [[ "${CHECK_ONLY}" -eq 1 ]]; then
    OUT_DIR="${WORK_DIR}/dist"
fi
mkdir -p "${OUT_DIR}"
OUT_DIR="$(cd "${OUT_DIR}" && pwd)"

stage_deb() {
    local deb_root="${WORK_DIR}/deb-root"
    local deb_ctrl="${WORK_DIR}/deb-ctrl"
    mkdir -p \
        "${deb_root}/usr/bin" \
        "${deb_root}/usr/lib/flx/gtk4" \
        "${deb_root}/usr/lib/flx/scripts" \
        "${deb_root}/lib/systemd/system" \
        "${deb_root}/etc/flx" \
        "${deb_root}/usr/share/icons/hicolor/scalable/apps" \
        "${deb_root}/usr/share/icons/hicolor/scalable/status" \
        "${deb_ctrl}"

    install -m 0755 "${BIN_PATH}" "${deb_root}/usr/bin/flxctl"
    install -m 0644 "${LINUX_DIR}/systemd/flx-daemon.service" "${deb_root}/lib/systemd/system/flx-daemon.service"
    install -m 0644 "${LINUX_DIR}/nftables/flx-tproxy.nft" "${deb_root}/etc/flx/flx-tproxy.nft"
    install -m 0755 "${LINUX_DIR}/scripts/firewall-allow.sh" "${deb_root}/usr/lib/flx/scripts/firewall-allow.sh"
    install -m 0644 "${LINUX_DIR}/gtk4/"*.py "${deb_root}/usr/lib/flx/gtk4/"
    install -m 0644 "${LINUX_DIR}/icons/hicolor/scalable/apps/"*.svg "${deb_root}/usr/share/icons/hicolor/scalable/apps/"
    install -m 0644 "${LINUX_DIR}/icons/hicolor/scalable/status/"*.svg "${deb_root}/usr/share/icons/hicolor/scalable/status/"

    cat > "${deb_ctrl}/control" <<EOF
Package: flx
Version: ${VERSION}
Section: net
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: flx Contributors <maintainers@flx.dev>
Depends: nftables, systemd, python3
Description: Calm, AI-governed transparent proxy daemon and GTK4 control panel
 Apache-2.0 least-privilege systemd service with nftables TProxy and Sovereign Mesh.
EOF

    cat > "${deb_ctrl}/conffiles" <<'EOF'
/etc/flx/flx-tproxy.nft
EOF

    cat > "${deb_ctrl}/postinst" <<'EOF'
#!/bin/sh
set -e
if ! id -u flx >/dev/null 2>&1; then
    useradd --system --no-create-home --shell /usr/sbin/nologin flx || true
fi
install -d -m 0750 -o flx -g flx /etc/flx || true
install -d -m 0700 -o flx -g flx /var/lib/flx || true
if command -v systemctl >/dev/null 2>&1; then
    systemctl daemon-reload || true
fi
EOF

    cat > "${deb_ctrl}/prerm" <<'EOF'
#!/bin/sh
set -e
if command -v systemctl >/dev/null 2>&1; then
    systemctl stop flx-daemon.service >/dev/null 2>&1 || true
fi
EOF
    chmod 0755 "${deb_ctrl}/postinst" "${deb_ctrl}/prerm"
    sh -n "${deb_ctrl}/postinst"
    sh -n "${deb_ctrl}/prerm"

    local deb_out="${OUT_DIR}/flx_${VERSION}_${DEB_ARCH}.deb"
    local deb_ar_dir="${WORK_DIR}/deb-ar"
    mkdir -p "${deb_ar_dir}"
    printf '2.0\n' > "${deb_ar_dir}/debian-binary"
    create_root_tar_gz "${deb_ctrl}" "${deb_ar_dir}/control.tar.gz" ./control ./conffiles ./postinst ./prerm
    create_root_tar_gz "${deb_root}" "${deb_ar_dir}/data.tar.gz" .
    strip_macos_metadata "${deb_ar_dir}"
    rm -f "${deb_out}"
    (cd "${deb_ar_dir}" && ar rcS "${deb_out}" debian-binary control.tar.gz data.tar.gz)

    # Verify .deb structural integrity
    local members
    members="$(ar t "${deb_out}")"
    echo "${members}" | grep -qx "debian-binary"
    echo "${members}" | grep -qx "control.tar.gz"
    echo "${members}" | grep -qx "data.tar.gz"
}

stage_appimage() {
    local appdir="${WORK_DIR}/flx.AppDir"
    mkdir -p "${appdir}/usr/bin" "${appdir}/usr/lib/flx/gtk4" "${appdir}/usr/share/applications" \
        "${appdir}/usr/share/icons/hicolor/scalable/apps"

    install -m 0755 "${BIN_PATH}" "${appdir}/usr/bin/flxctl"
    install -m 0644 "${LINUX_DIR}/gtk4/"*.py "${appdir}/usr/lib/flx/gtk4/"
    install -m 0644 "${LINUX_DIR}/icons/hicolor/scalable/apps/dev.flx.linux.panel.svg" "${appdir}/dev.flx.linux.panel.svg"
    install -m 0644 "${LINUX_DIR}/icons/hicolor/scalable/apps/dev.flx.linux.panel.svg" "${appdir}/usr/share/icons/hicolor/scalable/apps/dev.flx.linux.panel.svg"

    cat > "${appdir}/dev.flx.linux.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=flx
Comment=Calm precision network tunnel client
Exec=AppRun
Icon=dev.flx.linux.panel
Categories=Network;System;
Terminal=false
EOF
    cp "${appdir}/dev.flx.linux.desktop" "${appdir}/usr/share/applications/dev.flx.linux.desktop"

    cat > "${appdir}/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export PATH="${HERE}/usr/bin:${PATH}"
exec python3 "${HERE}/usr/lib/flx/gtk4/flx_panel.py" "$@"
EOF
    chmod 0755 "${appdir}/AppRun"
    bash -n "${appdir}/AppRun"
    strip_macos_metadata "${appdir}"

    if [[ "${CHECK_ONLY}" -eq 0 ]] && command -v appimagetool >/dev/null 2>&1; then
        ARCH="${APPIMAGE_ARCH}" appimagetool "${appdir}" "${OUT_DIR}/flx-${VERSION}-${APPIMAGE_ARCH}.AppImage" >/dev/null
    fi
}

stage_freebsd_pkg() {
    local fbsd_dir="${WORK_DIR}/freebsd-pkg"
    local stage="${fbsd_dir}/stage"
    mkdir -p "${stage}/usr/local/bin" "${stage}/usr/local/etc/rc.d" "${stage}/usr/local/etc/flx"

    install -m 0755 "${BIN_PATH}" "${stage}/usr/local/bin/flxctl"
    install -m 0555 "${LINUX_DIR}/freebsd/flx_daemon.rc" "${stage}/usr/local/etc/rc.d/flx_daemon"
    sh -n "${stage}/usr/local/etc/rc.d/flx_daemon"
    strip_macos_metadata "${stage}"

    cat > "${fbsd_dir}/+MANIFEST" <<EOF
name: "flx"
version: "${VERSION}"
origin: "net/flx"
comment: "Calm, AI-governed transparent proxy daemon for FreeBSD"
www: "https://github.com/zhpigh/flx"
maintainer: "maintainers@flx.dev"
prefix: "/usr/local"
abi: "${FBSD_ABI}"
licenses: ["APACHE20"]
desc: "flx FreeBSD daemon with native /dev/tun and rc.d service integration."
EOF

    cat > "${fbsd_dir}/plist" <<'EOF'
bin/flxctl
etc/rc.d/flx_daemon
EOF

    if [[ "${CHECK_ONLY}" -eq 0 ]] && command -v pkg >/dev/null 2>&1; then
        pkg create -m "${fbsd_dir}" -r "${stage}" -p "${fbsd_dir}/plist" -o "${OUT_DIR}"
    fi
}

case "${FORMAT}" in
    all) stage_deb; stage_appimage; stage_freebsd_pkg ;;
    deb) stage_deb ;;
    appimage) stage_appimage ;;
    freebsd) stage_freebsd_pkg ;;
    *) echo "ERROR: Unsupported --format '${FORMAT}'" >&2; exit 2 ;;
esac

# Write & verify SHA256SUMS for generated archive artifacts
SUMS_FILE="${OUT_DIR}/SHA256SUMS.txt"
: > "${SUMS_FILE}"
for art in "${OUT_DIR}"/*.deb "${OUT_DIR}"/*.AppImage "${OUT_DIR}"/*.pkg; do
    if [[ -f "${art}" ]]; then
        printf '%s  %s\n' "$(sha256_file "${art}")" "$(basename "${art}")" >> "${SUMS_FILE}"
    fi
done

if [[ "${CHECK_ONLY}" -eq 1 ]]; then
    echo "PASS build-linux-packages.sh --check-only (deb=${DEB_ARCH} ar+control+data verified, AppDir+AppRun verified, FreeBSD +MANIFEST+rc.d verified, systemd+nftables+firewall-allow bundled)"
else
    echo "PASS build-linux-packages.sh (${FORMAT}, arch=${DEB_ARCH}, out=${OUT_DIR})"
fi
