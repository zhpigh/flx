// SPDX-License-Identifier: Apache-2.0
package dev.flx.tv

/**
 * D-pad remote-first Android TV home screen controller & focus map.
 * Obeys 10-foot visual constitution:
 * - 5% overscan safe margin (54dp vertical / 96dp horizontal)
 * - 0dp hairlines; tonal elevation `#111316 -> #1C1F26 -> #272B35` + 3dp `#58A6FF` focus ring
 * - Pure 2-mode toggle (`Rule | Global`)
 * - 1-click Tunnel Toggle, pinned `Auto Select (Fastest)`, Borrow Mesh Egress
 * - Permanent QR + Short Code (`pair.regenerate`, hidden relay input)
 * - Remote D-pad directional action menu (zero bare trash icons)
 * - 3-state peer lifecycle & subscription sovereignty approval (`nodes_only` / `full` / `reject`).
 */
enum class TvFocusSlot {
    POWER_TOGGLE,
    MODE_RULE,
    MODE_GLOBAL,
    EXIT_AUTO_FASTEST,
    BORROW_MESH_EGRESS,
    REMOTE_ACTION_MENU,
    PERMANENT_PAIR_CODE
}

enum class TvRemoteKey { DPAD_UP, DPAD_DOWN, DPAD_LEFT, DPAD_RIGHT, DPAD_CENTER, MENU }

class FlxAndroidTvController(initial: TvHomeUiState = defaultState()) {
    var state: TvHomeUiState = initial
        private set

    var focusedSlot: TvFocusSlot = TvFocusSlot.POWER_TOGGLE
        private set

    var remoteMenuOpen: Boolean = false
        private set

    fun onRemoteKey(key: TvRemoteKey) {
        when (key) {
            TvRemoteKey.MENU -> remoteMenuOpen = !remoteMenuOpen
            TvRemoteKey.DPAD_DOWN -> focusedSlot = nextSlot(focusedSlot)
            TvRemoteKey.DPAD_UP -> focusedSlot = prevSlot(focusedSlot)
            TvRemoteKey.DPAD_LEFT -> if (focusedSlot == TvFocusSlot.MODE_GLOBAL) focusedSlot = TvFocusSlot.MODE_RULE
            TvRemoteKey.DPAD_RIGHT -> if (focusedSlot == TvFocusSlot.MODE_RULE) focusedSlot = TvFocusSlot.MODE_GLOBAL
            TvRemoteKey.DPAD_CENTER -> activateFocusedSlot()
        }
    }

    private fun activateFocusedSlot() {
        when (focusedSlot) {
            TvFocusSlot.POWER_TOGGLE -> state = state.copy(connected = !state.connected)
            TvFocusSlot.MODE_RULE -> state = state.copy(mode = TvRoutingMode.RULE)
            TvFocusSlot.MODE_GLOBAL -> state = state.copy(mode = TvRoutingMode.GLOBAL)
            TvFocusSlot.EXIT_AUTO_FASTEST -> state = state.copy(selectedOutbound = TvHomeUiState.AUTO_FASTEST_OUTBOUND)
            TvFocusSlot.BORROW_MESH_EGRESS -> {
                val peer = state.peers.firstOrNull { it.state == TvDeviceLifecycleState.CONNECTED }
                if (peer != null) {
                    state = state.copy(
                        selectedOutbound = "mesh:${peer.peerId}",
                        peers = state.peers.map { it.copy(borrowedAsEgress = it.peerId == peer.peerId) }
                    )
                }
            }
            TvFocusSlot.REMOTE_ACTION_MENU -> remoteMenuOpen = true
            TvFocusSlot.PERMANENT_PAIR_CODE -> regeneratePermanentPair()
        }
    }

    fun regeneratePermanentPair(newTag: String = "ATV92R44") {
        state = state.copy(
            pair = state.pair.copy(
                uri = "flx://pair?tag=$newTag&permanent=1",
                routingTag = newTag,
                ttlSecs = 0,
                permanent = true
            )
        )
    }

    fun disconnectPeerKeepRecord(peerId: String) {
        state = state.copy(
            peers = state.peers.map {
                if (it.peerId == peerId) it.copy(state = TvDeviceLifecycleState.DISCONNECTED, rttMs = null, borrowedAsEgress = false)
                else it
            }
        )
    }

    fun reconnectPeer(peerId: String) {
        state = state.copy(
            peers = state.peers.map {
                if (it.peerId == peerId) it.copy(state = TvDeviceLifecycleState.CONNECTED, rttMs = 3) else it
            }
        )
    }

    fun forgetPeer(peerId: String) {
        state = state.copy(peers = state.peers.filterNot { it.peerId == peerId })
    }

    fun buildRpcJson(method: String, paramsJson: String = "{}"): String =
        """{"jsonrpc":"2.0","id":1,"method":"$method","params":$paramsJson}"""

    private fun nextSlot(slot: TvFocusSlot): TvFocusSlot {
        val values = TvFocusSlot.entries
        return values[(values.indexOf(slot) + 1) % values.size]
    }

    private fun prevSlot(slot: TvFocusSlot): TvFocusSlot {
        val values = TvFocusSlot.entries
        return values[(values.indexOf(slot) - 1 + values.size) % values.size]
    }

    companion object {
        const val OVERSCAN_VERTICAL_DP = 54
        const val OVERSCAN_HORIZONTAL_DP = 96
        const val FOCUS_RING_DP = 3
        const val BG_CANVAS_HEX = "#111316"
        const val BG_ELEVATED_HEX = "#1C1F26"
        const val BG_RAISED_HEX = "#272B35"
        const val ACCENT_HEX = "#58A6FF"

        fun defaultState(): TvHomeUiState = TvHomeUiState(
            nodes = listOf(
                TvOutboundNode("JP-Tokyo-01", "203.0.113.10", 443, "VLESS", "JP", 36),
                TvOutboundNode("SG-Marina-01", "203.0.113.11", 443, "Hysteria2", "SG", 26)
            ),
            peers = listOf(
                TvMeshPeer("peer-phone", "Owner Phone", "lan_direct", 2, TvDeviceLifecycleState.CONNECTED, isMyDevice = true)
            )
        )
    }
}
