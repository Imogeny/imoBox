package com.imobox.android.vpn

import kotlinx.serialization.Serializable

object VpnIpc {
    const val ACTION_START = "com.imobox.android.vpn.START"
    const val ACTION_STOP = "com.imobox.android.vpn.STOP"
    const val ACTION_TOGGLE = "com.imobox.android.vpn.TOGGLE"
    const val ACTION_BROADCAST_STOP = "com.imobox.android.vpn.BROADCAST_STOP"

    const val EXTRA_PROFILE_ID = "profile_id"

    const val MSG_REGISTER_CLIENT = 1
    const val MSG_UNREGISTER_CLIENT = 2
    const val MSG_START_VPN = 3
    const val MSG_STOP_VPN = 4
    const val MSG_CLEAR_LOGS = 5
    const val MSG_REQUEST_SNAPSHOT = 6

    const val MSG_STATUS_UPDATE = 101
    const val MSG_LOGS_UPDATE = 102

    const val KEY_STATUS_JSON = "status_json"
    const val KEY_LOGS_TEXT = "logs_text"
    const val KEY_PROFILE_ID = "profile_id"
}

@Serializable
enum class VpnRunState {
    STOPPED,
    STARTING,
    RUNNING,
    ERROR,
}

@Serializable
data class VpnStatusSnapshot(
    val state: VpnRunState = VpnRunState.STOPPED,
    val profileId: String? = null,
    val profileName: String = "",
    val primaryCore: String = "",
    val isCrossCore: Boolean = false,
    val hopsSummary: String = "",
    val socksPort: Int = 20808,
    val txBytes: Long = 0L,
    val rxBytes: Long = 0L,
    val txRateBps: Long = 0L,
    val rxRateBps: Long = 0L,
    val errorMessage: String? = null,
)

fun formatBytes(bytes: Long): String {
    if (bytes < 1024L) return "$bytes B"
    val kb = bytes / 1024.0
    if (kb < 1024.0) return String.format("%.1f KB", kb)
    val mb = kb / 1024.0
    if (mb < 1024.0) return String.format("%.2f MB", mb)
    val gb = mb / 1024.0
    return String.format("%.2f GB", gb)
}

fun formatRate(bps: Long): String = "${formatBytes(bps)}/s"
