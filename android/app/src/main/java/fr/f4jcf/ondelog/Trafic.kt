package fr.f4jcf.ondelog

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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.util.Locale

/** Saisie en cours (gardée en changeant d'onglet ; remplie par un spot) */
class FormState {
    var call by mutableStateOf("")
    var freq by mutableStateOf(Model.prefs.lastFreq)
    var band by mutableStateOf(Model.prefs.lastBand)
    var mode by mutableStateOf(Model.prefs.lastMode)
    var rstS by mutableStateOf(Ham.defaultRst(Model.prefs.lastMode))
    var rstR by mutableStateOf(Ham.defaultRst(Model.prefs.lastMode))
    var name by mutableStateOf("")
    var qth by mutableStateOf("")
    var grid by mutableStateOf("")
    var comment by mutableStateOf("")
    var p2pProg by mutableStateOf("")
    var p2pRef by mutableStateOf("")
    var manualTime by mutableStateOf(false)
    var date by mutableStateOf("")
    var time by mutableStateOf("")

    fun chooseMode(m: String) {
        if (rstS == Ham.defaultRst(mode)) rstS = Ham.defaultRst(m)
        if (rstR == Ham.defaultRst(mode)) rstR = Ham.defaultRst(m)
        mode = m
        Model.prefs.lastMode = m
    }

    fun chooseFreq(f: String) {
        freq = f
        val b = Ham.bandFor(f.replace(',', '.').toDoubleOrNull() ?: 0.0)
        if (b.isNotEmpty()) band = b
        Model.prefs.lastFreq = f
        Model.prefs.lastBand = band
    }

    fun clear() {
        call = ""; name = ""; qth = ""; grid = ""; comment = ""; p2pProg = ""; p2pRef = ""
        rstS = Ham.defaultRst(mode); rstR = Ham.defaultRst(mode)
    }

    fun fromSpot(s: Spot) {
        clear()
        call = s.call
        chooseFreq(String.format(Locale.ROOT, "%.4f", s.khz / 1000.0).trimEnd('0').trimEnd('.'))
        if (s.mode in Ham.MODES) chooseMode(s.mode)
        p2pProg = s.source
        p2pRef = s.reference
    }
}

