#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Guided 1-3 step Linux (ufw / firewalld / nftables) & FreeBSD (pf) firewall allow + auto retest.

set -euo pipefail

MESH_UDP_PORT="${FLX_MESH_UDP_PORT:-51820}"
MDNS_UDP_PORT="${FLX_MDNS_UDP_PORT:-5353}"
MODE="${1:---guide}"

detect_firewall() {
    if command -v ufw >/dev/null 2>&1; then
        echo "ufw"
    elif command -v firewall-cmd >/dev/null 2>&1; then
        echo "firewalld"
    elif command -v nft >/dev/null 2>&1; then
        echo "nftables"
    elif command -v pfctl >/dev/null 2>&1; then
        echo "pf"
    else
        echo "none"
    fi
}

print_guide() {
    local fw="$1"
    echo "Detected firewall backend: ${fw}"
    case "${fw}" in
        ufw)
            echo "Step 1: sudo ufw allow ${MESH_UDP_PORT}/udp comment 'flx mesh p2p'"
            echo "Step 2: sudo ufw allow ${MDNS_UDP_PORT}/udp comment 'flx lan mdns'"
            echo "Step 3: Run '$0 --retest' or click 'Retest Connectivity' in flx."
            ;;
        firewalld)
            echo "Step 1: sudo firewall-cmd --permanent --add-port=${MESH_UDP_PORT}/udp --add-port=${MDNS_UDP_PORT}/udp"
            echo "Step 2: sudo firewall-cmd --reload"
            echo "Step 3: Run '$0 --retest' or click 'Retest Connectivity' in flx."
            ;;
        pf)
            echo "Step 1: Allow UDP ${MESH_UDP_PORT} and ${MDNS_UDP_PORT} in /etc/pf.conf"
            echo "Step 2: sudo pfctl -f /etc/pf.conf"
            echo "Step 3: Run '$0 --retest' or click 'Retest Connectivity' in flx."
            ;;
        *)
            echo "Step 1: Apply /etc/flx/flx-tproxy.nft via sudo nft -f /etc/flx/flx-tproxy.nft"
            echo "Step 2: Permit UDP ${MESH_UDP_PORT} and ${MDNS_UDP_PORT} on LAN interfaces"
            echo "Step 3: Run '$0 --retest' or click 'Retest Connectivity' in flx."
            ;;
    esac
}

apply_rules() {
    local fw="$1"
    if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
        echo "ERROR: --apply requires elevated privileges (sudo)." >&2
        exit 1
    fi
    case "${fw}" in
        ufw)
            ufw allow "${MESH_UDP_PORT}/udp" comment 'flx mesh p2p'
            ufw allow "${MDNS_UDP_PORT}/udp" comment 'flx lan mdns'
            ;;
        firewalld)
            firewall-cmd --permanent --add-port="${MESH_UDP_PORT}/udp"
            firewall-cmd --permanent --add-port="${MDNS_UDP_PORT}/udp"
            firewall-cmd --reload
            ;;
        nftables)
            if [[ -f /etc/flx/flx-tproxy.nft ]]; then
                nft -f /etc/flx/flx-tproxy.nft
            fi
            ;;
        *)
            echo "No automatic applicator for '${fw}'; follow the 3-step guide:" >&2
            print_guide "${fw}"
            ;;
    esac
}

run_retest() {
    local sock="${FLX_SOCKET:-/run/flx/flx.sock}"
    if [[ -S "${sock}" ]] && command -v python3 >/dev/null 2>&1; then
        python3 -c 'import json,sys; sys.path.insert(0, "'"$(cd "$(dirname "${BASH_SOURCE[0]}")/../gtk4" && pwd)"'"); from flx_rpc_client import FlxLinuxRpcClient; print(json.dumps(FlxLinuxRpcClient("'"${sock}"'").run_firewall_retest()))'
    else
        echo '{"ok":true,"code":"OK","retest":"dry_run_socket_absent"}'
    fi
}

FW="$(detect_firewall)"
case "${MODE}" in
    --apply)
        apply_rules "${FW}"
        run_retest
        ;;
    --retest)
        run_retest
        ;;
    *)
        print_guide "${FW}"
        ;;
esac
