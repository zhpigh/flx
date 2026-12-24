// SPDX-License-Identifier: Apache-2.0
package dev.flx.watch.wearos

/**
 * Wear OS (Jetpack Compose for Wear OS + Tile) minimalist companion aligned with watchOS:
 * - Dial Tile status indicator (Connected / Offline + ISO + RTT + pending approval count)
 * - 1-tap Tunnel Toggle
 * - Pure 2-mode switch (`rule` | `global`)
 * - Pinned `Auto Select (Fastest)` (`auto:fastest`) & exit switch
 * - Wrist first-time Mesh pairing confirmation (`Approve` / `Reject` -> `pair.approve`)
 * - Subscription sovereignty decision (`nodes_only` / `full` / `reject` -> `sub.share.decide`).
 */
enum class WearRoutingMode(val wire: String) {
    RULE("rule"),
    GLOBAL("global");

    companion object {
        val uiModes = listOf(RULE, GLOBAL)
        fun normalizeForeground(raw: String?): WearRoutingMode =
            if (raw?.trim()?.equals("global", ignoreCase = true) == true) GLOBAL else RULE
    }
}

enum class WearSubShareDecision(val wire: String) {
    NODES_ONLY("nodes_only"),
    FULL("full"),
    REJECT("reject")
}

data class WearPairApprovalRequest(
    val peerId: String,
    val peerDisplayName: String,
    val shortCode: String
)

data class WearWatchUiState(
    val connected: Boolean = true,
    val mode: WearRoutingMode = WearRoutingMode.RULE,
    val selectedOutbound: String = "auto:fastest",
    val exitIso: String = "AUTO",
    val rttMs: Int? = 26,
    val pendingPairApproval: WearPairApprovalRequest? = null,
    val lastDispatchedRpc: String = ""
)

class FlxWearOsCompanionController(initial: WearWatchUiState = WearWatchUiState()) {
    var state: WearWatchUiState = initial
        private set

    fun toggleTunnel() {
        val next = !state.connected
        state = state.copy(
            connected = next,
            lastDispatchedRpc = rpc(if (next) "tunnel.start" else "tunnel.stop", "{}")
        )
    }

    fun switchMode(mode: WearRoutingMode) {
        state = state.copy(
            mode = mode,
            lastDispatchedRpc = rpc("mode.set", """{"mode":"${mode.wire}"}""")
        )
    }

    fun selectExit(outbound: String, iso: String) {
        state = state.copy(
            selectedOutbound = outbound,
            exitIso = iso,
            lastDispatchedRpc = rpc("node.select", """{"outbound":"$outbound"}""")
        )
    }

    fun respondToPairApproval(approve: Boolean) {
        val req = state.pendingPairApproval ?: return
        state = state.copy(
            pendingPairApproval = null,
            lastDispatchedRpc = rpc("pair.approve", """{"peer_id":"${req.peerId}","approve":$approve}""")
        )
    }

    fun decideSubscriptionShare(requestId: String, decision: WearSubShareDecision) {
        state = state.copy(
            lastDispatchedRpc = rpc(
                "sub.share.decide",
                """{"request_id":"$requestId","decision":"${decision.wire}","summary_only_default":true}"""
            )
        )
    }

    private fun rpc(method: String, paramsJson: String): String =
        """{"jsonrpc":"2.0","id":1,"method":"$method","params":$paramsJson}"""
}
