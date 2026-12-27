package fr.f4jcf.ondelog

import android.app.Activity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale

// ---------------- Carnet ----------------

@Composable
fun CarnetScreen() {
    val p = LocalPal.current
    val ver by Model.version.collectAsState()
    var search by remember { mutableStateOf("") }
    var onlyOp by remember { mutableStateOf(false) }
    var edit by remember { mutableStateOf<Qso?>(null) }
    var msg by remember { mutableStateOf("") }
    val op = remember(ver) { Model.activeOp() }
    val all = remember(ver, onlyOp, op) { if (onlyOp && op != null) Model.db.byOperation(op.s("uuid")) else Model.db.allActive() }
    val s = search.trim().uppercase()
    val shown = remember(all, s) { if (s.isEmpty()) all else all.filter { it.call.contains(s) || Ham.theirRef(it).contains(s) || it.name.uppercase().contains(s) } }
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        if (uri != null) scope.launch {
            msg = withContext(Dispatchers.IO) {
                try {
                    ctx.contentResolver.openOutputStream(uri)?.use { it.write(Ham.adif(shown.sortedBy { q -> q.start }, BuildConfig.VERSION_NAME).toByteArray()) }
                    "${shown.size} QSO exportés"
                } catch (e: Exception) {
                    "Export impossible : ${e.message}"
                }
            }
        }
    }
    Column(Modifier.fillMaxSize().imePadding()) {
        Panel("Carnet · ${shown.size} QSO") {
            Field("Rechercher (indicatif, nom, référence)", search, { search = it }, Modifier.fillMaxWidth(), caps = true)
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (op != null) {
                    Switch(onlyOp, { onlyOp = it }); Spacer(Modifier.width(6.dp))
                    Text("Opération active seulement", color = p.text, fontSize = 14.sp, modifier = Modifier.weight(1f))
                } else Spacer(Modifier.weight(1f))
                OutlinedButton({
                    val name = (if (onlyOp && op != null) "${op.s("program")}-${op.s("refs")}" else "ondelog") +
                        "-" + Ham.utcNow().take(10) + ".adi"
                    export.launch(name.replace(Regex("[^A-Za-z0-9._-]"), "_"))
                }) { Text("Exporter ADIF") }
            }
            if (msg.isNotEmpty()) Text(msg, color = p.green)
        }
        LazyColumn(Modifier.padding(horizontal = 12.dp)) {
            items(shown, key = { it.uuid }) { q ->
                QsoLine(q) { edit = q.copyDeep() }
                HorizontalDivider(color = p.border.copy(alpha = 0.4f))
            }
        }
    }
    edit?.let { q -> EditDialog(q) { edit = null } }
}

