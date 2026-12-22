package com.imobox.android.vpn

import android.content.Context
import com.imobox.android.BuildConfig
import com.imobox.android.bridge.NativeBridge
import com.imobox.android.bridge.PlanProcessDto
import java.io.File
import java.net.InetSocketAddress
import java.net.Socket
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.CopyOnWriteArrayList

class CoreProcessManager(
    private val context: Context,
    private val onLogLine: (String) -> Unit,
    private val onUnexpectedExit: (String, Int) -> Unit,
) {
    private val running = CopyOnWriteArrayList<ManagedProc>()
    private val runtimeDir = File(context.cacheDir, "imobox_runtime").apply { mkdirs() }
    private val rulesDir = File(context.filesDir, "rules").apply { mkdirs() }
    private val timeFmt = SimpleDateFormat("HH:mm:ss", Locale.US)

    companion object {
        private val BUNDLED_RULE_FILES = listOf(
            "geoip.dat",
            "geosite.dat",
            "geoip-cn.srs",
            "geosite-cn.srs",
        )
    }

    /**
     * Extracts bundled geoip/geosite rules from APK assets into persistent `filesDir/rules`
     * on first launch or after an app upgrade.
     */
    fun ensureRulesExtracted(): File {
        rulesDir.mkdirs()
        val versionStamp = File(rulesDir, ".version")
        val targetStamp = "${BuildConfig.VERSION_CODE}:${BuildConfig.VERSION_NAME}"
        val stampMatches = try {
            versionStamp.exists() && versionStamp.readText(Charsets.UTF_8).trim() == targetStamp
        } catch (_: Exception) {
            false
        }
        val allPresent = BUNDLED_RULE_FILES.all { name ->
            val f = File(rulesDir, name)
            f.exists() && f.length() > 0L
        }
        if (stampMatches && allPresent) {
            return rulesDir
        }

        var extractedCount = 0
        for (name in BUNDLED_RULE_FILES) {
            try {
                val dst = File(rulesDir, name)
                val tmp = File(rulesDir, "$name.tmp")
                context.assets.open("rules/$name").use { input ->
                    tmp.outputStream().use { output ->
                        input.copyTo(output, bufferSize = 32 * 1024)
                    }
                }
                if (!tmp.renameTo(dst)) {
                    tmp.copyTo(dst, overwrite = true)
                    tmp.delete()
                }
                extractedCount++
            } catch (e: Exception) {
                logSystem("engine", "释放规则文件 $name 失败: ${e.message}")
            }
        }
        if (extractedCount == BUNDLED_RULE_FILES.size) {
            try {
                versionStamp.writeText(targetStamp, Charsets.UTF_8)
            } catch (_: Exception) {
            }
            logSystem("engine", "已就绪内置大陆分流规则 ($extractedCount 项)")
        }
        return rulesDir
    }

    private data class ManagedProc(
        val id: String,
        val process: Process,
        val readerThread: Thread,
        @Volatile var stopping: Boolean = false,
    )

    private fun timestamp(): String = synchronized(timeFmt) { timeFmt.format(Date()) }

    fun logSystem(tag: String, msg: String) {
        onLogLine("[${timestamp()}] [$tag] $msg")
    }

    fun startProcesses(specs: List<PlanProcessDto>) {
        stopAll()

        val libDir = File(context.applicationInfo.nativeLibraryDir)
        val memLimit = if (specs.size > 1) "48MiB" else "72MiB"

        for (spec in specs) {
            val binName = when (spec.core) {
                "xray" -> "libxray.so"
                else -> "libsingbox.so"
            }
            val binFile = File(libDir, binName)
            if (!binFile.exists()) {
                throw IllegalStateException("内核二进制缺失: ${binFile.absolutePath}")
            }

            val cfgFile = File(runtimeDir, "${spec.id}.json")
            cfgFile.writeText(spec.configJson, Charsets.UTF_8)

            val cmd = when (spec.core) {
                "xray" -> listOf(binFile.absolutePath, "run", "-c", cfgFile.absolutePath)
                else -> listOf(binFile.absolutePath, "run", "-c", cfgFile.absolutePath)
            }

            logSystem("engine", "启动 ${spec.id} (${spec.core}) ...")
            val pb = ProcessBuilder(cmd)
                .directory(runtimeDir)
                .redirectErrorStream(true)
            pb.environment()["GOGC"] = "30"
            pb.environment()["GOMEMLIMIT"] = memLimit
            pb.environment()["XRAY_LOCATION_ASSET"] = rulesDir.absolutePath

            val proc = pb.start()
            val managedRef = arrayOfNulls<ManagedProc>(1)
            val reader = Thread({
                try {
                    proc.inputStream.bufferedReader(Charsets.UTF_8).useLines { lines ->
                        for (raw in lines) {
                            val clean = NativeBridge.stripAnsi(raw).trimEnd()
                            if (clean.isNotBlank()) {
                                onLogLine("[${timestamp()}] [${spec.id}] $clean")
                            }
                        }
                    }
                } catch (_: Exception) {
                }
                val code = try {
                    proc.waitFor()
                } catch (_: Exception) {
                    -1
                }
                val m = managedRef[0]
                if (m != null && !m.stopping) {
                    logSystem("engine", "${spec.id} 异常退出 (code=$code)")
                    onUnexpectedExit(spec.id, code)
                }
            }, "imobox-log-${spec.id}")
            reader.isDaemon = true

            val managed = ManagedProc(spec.id, proc, reader, stopping = false)
            managedRef[0] = managed
            running.add(managed)
            reader.start()

            spec.waitReadyPort?.let { port ->
                if (!waitPortReady(port, proc, timeoutMs = 6000)) {
                    stopAll()
                    throw IllegalStateException("${spec.id} 未能在端口 $port 就绪，请查看日志")
                }
                logSystem("engine", "${spec.id} 已就绪 (127.0.0.1:$port)")
            }
        }
    }

    fun stopAll() {
        val snapshot = running.toList()
        running.clear()
        for (m in snapshot.reversed()) {
            m.stopping = true
            try {
                m.process.destroy()
            } catch (_: Exception) {
            }
        }
        val deadline = System.currentTimeMillis() + 800L
        for (m in snapshot) {
            val left = (deadline - System.currentTimeMillis()).coerceAtLeast(10L)
            try {
                if (!m.process.waitFor(left, java.util.concurrent.TimeUnit.MILLISECONDS)) {
                    m.process.destroyForcibly()
                }
            } catch (_: Exception) {
                try {
                    m.process.destroyForcibly()
                } catch (_: Exception) {
                }
            }
        }
    }

    private fun waitPortReady(port: Int, proc: Process, timeoutMs: Long): Boolean {
        val deadline = System.currentTimeMillis() + timeoutMs
        while (System.currentTimeMillis() < deadline) {
            if (!proc.isAlive) return false
            try {
                Socket().use { s ->
                    s.connect(InetSocketAddress("127.0.0.1", port), 150)
                }
                return true
            } catch (_: Exception) {
                try {
                    Thread.sleep(50)
                } catch (_: InterruptedException) {
                    return false
                }
            }
        }
        return false
    }
}