@Composable
fun TraficScreen(f: FormState) {
    val p = LocalPal.current
    val ver by Model.version.collectAsState()
    val loc by Model.gpsLoc.collectAsState()
    val acc by Model.gpsAcc.collectAsState()
    var utc by remember { mutableStateOf(Ham.utcNow()) }
    var opsOpen by remember { mutableStateOf(false) }
    var toast by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        while (true) { utc = Ham.utcNow(); delay(1000) }
    }
    LaunchedEffect(toast) {
        if (toast.isNotEmpty()) { delay(3000); toast = "" }
    }
    val op = remember(ver) { Model.activeOp() }
    val opQsos = remember(ver, op) { op?.let { Model.db.byOperation(it.s("uuid")) } ?: emptyList() }
    val recent = remember(ver, op) { if (op != null) opQsos.take(8) else Model.db.recent(8) }
    val callU = f.call.trim().uppercase()
    val prev = remember(ver, callU) { if (callU.length >= 3) Model.db.byCall(callU) else emptyList() }
    val ent = remember(callU) { if (callU.length >= 2) Ham.dxcc(callU) else null }
    val dupe = prev.any { it.band == f.band && it.mode == f.mode && (op == null || it.ex("APP_ONDELOG_OP") == op.s("uuid")) &&
        (op != null || it.start.take(10) == utc.take(10)) }

    fun save() {
        if (callU.isEmpty()) { toast = "Indicatif vide"; return }
        val q = Qso(call = callU, freq = f.freq.replace(',', '.').toDoubleOrNull() ?: 0.0, band = f.band, mode = f.mode,
            rstSent = f.rstS.trim(), rstRcvd = f.rstR.trim(), name = f.name.trim(), qth = f.qth.trim(),
            gridsquare = f.grid.trim(), comment = f.comment.trim())
        q.start = if (f.manualTime) {
            val d = f.date.trim().replace("-", ""); var t = f.time.trim().replace(":", "")
            while (t.length < 6) t += "0"
            if (d.length != 8 || !d.all { it.isDigit() } || !t.all { it.isDigit() }) { toast = "Date (AAAA-MM-JJ) ou heure (HH:MM) invalide"; return }
            "${d.substring(0, 4)}-${d.substring(4, 6)}-${d.substring(6, 8)} ${t.substring(0, 2)}:${t.substring(2, 4)}:${t.substring(4, 6)}"
        } else Ham.utcNow()
        Model.saveNew(q, f.p2pProg, f.p2pRef)
        toast = "$callU enregistré"
        f.clear()
        focus.requestFocus()
    }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding()) {
        // bandeau : opération, locator, heure UTC
        Panel("Opération", right = {
            Text(utc.substring(11, 19) + " UTC", color = p.amber, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold)
        }) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f).clickable { opsOpen = true }) {
                    if (op == null) {
                        Text("Aucune opération active", color = p.text, fontSize = 16.sp)
                        Muted("Toucher pour choisir ou créer une activation")
                    } else {
                        val need = Ham.needed(op.s("program"))
                        Text("${op.s("program")} ${op.s("refs")}".trim(), color = p.call, fontSize = 20.sp, fontWeight = FontWeight.Bold)
                        val n = opQsos.size
                        Text(
                            if (need > 0) "$n / $need QSO" + if (n >= need) " ✓ activation validée" else "" else "$n QSO",
                            color = if (need in 1..n) p.green else p.text, fontSize = 16.sp,
                        )
                        if (op.s("title").isNotBlank() && op.s("title") != "${op.s("program")} ${op.s("refs")}".trim()) Muted(op.s("title"))
                    }
                }
                Column(horizontalAlignment = Alignment.End) {
                    Text(Model.myCall().ifEmpty { "(indicatif ?)" }, color = p.text, fontWeight = FontWeight.Bold, fontSize = 16.sp)
                    Text(if (loc.isEmpty()) "GPS…" else loc, color = if (loc.isEmpty()) p.muted else p.green,
                        fontFamily = FontFamily.Monospace, fontSize = 16.sp)
                    if (loc.isNotEmpty()) Muted("± ${acc.toInt()} m")
                }
            }
        }

        Panel("Contact") {
            Field("Indicatif", f.call, { f.call = it.uppercase().replace(" ", "") }, Modifier.fillMaxWidth().focusRequester(focus),
                caps = true, big = true, color = p.call, ime = ImeAction.Done, onDone = { save() })
            if (toast.isNotEmpty() && callU.isEmpty()) Text(toast, color = if (toast.endsWith("enregistré")) p.green else p.red, fontWeight = FontWeight.Bold)
            if (ent != null || prev.isNotEmpty()) {
                val dist = if (ent != null && f.grid.length >= 4) Ham.distAz(loc.ifEmpty { Model.activeProfile()?.s("my_gridsquare") ?: "" }, f.grid) else null
                Row {
                    Text(ent?.name ?: "", color = p.text, modifier = Modifier.weight(1f))
                    if (dist != null) Muted("${dist.first} km · ${dist.second}°")
                }
                if (prev.isNotEmpty()) {
                    val last = prev.first()
                    Text("Déjà ${prev.size} QSO · dernier ${last.start.take(10)} ${last.band} ${last.mode}" +
                        if (last.name.isNotBlank()) " · ${last.name}" else "", color = p.muted, fontSize = 13.sp)
                }
                if (dupe) Text("DOUBLON sur ${f.band} ${f.mode}", color = p.red, fontWeight = FontWeight.Bold)
            }
            LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                items(Ham.FIELD_BANDS) { (b, mhz) ->
                    Chip(b, f.band == b) {
                        f.band = b
                        if (Ham.bandFor(f.freq.replace(',', '.').toDoubleOrNull() ?: 0.0) != b) f.chooseFreq(String.format(Locale.ROOT, "%.3f", mhz))
                        Model.prefs.lastBand = b
                    }
                }
            }
            LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                items(Ham.MODES) { m -> Chip(m, f.mode == m) { f.chooseMode(m) } }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Field("Fréquence (MHz)", f.freq, { f.chooseFreq(it) }, Modifier.weight(1.4f), number = true, mono = true)
                Field("RST env.", f.rstS, { f.rstS = it }, Modifier.weight(1f), number = true, mono = true)
                Field("RST reçu", f.rstR, { f.rstR = it }, Modifier.weight(1f), number = true, mono = true)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Field("Nom", f.name, { f.name = it }, Modifier.weight(1f))
                Field("Locator", f.grid, { f.grid = it.uppercase().trim() }, Modifier.weight(0.8f), caps = true, mono = true)
            }
            Field("QTH", f.qth, { f.qth = it }, Modifier.fillMaxWidth())
            Muted("Référence contactée (parc, sommet… pour un point à point)")
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                for (pr in listOf("POTA", "SOTA", "WWFF")) Chip(pr, f.p2pProg == pr) { f.p2pProg = if (f.p2pProg == pr) "" else pr }
            }
            if (f.p2pProg.isNotEmpty()) Field("Référence ${f.p2pProg}", f.p2pRef, { f.p2pRef = it.uppercase() }, Modifier.fillMaxWidth(), caps = true, mono = true)
            Field("Commentaire", f.comment, { f.comment = it }, Modifier.fillMaxWidth(), ime = ImeAction.Done, onDone = { save() })
            Row(verticalAlignment = Alignment.CenterVertically) {
                Switch(f.manualTime, { on ->
                    f.manualTime = on
                    if (on && f.date.isEmpty()) { f.date = utc.take(10); f.time = utc.substring(11, 16) }
                })
                Spacer(Modifier.width(8.dp))
                Text(if (f.manualTime) "Heure saisie à la main (UTC)" else "Heure UTC automatique", color = p.text)
            }
            if (f.manualTime) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Field("Date AAAA-MM-JJ", f.date, { f.date = it }, Modifier.weight(1f), number = true, mono = true)
                Field("Heure HH:MM", f.time, { f.time = it }, Modifier.weight(1f), number = true, mono = true)
            }
            Button(
                onClick = { save() }, modifier = Modifier.fillMaxWidth().height(64.dp), shape = RoundedCornerShape(8.dp),
                colors = ButtonDefaults.buttonColors(containerColor = p.amber, contentColor = p.onAmber),
            ) { Text("ENREGISTRER", fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = 2.sp) }
        }

        Panel(if (op != null) "Derniers QSO de l'opération" else "Derniers QSO") {
            if (recent.isEmpty()) Muted("Aucun QSO pour l'instant")
            for (q in recent) {
                QsoLine(q)
                HorizontalDivider(color = p.border.copy(alpha = 0.4f))
            }
        }
        Spacer(Modifier.height(16.dp))
    }

    if (opsOpen) OpsDialog { opsOpen = false }
}