@Composable
fun EditDialog(q0: Qso, onClose: () -> Unit) {
    val p = LocalPal.current
    var call by remember { mutableStateOf(q0.call) }
    var start by remember { mutableStateOf(q0.start.take(16)) }
    var freq by remember { mutableStateOf(if (q0.freq > 0) String.format(Locale.ROOT, "%.4f", q0.freq) else "") }
    var mode by remember { mutableStateOf(q0.mode) }
    var rs by remember { mutableStateOf(q0.rstSent) }
    var rr by remember { mutableStateOf(q0.rstRcvd) }
    var name by remember { mutableStateOf(q0.name) }
    var qth by remember { mutableStateOf(q0.qth) }
    var grid by remember { mutableStateOf(q0.gridsquare) }
    var comment by remember { mutableStateOf(q0.comment) }
    var confirmDel by remember { mutableStateOf(false) }
    var err by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onClose, containerColor = p.panel,
        title = { Text("Modifier le QSO", color = p.text) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Field("Indicatif", call, { call = it.uppercase() }, Modifier.fillMaxWidth(), caps = true, mono = true, color = p.call)
                Field("Début UTC (AAAA-MM-JJ HH:MM)", start, { start = it }, Modifier.fillMaxWidth(), mono = true)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Field("MHz", freq, { freq = it }, Modifier.weight(1f), number = true, mono = true)
                    Field("Mode", mode, { mode = it.uppercase() }, Modifier.weight(1f), caps = true)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Field("RST env.", rs, { rs = it }, Modifier.weight(1f), number = true)
                    Field("RST reçu", rr, { rr = it }, Modifier.weight(1f), number = true)
                }
                Field("Nom", name, { name = it }, Modifier.fillMaxWidth())
                Field("QTH", qth, { qth = it }, Modifier.fillMaxWidth())
                Field("Locator", grid, { grid = it.uppercase() }, Modifier.fillMaxWidth(), caps = true)
                Field("Commentaire", comment, { comment = it }, Modifier.fillMaxWidth())
                val r = Ham.theirRef(q0)
                if (r.isNotEmpty()) Muted("Référence contactée : $r")
                Muted("Modifié le ${java.text.SimpleDateFormat("dd/MM/yyyy HH:mm", Locale.FRANCE).format(java.util.Date(q0.updatedAt))}")
                if (err.isNotEmpty()) Text(err, color = p.red)
                if (confirmDel) {
                    Text("Supprimer ce QSO sur tous les appareils ?", color = p.red, fontWeight = FontWeight.Bold)
                    Row {
                        TextButton({ confirmDel = false }) { Text("Non") }
                        TextButton({
                            q0.deleted = true; Model.saveEdit(q0); onClose()
                        }) { Text("Oui, supprimer", color = p.red) }
                    }
                }
            }
        },
        confirmButton = {
            TextButton({
                val st = start.trim().replace('T', ' ')
                if (!Regex("""\d{4}-\d{2}-\d{2} \d{2}:\d{2}""").matches(st.take(16)) || st.length < 16) { err = "Date invalide"; return@TextButton }
                val q = q0.copyDeep()
                q.call = call.trim().uppercase()
                q.start = if (st.take(16) == q0.start.take(16)) q0.start else st.take(16) + ":00"
                q.freq = freq.replace(',', '.').toDoubleOrNull() ?: 0.0
                Ham.bandFor(q.freq).takeIf { it.isNotEmpty() }?.let { q.band = it }
                q.mode = mode.trim(); q.rstSent = rs.trim(); q.rstRcvd = rr.trim(); q.name = name.trim(); q.qth = qth.trim()
                q.gridsquare = grid.trim(); q.comment = comment.trim()
                Model.saveEdit(q)
                onClose()
            }) { Text("Enregistrer") }
        },
        dismissButton = {
            Row {
                TextButton({ confirmDel = true }) { Text("Supprimer", color = p.red) }
                TextButton(onClose) { Text("Annuler") }
            }
        },
    )
}

// ---------------- Spots ----------------

@Composable
fun SpotsScreen(form: FormState, goTrafic: () -> Unit) {
    val p = LocalPal.current
    val spots by Model.spots.collectAsState()
    val msg by Model.spotsMsg.collectAsState()
    val ver by Model.version.collectAsState()
    var filter by remember { mutableStateOf("Tous") }
    var selfMsg by remember { mutableStateOf("") }
    var comment by remember { mutableStateOf("QRV") }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { if (spots.isEmpty()) Model.refreshSpots() }
    val op = remember(ver) { Model.activeOp() }
    val shown = spots.filter { filter == "Tous" || it.source == filter }
    Column(Modifier.fillMaxSize()) {
        Panel("Spots des activations", right = {
            TextButton({ Model.refreshSpots() }) { Text("Actualiser") }
        }) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (f in listOf("Tous", "POTA", "SOTA", "WWFF")) Chip(f, filter == f) { filter = f }
            }
            if (msg.isNotEmpty()) Muted(msg)
            Muted("Toucher un spot remplit la saisie (indicatif, fréquence, mode, référence).")
        }
        if (op != null && op.s("program") == "POTA") {
            Panel("Me spotter sur POTA") {
                Text("${Model.myCall()} · ${op.s("refs").split(',').first().trim()} · ${form.freq} MHz ${form.mode}", color = p.text)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Field("Commentaire", comment, { comment = it }, Modifier.weight(1f))
                    Button({
                        val khz = (form.freq.replace(',', '.').toDoubleOrNull() ?: 0.0) * 1000
                        selfMsg = "Envoi…"
                        scope.launch {
                            selfMsg = withContext(Dispatchers.IO) {
                                try {
                                    Spots.spotPota(Model.myCall(), khz, op.s("refs").split(',').first().trim(), form.mode, comment)
                                    "Spot envoyé"
                                } catch (e: Exception) {
                                    "Échec : ${e.message}"
                                }
                            }
                            Model.refreshSpots()
                        }
                    }, colors = ButtonDefaults.buttonColors(containerColor = p.amber, contentColor = p.onAmber)) { Text("Spotter") }
                }
                if (selfMsg.isNotEmpty()) Muted(selfMsg)
            }
        }
        LazyColumn(Modifier.padding(horizontal = 12.dp)) {
            items(shown) { s ->
                Row(Modifier.fillMaxWidth().clickable { form.fromSpot(s); goTrafic() }.padding(vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(s.call, color = p.call, fontWeight = FontWeight.Bold, fontFamily = FontFamily.Monospace, fontSize = 18.sp)
                        Muted("${s.source} ${s.reference} · ${s.info}".take(70))
                        if (s.comment.isNotBlank()) Muted(s.comment.take(60))
                    }
                    Column(horizontalAlignment = Alignment.End) {
                        Text(Spots.fmtKhz(s.khz) + " kHz", color = p.text, fontFamily = FontFamily.Monospace)
                        Muted("${s.mode} · ${s.time}")
                    }
                }
                HorizontalDivider(color = p.border.copy(alpha = 0.4f))
            }
        }
    }
}

