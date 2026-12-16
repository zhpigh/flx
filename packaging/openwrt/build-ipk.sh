#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Standard OpenWrt `.ipk` package builder for flx (`aarch64` / `x86_64` / `mipsel`).
# Produces spec-compliant opkg archives containing:
#   - debian-binary ("2.0\n")
#   - control.tar.gz (./control, ./conffiles, ./postinst, ./prerm)
#   - data.tar.gz    (./usr/bin/flxctl, ./etc/init.d/flx, ./etc/config/flx,
#                     ./usr/share/nftables.d/table-post/99-flx-tproxy.nft, ./www/flx/*)
# Usage:
#   packaging/openwrt/build-ipk.sh --arch aarch64 --bin <flxctl> --out <dir>
#   packaging/openwrt/build-ipk.sh --self-test

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"

ARCH="aarch64"
VERSION="0.1.0"
RELEASE="1"
BIN_PATH=""
OUT_DIR="${SCRIPT_DIR}/dist"
SELF_TEST=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --arch) ARCH="$2"; shift 2 ;;
        --version) VERSION="$2"; shift 2 ;;
        --release) RELEASE="$2"; shift 2 ;;
        --bin) BIN_PATH="$2"; shift 2 ;;
        --out) OUT_DIR="$2"; shift 2 ;;
        --self-test) SELF_TEST=1; shift ;;
        *) echo "ERROR: Unknown argument: $1" >&2; exit 2 ;;
    esac
done

map_openwrt_arch() {
    case "$1" in
        aarch64|aarch64_generic) echo "aarch64_generic" ;;
        x86_64) echo "x86_64" ;;
        mipsel|mipsel_24kc) echo "mipsel_24kc" ;;
        *)
            echo "ERROR: Unsupported OpenWrt arch '$1' (expected aarch64, x86_64, or mipsel)" >&2
            return 2
            ;;
    esac
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        shasum -a 256 "$1" | awk '{print $1}'
    fi
}

build_one_ipk() {
    local req_arch="$1"
    local bin_file="$2"
    local out_dir="$3"
    local work_dir="$4"

    local opkg_arch
    opkg_arch="$(map_openwrt_arch "${req_arch}")"

    local stage="${work_dir}/stage-${opkg_arch}"
    local ctrl="${stage}/control"
    local data="${stage}/data"
    local outer="${stage}/outer"
    mkdir -p \
        "${ctrl}" \
        "${data}/usr/bin" \
        "${data}/etc/init.d" \
        "${data}/etc/config" \
        "${data}/usr/share/nftables.d/table-post" \
        "${data}/www/flx" \
        "${outer}" \
        "${out_dir}"

    install -m 0755 "${bin_file}" "${data}/usr/bin/flxctl"
    install -m 0755 "${SCRIPT_DIR}/files/flx.init" "${data}/etc/init.d/flx"
    install -m 0600 "${SCRIPT_DIR}/files/flx.config" "${data}/etc/config/flx"
    install -m 0644 "${SCRIPT_DIR}/files/99-flx-tproxy.nft" "${data}/usr/share/nftables.d/table-post/99-flx-tproxy.nft"

    if [[ -d "${REPO_ROOT}/clients/router-webui/public" ]]; then
        cp -R "${REPO_ROOT}/clients/router-webui/public/." "${data}/www/flx/"
    else
        printf '<!doctype html><title>flx</title>\n' > "${data}/www/flx/index.html"
    fi

    local installed_size
    installed_size="$(du -sk "${data}" | awk '{print $1}')"

    cat > "${ctrl}/control" <<EOF
Package: flx
Version: ${VERSION}-${RELEASE}
Depends: libc, ca-bundle, kmod-nft-tproxy, kmod-tun
License: Apache-2.0
Section: net
Architecture: ${opkg_arch}
Installed-Size: ${installed_size}
Maintainer: flx Contributors <maintainers@flx.dev>
Description: flx - Calm, AI-governed transparent proxy daemon & WebUI
EOF

    cat > "${ctrl}/conffiles" <<'EOF'
/etc/config/flx
EOF

    cat > "${ctrl}/postinst" <<'EOF'
#!/bin/sh
[ -n "${IPKG_INSTROOT:-}" ] && exit 0
/etc/init.d/flx enable >/dev/null 2>&1 || true
/etc/init.d/flx restart >/dev/null 2>&1 || true
exit 0
EOF

    cat > "${ctrl}/prerm" <<'EOF'
#!/bin/sh
[ -n "${IPKG_INSTROOT:-}" ] && exit 0
/etc/init.d/flx stop >/dev/null 2>&1 || true
/etc/init.d/flx disable >/dev/null 2>&1 || true
exit 0
EOF
    chmod 0755 "${ctrl}/postinst" "${ctrl}/prerm"
    sh -n "${ctrl}/postinst"
    sh -n "${ctrl}/prerm"

    printf '2.0\n' > "${outer}/debian-binary"
    (cd "${ctrl}" && COPYFILE_DISABLE=1 tar -czf "${outer}/control.tar.gz" ./control ./conffiles ./postinst ./prerm)
    (cd "${data}" && COPYFILE_DISABLE=1 tar -czf "${outer}/data.tar.gz" ./usr ./etc ./www)

    local ipk_path="${out_dir}/flx_${VERSION}-${RELEASE}_${opkg_arch}.ipk"
    (cd "${outer}" && COPYFILE_DISABLE=1 tar -czf "${ipk_path}" ./debian-binary ./control.tar.gz ./data.tar.gz)
    echo "${ipk_path}"
}