@Composable
fun QsoLine(q: Qso, onClick: (() -> Unit)? = null) {
    val p = LocalPal.current
    Row(
        Modifier.fillMaxWidth().let { if (onClick != null) it.clickable { onClick() } else it }.padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(q.call, color = p.call, fontWeight = FontWeight.Bold, fontFamily = FontFamily.Monospace, fontSize = 18.sp)
            val r = Ham.theirRef(q)
            Muted(listOf(q.name, r).filter { it.isNotBlank() }.joinToString(" · ").ifEmpty { q.ex("COUNTRY") })
        }
        Column(horizontalAlignment = Alignment.End) {
            Text("${q.band} ${q.mode}", color = p.text, fontSize = 14.sp)
            Muted("${q.start.take(10)} ${q.start.drop(11).take(5)}  ${q.rstSent}/${q.rstRcvd}")
        }
    }
}

@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun OpsDialog(onClose: () -> Unit) {
    val p = LocalPal.current
    val ver by Model.version.collectAsState()
    val ops = remember(ver) { Model.db.operations() }
    var active by remember { mutableStateOf(Model.prefs.activeOp) }
    var creating by remember { mutableStateOf(false) }
    var prog by remember { mutableStateOf("POTA") }
    var refs by remember { mutableStateOf("") }
    var title by remember { mutableStateOf("") }
    var call by remember { mutableStateOf(Model.myCall()) }
    val ctx = LocalContext.current
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = p.panel,
        title = { Text(if (creating) "Nouvelle opération" else "Opération active", color = p.text) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (!creating) {
                    Row(Modifier.fillMaxWidth().clickable { active = "" }, verticalAlignment = Alignment.CenterVertically) {
                        RadioButton(active.isEmpty(), { active = "" }); Text("Aucune (trafic ordinaire)", color = p.text)
                    }
                    for (o in ops.take(30)) {
                        Row(Modifier.fillMaxWidth().clickable { active = o.s("uuid") }, verticalAlignment = Alignment.CenterVertically) {
                            RadioButton(active == o.s("uuid"), { active = o.s("uuid") })
                            Column {
                                Text("${o.s("program")} ${o.s("refs")}".trim(), color = p.call, fontWeight = FontWeight.Bold)
                                Muted("${o.s("date")} · ${o.s("station_callsign")} ${o.s("title")}".trim())
                            }
                        }
                    }
                    if (ops.isEmpty()) Muted("Aucune opération : créez-en une ici, ou celles du PC arriveront à la prochaine synchro.")
                } else {
                    androidx.compose.foundation.layout.FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        for (pr in Ham.PROGRAMS) Chip(pr, prog == pr) { prog = pr }
                    }
                    Field(if (prog == "POTA") "Référence(s), ex. FR-2477, FR-0123" else "Référence", refs, { refs = it.uppercase() },
                        Modifier.fillMaxWidth(), caps = true, mono = true)
                    Field("Indicatif utilisé (ex. F4JCF/P)", call, { call = it.uppercase() }, Modifier.fillMaxWidth(), caps = true, mono = true)
                    Field("Titre (facultatif)", title, { title = it }, Modifier.fillMaxWidth())
                }
            }
        },
        confirmButton = {
            if (!creating) {
                TextButton({ Model.prefs.activeOp = active; Model.changed(); onClose() }) { Text("Choisir") }
            } else {
                TextButton({
                    if (refs.isBlank()) return@TextButton
                    val pr = if (prog == "Autre") "" else prog
                    val u = Model.newOperation(title.ifBlank { "$pr ${refs.trim()}".trim() }, pr, refs, call)
                    Model.prefs.activeOp = u
                    Model.changed()
                    android.widget.Toast.makeText(ctx, "Opération créée", android.widget.Toast.LENGTH_SHORT).show()
                    onClose()
                }) { Text("Créer et activer") }
            }
        },
        dismissButton = {
            if (!creating) TextButton({ creating = true }) { Text("Nouvelle…") } else TextButton({ creating = false }) { Text("Retour") }
        },
    )
}