// ---------------- Synchro ----------------

@Composable
fun SyncScreen() {
    val p = LocalPal.current
    val pr = Model.prefs
    val peers by Model.peers.collectAsState()
    val lanMsg by Model.lanMsg.collectAsState()
    val cloudMsg by Model.cloudMsg.collectAsState()
    val ver by Model.version.collectAsState()
    var name by remember { mutableStateOf(pr.deviceName) }
    var key by remember { mutableStateOf(pr.syncKey) }
    var lanOn by remember { mutableStateOf(pr.syncEnabled) }
    var ncOn by remember { mutableStateOf(pr.ncSync) }
    var url by remember { mutableStateOf(pr.ncUrl) }
    var user by remember { mutableStateOf(pr.ncUser) }
    var pass by remember { mutableStateOf(pr.ncPassword) }
    var folder by remember { mutableStateOf(pr.ncFolder) }
    var every by remember { mutableStateOf(pr.ncSyncMin.toString()) }
    val count = remember(ver) { Model.db.count() }
    fun store() {
        pr.deviceName = name.trim(); pr.syncKey = key; pr.syncEnabled = lanOn; pr.ncSync = ncOn; pr.ncUrl = url
        pr.ncUser = user; pr.ncPassword = pass; pr.ncFolder = folder.ifBlank { "OndeLog" }
        pr.ncSyncMin = every.toIntOrNull()?.coerceIn(1, 240) ?: 5
    }
    // chaque réglage est gardé dès qu'il change
    LaunchedEffect(name, key, lanOn, ncOn, url, user, pass, folder, every) { store() }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding()) {
        Panel("État") {
            Text("$count QSO dans le téléphone", color = p.text, fontSize = 16.sp)
            if (peers.isEmpty()) Muted("Aucun PC vu sur ce réseau Wi-Fi pour l'instant")
            for (x in peers) {
                Text("● ${x.name}", color = p.green, fontWeight = FontWeight.Bold)
                if (x.lastResult.isNotEmpty()) Muted(x.lastResult)
            }
            if (lanMsg.isNotEmpty()) Muted("Réseau local : $lanMsg")
            if (cloudMsg.isNotEmpty()) Muted(cloudMsg)
            Pr("Dernière synchro Nextcloud : ${Model.db.metaGet("cloud_last_time") ?: "jamais"}")
            Button({ store(); Model.syncNow() }, Modifier.fillMaxWidth(),
                colors = ButtonDefaults.buttonColors(containerColor = p.amber, contentColor = p.onAmber)) {
                Text("SYNCHRONISER MAINTENANT", fontWeight = FontWeight.Bold)
            }
        }
        Panel("Réseau local (Wi-Fi de la maison)") {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Switch(lanOn, { lanOn = it; store() }); Spacer(Modifier.width(8.dp))
                Text("Synchroniser avec les PC du même réseau", color = p.text)
            }
            Field("Clé de synchro (la même que sur les PC)", key, { key = it.trim() }, Modifier.fillMaxWidth(), password = true, mono = true)
            Field("Nom de ce téléphone", name, { name = it }, Modifier.fillMaxWidth())
            Muted("Sur le PC : Paramètres › Synchro › Copier la clé, puis collez-la ici. Le téléphone et les PC se trouvent tout seuls (port 47821).")
        }
        Panel("Nextcloud (quand les PC sont éteints ou loin)") {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Switch(ncOn, { ncOn = it; store() }); Spacer(Modifier.width(8.dp))
                Text("Échanger les QSO par Nextcloud", color = p.text)
            }
            Field("Adresse du serveur", url, { url = it.trim() }, Modifier.fillMaxWidth())
            Field("Utilisateur", user, { user = it.trim() }, Modifier.fillMaxWidth())
            Field("Mot de passe d'application", pass, { pass = it }, Modifier.fillMaxWidth(), password = true)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Field("Dossier distant", folder, { folder = it }, Modifier.weight(1f))
                Field("Toutes les (min)", every, { every = it }, Modifier.weight(0.7f), number = true)
            }
            Muted("Mêmes réglages que sur le PC (Paramètres › Nextcloud), et cochez sur le PC « Échanger aussi les QSO par Nextcloud ». Un serveur seulement joignable à la maison synchronise au retour ; pour le terrain il doit être joignable depuis Internet.")
        }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun Pr(t: String) = Muted(t)

