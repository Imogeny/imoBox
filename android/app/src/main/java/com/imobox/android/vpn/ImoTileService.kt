package com.imobox.android.vpn

import android.app.PendingIntent
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.core.content.ContextCompat
import com.imobox.android.MainActivity
import com.imobox.android.data.StateRepository

class ImoTileService : TileService() {

    override fun onStartListening() {
        super.onStartListening()
        refreshTile()
    }

    override fun onClick() {
        super.onClick()
        val repo = StateRepository(this)
        val running = repo.readPersistedVpnRunning()
        if (running) {
            sendBroadcast(Intent(VpnIpc.ACTION_BROADCAST_STOP).setPackage(packageName))
            try {
                startService(
                    Intent(this, ImoVpnService::class.java).apply {
                        action = VpnIpc.ACTION_STOP
                    }
                )
            } catch (_: Exception) {
            }
            qsTile?.let {
                it.state = Tile.STATE_INACTIVE
                it.subtitle = "已停止"
                it.updateTile()
            }
            return
        }

        val prepare = VpnService.prepare(this)
        if (prepare != null) {
            // Need user VPN permission dialog: launch MainActivity
            val launch = Intent(this, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                putExtra("auto_connect", true)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                val pi = PendingIntent.getActivity(
                    this,
                    20,
                    launch,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                startActivityAndCollapse(pi)
            } else {
                @Suppress("DEPRECATION")
                startActivityAndCollapse(launch)
            }
            return
        }

        val start = Intent(this, ImoVpnService::class.java).apply {
            action = VpnIpc.ACTION_START
        }
        ContextCompat.startForegroundService(this, start)
        qsTile?.let {
            it.state = Tile.STATE_ACTIVE
            it.subtitle = "连接中"
            it.updateTile()
        }
    }

    private fun refreshTile() {
        val tile = qsTile ?: return
        val running = StateRepository(this).readPersistedVpnRunning()
        tile.label = "imoBox"
        tile.state = if (running) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = if (running) "已连接" else "已停止"
        }
        tile.updateTile()
    }
}
