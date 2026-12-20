package com.imobox.android.data

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import com.imobox.android.bridge.NativeBridge
import java.io.File
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.Socket
import java.net.URL

@Serializable
data class AndroidPrefs(
    /** "all" = proxy all apps (except imoBox); "bypass" = exclude listed apps; "only" = proxy only listed apps */
    val perAppMode: String = "all",
    val perAppPackages: Set<String> = emptySet(),
    val ipv6Enabled: Boolean = true,
)

data class SubFetchResult(
    val body: String,
    val userinfoHeader: String,
)

class StateRepository(context: Context) {
    private val appContext = context.applicationContext
    private val stateFile = File(appContext.filesDir, "state.json")
    private val prefsFile = File(appContext.filesDir, "android_prefs.json")
    private val statusFile = File(appContext.filesDir, "vpn_status.json")

    fun loadRawState(): String {
        return try {
            if (stateFile.exists()) {
                val txt = stateFile.readText(Charsets.UTF_8)
                if (txt.isNotBlank()) txt else NativeBridge.defaultStateJson()
            } else {
                val def = NativeBridge.defaultStateJson()
                saveRawState(def)
                def
            }
        } catch (_: Exception) {
            NativeBridge.defaultStateJson()
        }
    }

    fun saveRawState(json: String) {
        val tmp = File(appContext.filesDir, "state.json.tmp")
        tmp.writeText(json, Charsets.UTF_8)
        if (!tmp.renameTo(stateFile)) {
            stateFile.writeText(json, Charsets.UTF_8)
            tmp.delete()
        }
    }

    fun loadAndroidPrefs(): AndroidPrefs {
        return try {
            if (prefsFile.exists()) {
                NativeBridge.json.decodeFromString(prefsFile.readText(Charsets.UTF_8))
            } else {
                AndroidPrefs()
            }
        } catch (_: Exception) {
            AndroidPrefs()
        }
    }

    fun saveAndroidPrefs(prefs: AndroidPrefs) {
        val txt = NativeBridge.json.encodeToString(prefs)
        val tmp = File(appContext.filesDir, "android_prefs.json.tmp")
        tmp.writeText(txt, Charsets.UTF_8)
        if (!tmp.renameTo(prefsFile)) {
            prefsFile.writeText(txt, Charsets.UTF_8)
            tmp.delete()
        }
    }

    fun readPersistedVpnRunning(): Boolean {
        val st = readPersistedStatus().state
        return st == com.imobox.android.vpn.VpnRunState.RUNNING ||
            st == com.imobox.android.vpn.VpnRunState.STARTING
    }

    fun readPersistedStatus(): com.imobox.android.vpn.VpnStatusSnapshot {
        return try {
            if (!statusFile.exists()) return com.imobox.android.vpn.VpnStatusSnapshot()
            val txt = statusFile.readText(Charsets.UTF_8)
            if (txt.isBlank()) return com.imobox.android.vpn.VpnStatusSnapshot()
            NativeBridge.json.decodeFromString(txt)
        } catch (_: Exception) {
            com.imobox.android.vpn.VpnStatusSnapshot()
        }
    }

    suspend fun fetchSubscription(
        urlStr: String,
        userAgent: String?,
        viaLocalProxyPort: Int?,
    ): SubFetchResult = withContext(Dispatchers.IO) {
        val url = URL(urlStr.trim())
        val conn = if (viaLocalProxyPort != null) {
            val proxy = Proxy(Proxy.Type.SOCKS, InetSocketAddress("127.0.0.1", viaLocalProxyPort))
            url.openConnection(proxy) as HttpURLConnection
        } else {
            url.openConnection() as HttpURLConnection
        }
        try {
            conn.connectTimeout = 15_000
            conn.readTimeout = 20_000
            conn.instanceFollowRedirects = true
            conn.setRequestProperty(
                "User-Agent",
                userAgent?.takeIf { it.isNotBlank() } ?: "imoBox/0.2 (Android; sing-box)"
            )
            val code = conn.responseCode
            if (code !in 200..299) {
                throw IllegalStateException("订阅请求返回 HTTP $code")
            }
            val body = conn.inputStream.bufferedReader(Charsets.UTF_8).use { it.readText() }
            val userInfo = conn.getHeaderField("subscription-userinfo") ?: ""
            SubFetchResult(body = body, userinfoHeader = userInfo)
        } finally {
            conn.disconnect()
        }
    }

    suspend fun batchTcpPing(
        targets: List<Triple<String, String, Int>>,
        timeoutMs: Int = 2500,
    ): Map<String, Int> = coroutineScope {
        val sem = Semaphore(16)
        targets.map { (id, host, port) ->
            async(Dispatchers.IO) {
                sem.withPermit {
                    val ms = measureTcpRtt(host, port, timeoutMs)
                    id to ms
                }
            }
        }.awaitAll().toMap()
    }

    private fun measureTcpRtt(host: String, port: Int, timeoutMs: Int): Int {
        val start = System.nanoTime()
        return try {
            Socket().use { sock ->
                sock.connect(InetSocketAddress(host, port), timeoutMs)
            }
            val elapsedMs = ((System.nanoTime() - start) / 1_000_000L).toInt()
            elapsedMs.coerceAtLeast(1)
        } catch (_: Exception) {
            -1
        }
    }
}
