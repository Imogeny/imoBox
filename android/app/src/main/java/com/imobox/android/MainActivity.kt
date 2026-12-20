package com.imobox.android

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.core.content.ContextCompat
import com.imobox.android.ui.ImoBoxApp
import com.imobox.android.ui.ImoBoxTheme
import com.imobox.android.ui.MainViewModel

class MainActivity : ComponentActivity() {

    private val vm: MainViewModel by viewModels()
    private var pendingProfileId: String? = null

    private val vpnPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        if (result.resultCode == RESULT_OK) {
            vm.startVpn(pendingProfileId)
        }
        pendingProfileId = null
    }

    private val notifPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { _ -> }

    private val exportLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/json")
    ) { uri ->
        if (uri != null) {
            try {
                contentResolver.openOutputStream(uri)?.use { out ->
                    out.write(vm.exportStateJson().toByteArray(Charsets.UTF_8))
                }
            } catch (_: Exception) {
            }
        }
    }

    private val importLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument()
    ) { uri ->
        if (uri != null) {
            try {
                val txt = contentResolver.openInputStream(uri)?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }
                if (!txt.isNullOrBlank()) {
                    vm.importStateJson(txt)
                }
            } catch (_: Exception) {
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        requestNotificationPermissionIfNeeded()

        setContent {
            ImoBoxTheme {
                ImoBoxApp(
                    vm = vm,
                    onRequestConnect = { pid -> connectWithPermissionCheck(pid) },
                    onRequestExportState = { exportLauncher.launch("imobox-state.json") },
                    onRequestImportState = { importLauncher.launch(arrayOf("application/json", "text/plain", "*/*")) },
                )
            }
        }

        if (intent?.getBooleanExtra("auto_connect", false) == true) {
            connectWithPermissionCheck(null)
        }
    }

    override fun onStart() {
        super.onStart()
        vm.onUiStart()
    }

    override fun onStop() {
        vm.onUiStop()
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (intent.getBooleanExtra("auto_connect", false)) {
            connectWithPermissionCheck(null)
        }
    }

    private fun connectWithPermissionCheck(profileId: String?) {
        val prepare = VpnService.prepare(this)
        if (prepare != null) {
            pendingProfileId = profileId
            vpnPermissionLauncher.launch(prepare)
        } else {
            vm.startVpn(profileId)
        }
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
}
