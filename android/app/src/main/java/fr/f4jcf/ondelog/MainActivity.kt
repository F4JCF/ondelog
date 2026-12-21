package fr.f4jcf.ondelog

import android.Manifest
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.List
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material.icons.filled.WifiTethering
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector

enum class Tab(val label: String, val icon: ImageVector) {
    TRAFIC("Trafic", Icons.Filled.Edit),
    CARNET("Carnet", Icons.Filled.List),
    SPOTS("Spots", Icons.Filled.WifiTethering),
    SYNCHRO("Synchro", Icons.Filled.Sync),
    REGLAGES("Réglages", Icons.Filled.Settings),
}

class MainActivity : ComponentActivity() {
    private val askLocation = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { r ->
        if (r.values.any { it }) Model.startGps()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = androidx.activity.SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = androidx.activity.SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        askLocation.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION))
        setContent { Root() }
    }

    override fun onResume() {
        super.onResume()
        Model.resume()
        Model.startGps()
        applyScreenOn()
    }

    override fun onPause() {
        super.onPause()
        Model.pause()
        Model.stopGps()
    }

    fun applyScreenOn() {
        if (Model.prefs.keepScreenOn) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
}

@Composable
fun Root() {
    val pv by Model.prefsVersion.collectAsState()
    val pal = remember(pv) { palette(Model.prefs.theme) }
    val form = remember { FormState() }
    var tab by rememberSaveable { mutableStateOf(Tab.TRAFIC) }
    val act = androidx.compose.ui.platform.LocalContext.current as? ComponentActivity
    androidx.compose.runtime.LaunchedEffect(pal) {
        val st = if (pal.dark) androidx.activity.SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        else androidx.activity.SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT)
        act?.enableEdgeToEdge(statusBarStyle = st, navigationBarStyle = st)
    }
    OndeTheme(pal) {
        Scaffold(
            containerColor = pal.bg,
            bottomBar = {
                NavigationBar(containerColor = pal.panel) {
                    for (t in Tab.entries) {
                        NavigationBarItem(
                            selected = tab == t, onClick = { tab = t },
                            icon = { Icon(t.icon, contentDescription = t.label) }, label = { Text(t.label) },
                            colors = NavigationBarItemDefaults.colors(
                                selectedIconColor = pal.onAmber, indicatorColor = pal.amber, selectedTextColor = pal.amber,
                                unselectedIconColor = pal.muted, unselectedTextColor = pal.muted,
                            ),
                        )
                    }
                }
            },
        ) { pad ->
            Box(Modifier.fillMaxSize().padding(pad)) {
                when (tab) {
                    Tab.TRAFIC -> TraficScreen(form)
                    Tab.CARNET -> CarnetScreen()
                    Tab.SPOTS -> SpotsScreen(form) { tab = Tab.TRAFIC }
                    Tab.SYNCHRO -> SyncScreen()
                    Tab.REGLAGES -> SettingsScreen()
                }
            }
        }
    }
}