verify_ipk_structure() {
    local ipk_path="$1"
    local expected_arch="$2"
    local inspect_dir="$3"

    mkdir -p "${inspect_dir}"
    tar -xzf "${ipk_path}" -C "${inspect_dir}"

    if [[ "$(cat "${inspect_dir}/debian-binary")" != "2.0" ]]; then
        echo "FAIL: invalid debian-binary in ${ipk_path}" >&2
        exit 1
    fi

    mkdir -p "${inspect_dir}/ctrl" "${inspect_dir}/data"
    tar -xzf "${inspect_dir}/control.tar.gz" -C "${inspect_dir}/ctrl"
    tar -xzf "${inspect_dir}/data.tar.gz" -C "${inspect_dir}/data"

    grep -qx "Package: flx" "${inspect_dir}/ctrl/control"
    grep -qx "Architecture: ${expected_arch}" "${inspect_dir}/ctrl/control"
    grep -qx "License: Apache-2.0" "${inspect_dir}/ctrl/control"
    grep -qx "/etc/config/flx" "${inspect_dir}/ctrl/conffiles"

    for f in \
        "usr/bin/flxctl" \
        "etc/init.d/flx" \
        "etc/config/flx" \
        "usr/share/nftables.d/table-post/99-flx-tproxy.nft"; do
        if [[ ! -f "${inspect_dir}/data/${f}" ]]; then
            echo "FAIL: missing data payload '${f}' in ${ipk_path}" >&2
            exit 1
        fi
    done
}

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/flx-openwrt-ipk.XXXXXX")"
cleanup() {
    rm -rf "${WORK_DIR}"
}
trap cleanup EXIT

if [[ "${SELF_TEST}" -eq 1 ]]; then
    STUB_BIN="${WORK_DIR}/flxctl-selftest"
    printf '#!/bin/sh\necho "flxctl openwrt selftest"\n' > "${STUB_BIN}"
    chmod 0755 "${STUB_BIN}"

    VERIFIED_COUNT=0
    for target_arch in aarch64 x86_64 mipsel; do
        expected="$(map_openwrt_arch "${target_arch}")"
        ipk="$(build_one_ipk "${target_arch}" "${STUB_BIN}" "${WORK_DIR}/out" "${WORK_DIR}")"
        verify_ipk_structure "${ipk}" "${expected}" "${WORK_DIR}/verify-${expected}"
        digest="$(sha256_file "${ipk}")"
        test -n "${digest}"
        VERIFIED_COUNT=$((VERIFIED_COUNT + 1))
    done
    echo "PASS packaging/openwrt/build-ipk.sh --self-test (${VERIFIED_COUNT}/3 arches: aarch64_generic, x86_64, mipsel_24kc; debian-binary+control.tar.gz+data.tar.gz verified & auto-cleaned)"
    exit 0
fi

if [[ -z "${BIN_PATH}" || ! -f "${BIN_PATH}" ]]; then
    echo "ERROR: --bin <path-to-flxctl> is required (or pass --self-test)" >&2
    exit 2
fi

IPK_FILE="$(build_one_ipk "${ARCH}" "${BIN_PATH}" "${OUT_DIR}" "${WORK_DIR}")"
EXPECTED_ARCH="$(map_openwrt_arch "${ARCH}")"
verify_ipk_structure "${IPK_FILE}" "${EXPECTED_ARCH}" "${WORK_DIR}/verify-${EXPECTED_ARCH}"
DIGEST="$(sha256_file "${IPK_FILE}")"
printf '%s  %s\n' "${DIGEST}" "$(basename "${IPK_FILE}")" > "${OUT_DIR}/$(basename "${IPK_FILE}").sha256"
echo "PASS OpenWrt IPK built & verified: ${IPK_FILE} (sha256=${DIGEST})"
