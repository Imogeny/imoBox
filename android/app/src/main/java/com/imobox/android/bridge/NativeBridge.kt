package com.imobox.android.bridge

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

object NativeBridge {
    init {
        System.loadLibrary("imobox_ffi")
    }

    val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        isLenient = true
    }

    external fun version(): String
    external fun defaultStateJson(): String
    external fun viewStateJson(stateJson: String): String
    external fun importTextJson(stateJson: String, groupId: String, rawText: String): String
    external fun applySubscriptionJson(
        stateJson: String,
        groupId: String,
        body: String,
        userinfoHeader: String,
    ): String
    external fun upsertGroupJson(stateJson: String, formJson: String): String
    external fun deleteGroupJson(stateJson: String, groupId: String): String
    external fun upsertNodeJson(stateJson: String, formJson: String): String
    external fun upsertChainJson(stateJson: String, formJson: String): String
    external fun deleteProfileJson(stateJson: String, profileId: String): String
    external fun updateSettingsJson(stateJson: String, patchJson: String): String
    external fun updateLatenciesJson(stateJson: String, mapJson: String): String
    external fun compileAndroidPlanJson(
        stateJson: String,
        profileId: String,
        basePort: Int,
        assetDir: String,
        protectPath: String,
    ): String
    external fun stripAnsi(raw: String): String
}

@Serializable
data class SubInfoDto(
    val upload: Long? = null,
    val download: Long? = null,
    val total: Long? = null,
    val expire: Long? = null,
)

@Serializable
data class GroupDto(
    val id: String,
    val name: String,
    val core: String = "sing-box",
    @SerialName("subscription_url") val subscriptionUrl: String? = null,
    @SerialName("user_agent") val userAgent: String? = null,
    @SerialName("sub_info") val subInfo: SubInfoDto? = null,
    @SerialName("last_updated") val lastUpdated: String? = null,
    @SerialName("profile_count") val profileCount: Int = 0,
)

@Serializable
data class NodeFormDto(
    val id: String? = null,
    @SerialName("group_id") val groupId: String,
    val name: String,
    val protocol: String = "vless",
    val server: String = "",
    @SerialName("server_port") val serverPort: Int = 443,
    @SerialName("uuid_or_password") val uuidOrPassword: String = "",
    @SerialName("method_or_security") val methodOrSecurity: String = "none",
    val flow: String = "",
    val username: String = "",
    val obfs: String = "",
    @SerialName("obfs_password") val obfsPassword: String = "",
    val transport: String = "tcp",
    val path: String = "",
    val host: String = "",
    @SerialName("service_name") val serviceName: String = "",
    @SerialName("xhttp_mode") val xhttpMode: String = "",
    val tls: String = "tls",
    val sni: String = "",
    val fingerprint: String = "chrome",
    @SerialName("public_key") val publicKey: String = "",
    @SerialName("short_id") val shortId: String = "",
    val alpn: String = "",
    val insecure: Boolean = false,
    @SerialName("core_override") val coreOverride: String? = null,
)

@Serializable
data class ProfileDto(
    val id: String,
    @SerialName("group_id") val groupId: String,
    val name: String,
    @SerialName("is_chain") val isChain: Boolean = false,
    @SerialName("type_label") val typeLabel: String = "",
    @SerialName("endpoint_display") val endpointDisplay: String = "",
    @SerialName("resolved_core") val resolvedCore: String = "sing-box",
    @SerialName("core_override") val coreOverride: String? = null,
    @SerialName("latency_ms") val latencyMs: Int? = null,
    @SerialName("raw_uri") val rawUri: String? = null,
    val server: String? = null,
    @SerialName("server_port") val serverPort: Int? = null,
    val hops: List<String> = emptyList(),
    @SerialName("node_form") val nodeForm: NodeFormDto? = null,
)

@Serializable
data class SettingsDto(
    @SerialName("mixed_port") val mixedPort: Int = 20808,
    @SerialName("allow_lan") val allowLan: Boolean = false,
    @SerialName("routing_mode") val routingMode: String = "bypass-cn",
    @SerialName("tun_mtu") val tunMtu: Int = 1500,
    @SerialName("dns_remote") val dnsRemote: String = "https://1.1.1.1/dns-query",
    @SerialName("dns_direct") val dnsDirect: String = "223.5.5.5",
    @SerialName("log_level") val logLevel: String = "warning",
    @SerialName("ai_agent_optimize") val aiAgentOptimize: Boolean = true,
)

@Serializable
data class ViewStateResponse(
    val ok: Boolean = false,
    val error: String? = null,
    @SerialName("state_json") val stateJson: String = "",
    val groups: List<GroupDto> = emptyList(),
    val profiles: List<ProfileDto> = emptyList(),
    @SerialName("active_group_id") val activeGroupId: String? = null,
    @SerialName("selected_profile_id") val selectedProfileId: String? = null,
    val settings: SettingsDto = SettingsDto(),
)

@Serializable
data class StateMutationResponse(
    val ok: Boolean = false,
    val error: String? = null,
    @SerialName("state_json") val stateJson: String = "",
    @SerialName("imported_count") val importedCount: Int = 0,
    @SerialName("group_id") val groupId: String? = null,
    @SerialName("profile_id") val profileId: String? = null,
    val warnings: List<String> = emptyList(),
)

@Serializable
data class GroupFormDto(
    val id: String? = null,
    val name: String,
    val core: String = "sing-box",
    @SerialName("subscription_url") val subscriptionUrl: String? = null,
    @SerialName("user_agent") val userAgent: String? = null,
)

@Serializable
data class ChainFormDto(
    val id: String? = null,
    @SerialName("group_id") val groupId: String,
    val name: String,
    val hops: List<String>,
)

@Serializable
data class SettingsPatchDto(
    @SerialName("mixed_port") val mixedPort: Int? = null,
    @SerialName("allow_lan") val allowLan: Boolean? = null,
    @SerialName("routing_mode") val routingMode: String? = null,
    @SerialName("tun_mtu") val tunMtu: Int? = null,
    @SerialName("dns_remote") val dnsRemote: String? = null,
    @SerialName("dns_direct") val dnsDirect: String? = null,
    @SerialName("log_level") val logLevel: String? = null,
    @SerialName("ai_agent_optimize") val aiAgentOptimize: Boolean? = null,
    @SerialName("active_group_id") val activeGroupId: String? = null,
    @SerialName("selected_profile_id") val selectedProfileId: String? = null,
)

@Serializable
data class PlanProcessDto(
    val id: String,
    val core: String,
    val role: String,
    @SerialName("config_json") val configJson: String,
    @SerialName("wait_ready_port") val waitReadyPort: Int? = null,
)

@Serializable
data class PlanHopDto(
    val name: String,
    val core: String,
)

@Serializable
data class AndroidPlanResponse(
    val ok: Boolean = false,
    val error: String? = null,
    @SerialName("socks_port") val socksPort: Int = 20808,
    @SerialName("http_port") val httpPort: Int = 20808,
    @SerialName("primary_core") val primaryCore: String = "sing-box",
    @SerialName("is_cross_core") val isCrossCore: Boolean = false,
    val hops: List<PlanHopDto> = emptyList(),
    val processes: List<PlanProcessDto> = emptyList(),
    @SerialName("tun_mtu") val tunMtu: Int = 1500,
)