// ---------------- Réglages ----------------

@Composable
fun SettingsScreen() {
    val p = LocalPal.current
    val pr = Model.prefs
    val ver by Model.version.collectAsState()
    var call by remember { mutableStateOf(pr.callsign) }
    var oper by remember { mutableStateOf(pr.operator) }
    var pwr by remember { mutableStateOf(pr.txPwr) }
    var prof by remember { mutableStateOf(pr.activeProfile) }
    var theme by remember { mutableStateOf(pr.theme) }
    var gps by remember { mutableStateOf(pr.gpsLocator) }
    var screen by remember { mutableStateOf(pr.keepScreenOn) }
    val profiles = remember(ver) { Model.db.profiles() }
    var licences by remember { mutableStateOf(false) }
    val act = androidx.activity.compose.LocalActivity.current
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding()) {
        Panel("Station") {
            Field("Mon indicatif", call, { call = it.uppercase(); pr.callsign = it }, Modifier.fillMaxWidth(), caps = true, mono = true)
            Field("Opérateur (si différent)", oper, { oper = it.uppercase(); pr.operator = it }, Modifier.fillMaxWidth(), caps = true, mono = true)
            Field("Puissance (W)", pwr, { pwr = it; pr.txPwr = it }, Modifier.fillMaxWidth(), number = true)
            Muted("Profil de station (repris du PC par la synchro)")
            Row(Modifier.fillMaxWidth().clickable { prof = ""; pr.activeProfile = ""; Model.changed() }, verticalAlignment = Alignment.CenterVertically) {
                RadioButton(prof.isEmpty(), { prof = ""; pr.activeProfile = ""; Model.changed() }); Text("Aucun", color = p.text)
            }
            for (x in profiles) {
                val n = x.s("name")
                Row(Modifier.fillMaxWidth().clickable { prof = n; pr.activeProfile = n; Model.changed() }, verticalAlignment = Alignment.CenterVertically) {
                    RadioButton(prof == n, { prof = n; pr.activeProfile = n; Model.changed() })
                    Column {
                        Text(n, color = p.text)
                        Muted("${x.s("station_callsign")} ${x.s("my_gridsquare")}".trim())
                    }
                }
            }
        }
        Panel("Terrain") {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Switch(gps, { gps = it; pr.gpsLocator = it }); Spacer(Modifier.width(8.dp))
                Text("Mon locator d'après le GPS du téléphone", color = p.text)
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Switch(screen, { screen = it; pr.keepScreenOn = it; (act as? MainActivity)?.applyScreenOn() }); Spacer(Modifier.width(8.dp))
                Text("Garder l'écran allumé", color = p.text)
            }
            Muted("Aspect")
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for ((k, l) in listOf("graphite" to "Graphite", "soleil" to "Plein soleil", "nuit" to "Nuit (rouge)")) {
                    Chip(l, theme == k) { theme = k; pr.theme = k; Model.prefsChanged() }
                }
            }
        }
        Panel("À propos") {
            Text("OndeLog Android ${BuildConfig.VERSION_NAME}", color = p.text)
            Muted("Logiciel libre GPL-3.0 · F4JCF · github.com/F4JCF/ondelog")
            OutlinedButton({ licences = true }) { Text("Licences") }
        }
        Spacer(Modifier.height(24.dp))
    }
    if (licences) LicencesDialog { licences = false }
}
