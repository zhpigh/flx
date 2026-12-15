// SPDX-License-Identifier: Apache-2.0
package dev.flx.tv

/**
 * Android TV (Leanback / Compose for TV) Wave 18B models aligned 1:1 with tvOS &
 * `contracts/rpc-contract-vectors.json`.
 */
enum class TvRoutingMode(val wire: String) {
    RULE("rule"),
    GLOBAL("global");

    companion object {
        val uiModes: List<TvRoutingMode> = listOf(RULE, GLOBAL)
        fun normalizeForeground(raw: String?): TvRoutingMode =
            if (raw?.trim()?.equals("global", ignoreCase = true) == true) GLOBAL else RULE
    }
}

enum class TvMatchedLayer(val wire: String) {
    ANTI_SELF_LOCKOUT("anti_self_lockout"),
    NODE_POLICY("node_policy"),
    USER_RULE("user_rule"),
    GLOBAL_DEFAULT("global_default")
}

enum class TvDeviceLifecycleState(val wire: String) {
    PENDING_APPROVAL("pending_approval"),
    CONNECTED("connected"),
    DISCONNECTED("disconnected")
}

enum class TvSubscriptionShareDecision(val wire: String) {
    NODES_ONLY("nodes_only"),
    FULL("full"),
    REJECT("reject")
}

data class TvOutboundNode(
    val name: String,
    val server: String,
    val port: Int,
    val protocol: String,
    val regionIso: String,
    val lastRttMs: Int?,
    val isInfoNode: Boolean = false,
    val modeOverride: String = "follow_global"
) {
    val isInfoPlaceholder: Boolean
        get() {
            val lower = name.trim().lowercase()
            if (lower == "direct" || lower == "reject") return false
            if (isInfoNode || port <= 0) return true
            val s = server.trim().lowercase()
            if (s.isEmpty() || s == "localhost" || s.startsWith("127.") || s.startsWith("0.") || s.startsWith("198.18.") || s.startsWith("198.19.")) {
                return true
            }
            val compact = lower.filterNot { it.isWhitespace() }
            val kws = listOf("traffic reset", "expire", "remaining", "剩余流量", "套餐到期", "官网", "公告", "续费", "gb|", "gb/")
            return kws.any { lower.contains(it) || compact.contains(it) }
        }
}

data class TvMeshPeer(
    val peerId: String,
    val displayName: String,
    val medium: String,
    val rttMs: Int?,
    val state: TvDeviceLifecycleState,
    val isMyDevice: Boolean,
    val borrowedAsEgress: Boolean = false
)

data class TvPermanentPair(
    val uri: String,
    val routingTag: String,
    val ttlSecs: Int = 0,
    val permanent: Boolean = true,
    val showAdvancedRelay: Boolean = false
) {
    val shortCode: String
        get() {
            val clean = routingTag.uppercase().filter { it.isLetterOrDigit() }.take(8)
            return if (clean.length > 4) "${clean.substring(0, 4)}-${clean.substring(4)}" else clean
        }
}

data class TvHomeUiState(
    val connected: Boolean = false,
    val mode: TvRoutingMode = TvRoutingMode.RULE,
    val selectedOutbound: String = AUTO_FASTEST_OUTBOUND,
    val sortByLatency: Boolean = true,
    val filterRegion: String = "ALL",
    val nodes: List<TvOutboundNode> = emptyList(),
    val peers: List<TvMeshPeer> = emptyList(),
    val pair: TvPermanentPair = TvPermanentPair("flx://pair?tag=ATV48K92&permanent=1", "ATV48K92"),
    val summaryOnlySubscriptions: Boolean = true,
    val lanDiscoveryHealthy: Boolean = true
) {
    val fastestEligibleNode: TvOutboundNode?
        get() {
            val eligible = nodes.filter { !it.isInfoPlaceholder && it.modeOverride != "rule_only" }
            return eligible.filter { (it.lastRttMs ?: 0) > 0 }.minByOrNull { it.lastRttMs ?: Int.MAX_VALUE }
                ?: eligible.firstOrNull()
        }

    companion object {
        const val AUTO_FASTEST_OUTBOUND = "auto:fastest"
        val RULE_CONDITION_TYPES = listOf(
            "service_pack", "app_process", "domain_suffix", "ip_cidr", "api_endpoint", "process_and_target"
        )
    }
}
