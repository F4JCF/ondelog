package fr.f4jcf.ondelog

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

/** Licence de l'appli (GPL) et licences de tout ce que contient l'APK (assets/licences.txt, tools/licences_android.py) */
@Composable
fun LicencesDialog(onClose: () -> Unit) {
    val p = LocalPal.current
    val ctx = LocalContext.current
    var tab by remember { mutableStateOf("libs") }
    val text = remember(tab) {
        ctx.assets.open(if (tab == "gpl") "gpl.txt" else "licences.txt").bufferedReader().readText().lines()
    }
    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Column(Modifier.fillMaxSize().background(p.bg).safeDrawingPadding()) {
            Row(Modifier.fillMaxWidth().background(p.panel).padding(8.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Chip("Composants", tab == "libs") { tab = "libs" }
                Chip("GPL", tab == "gpl") { tab = "gpl" }
                Spacer(Modifier.weight(1f))
                TextButton(onClose) { Text("Fermer") }
            }
            LazyColumn(Modifier.fillMaxSize().padding(horizontal = 10.dp)) {
                items(text) { l ->
                    Text(l, color = if (l.startsWith("==") || l.startsWith("---")) p.amber else p.text,
                        fontFamily = FontFamily.Monospace, fontSize = 11.sp, lineHeight = 14.sp)
                }
            }
        }
    }
}
