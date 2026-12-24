package com.imobox.android.vpn

import android.net.LocalServerSocket
import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.ParcelFileDescriptor
import android.system.Os
import java.io.File
import java.io.IOException
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Lightweight Unix domain socket (FILESYSTEM namespace) server implementing sing-box's
 * `protect_path` SCM_RIGHTS protocol (`github.com/sagernet/sing/common/control/protect_unix.go`).
 *
 * Protocol:
 * 1. Client (`libsingbox.so`) connects to `socketPath` (AF_UNIX, SOCK_STREAM)
 * 2. Client sends 1 dummy byte (`0x01`) + SCM_RIGHTS ancillary file descriptor(s)
 * 3. Server calls `protectFd(fd)` -> `VpnService.protect(fd)` and closes its received fd copies
 * 4. Server writes 1 byte (`0x00`) on success (or closes without writing on failure)
 */
class ProtectSocketServer(
    private val socketFile: File,
    private val protectFd: (Int) -> Boolean,
    private val onLog: (String) -> Unit,
) {
    private val running = AtomicBoolean(false)

    @Volatile
    private var boundSocket: LocalSocket? = null

    @Volatile
    private var serverSocket: LocalServerSocket? = null

    @Volatile
    private var acceptThread: Thread? = null

    @Volatile
    private var workerPool: ExecutorService? = null

    val path: String
        get() = socketFile.absolutePath

    fun start() {
        stop()
        socketFile.parentFile?.mkdirs()
        if (socketFile.exists()) {
            socketFile.delete()
        }

        val bindSock = LocalSocket(LocalSocket.SOCKET_STREAM)
        bindSock.bind(
            LocalSocketAddress(
                socketFile.absolutePath,
                LocalSocketAddress.Namespace.FILESYSTEM,
            )
        )
        val server = LocalServerSocket(bindSock.fileDescriptor)

        boundSocket = bindSock
        serverSocket = server
        running.set(true)

        val pool = Executors.newCachedThreadPool { r ->
            Thread(r, "imobox-protect-worker").apply { isDaemon = true }
        }
        workerPool = pool

        val t = Thread({
            while (running.get()) {
                val client = try {
                    server.accept()
                } catch (_: IOException) {
                    break
                } catch (_: Throwable) {
                    break
                }
                try {
                    pool.execute { handleClient(client) }
                } catch (_: Throwable) {
                    try {
                        client.close()
                    } catch (_: Exception) {
                    }
                }
            }
        }, "imobox-protect-accept")
        t.isDaemon = true
        acceptThread = t
        t.start()
        onLog("socket 保护通道已就绪 (${socketFile.name})")
    }

    private fun handleClient(client: LocalSocket) {
        try {
            client.soTimeout = 2000
            val byteRead = client.inputStream.read()
            val fds = client.ancillaryFileDescriptors
            if (byteRead < 0 || fds == null || fds.isEmpty()) {
                return
            }

            var allProtected = true
            for (fd in fds) {
                var pfd: ParcelFileDescriptor? = null
                try {
                    pfd = ParcelFileDescriptor.dup(fd)
                    if (!protectFd(pfd.fd)) {
                        allProtected = false
                    }
                } catch (_: Throwable) {
                    allProtected = false
                } finally {
                    try {
                        pfd?.close()
                    } catch (_: Exception) {
                    }
                    try {
                        Os.close(fd)
                    } catch (_: Exception) {
                    }
                }
            }

            if (allProtected) {
                client.outputStream.write(0)
                client.outputStream.flush()
            }
        } catch (_: Throwable) {
        } finally {
            try {
                client.close()
            } catch (_: Exception) {
            }
        }
    }

    fun stop() {
        running.set(false)
        val srv = serverSocket
        serverSocket = null
        try {
            srv?.close()
        } catch (_: Exception) {
        }

        val bs = boundSocket
        boundSocket = null
        try {
            bs?.close()
        } catch (_: Exception) {
        }

        val pool = workerPool
        workerPool = null
        try {
            pool?.shutdownNow()
        } catch (_: Exception) {
        }

        acceptThread = null
        try {
            if (socketFile.exists()) {
                socketFile.delete()
            }
        } catch (_: Exception) {
        }
    }
}
