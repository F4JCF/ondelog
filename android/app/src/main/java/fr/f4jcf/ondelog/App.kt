package fr.f4jcf.ondelog

import android.app.Application
import android.content.Context
import android.location.Location
import android.net.wifi.WifiManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class OndeLogApp : Application() {
    override fun onCreate() {
        super.onCreate()
        Model.init(this)
    }
}

/** Ce que l'écran a besoin de savoir, mis à jour par la synchro, le GPS, les spots… */
object Model {
    lateinit var prefs: Prefs
    lateinit var db: LogDb
    lateinit var lan: LanSync
    private lateinit var appCtx: Context
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** Incrémenté à chaque changement du carnet (saisie ou synchro) : l'écran relit */
    val version = MutableStateFlow(0L)
    val lanMsg = MutableStateFlow("")
    val cloudMsg = MutableStateFlow("")
    val peers = MutableStateFlow<List<Peer>>(emptyList())
    val gpsLoc = MutableStateFlow("")
    val gpsAcc = MutableStateFlow(0f)
    val spots = MutableStateFlow<List<Spot>>(emptyList())
    val spotsMsg = MutableStateFlow("")
    val prefsVersion = MutableStateFlow(0L)

    private var multicast: WifiManager.MulticastLock? = null
    private var cloudJob: Job? = null
    private var gps: Gps? = null
    @Volatile private var cloudNow = false
    @Volatile private var lastLocalChange = 0L

    fun init(ctx: Context) {
        appCtx = ctx.applicationContext
        prefs = Prefs(appCtx)
        db = LogDb(AndroidSql(appCtx, "log.sqlite"))
        Ham.loadDxcc(appCtx.assets.open("dxcc.tsv").bufferedReader().readText())
        lan = LanSync(db, { prefs.syncConfig() }, { changed() }, { lanMsg.value = it })
    }

    fun changed() {
        version.value = version.value + 1
    }

    fun prefsChanged() {
        prefsVersion.value = prefsVersion.value + 1
    }

    /** Appelé quand l'appli passe au premier plan */
    fun resume() {
        if (multicast == null) {
            val wm = appCtx.getSystemService(Context.WIFI_SERVICE) as WifiManager
            multicast = wm.createMulticastLock("ondelog-sync").apply { setReferenceCounted(false) }
        }
        multicast?.acquire()
        lan.start()
        lan.syncNow.set(true)
        startCloud()
        scope.launch {
            while (isActive) {
                peers.value = lan.peers.values.sortedBy { it.name }
                delay(2000)
            }
        }
    }

    fun pause() {
        // la synchro continue tant que le processus vit ; on libère juste le verrou multicast
        multicast?.release()
    }

    fun startGps() {
        if (gps == null) gps = Gps(appCtx) { l: Location ->
            gpsLoc.value = Ham.locator(l.latitude, l.longitude)
            gpsAcc.value = l.accuracy
        }
        gps?.start()
    }

    fun stopGps() = gps?.stop()

    private fun stamp() = SimpleDateFormat("HH:mm", Locale.FRANCE).format(Date())

    private fun startCloud() {
        if (cloudJob?.isActive == true) return
        cloudJob = scope.launch {
            var last = 0L
            var lastSeq = -1L
            while (isActive) {
                delay(3000)
                val p = prefs
                if (!p.ncSync || p.ncUrl.isBlank() || p.syncKey.isEmpty()) continue
                val now = System.currentTimeMillis()
                val seq = db.maxSeq()
                val due = cloudNow || last == 0L || now - last > p.ncSyncMin.coerceAtLeast(1) * 60_000L ||
                    (seq != lastSeq && now - last > 20_000 && now - lastLocalChange > 5_000)
                if (!due) continue
                cloudNow = false
                last = now
                cloudMsg.value = "Synchro Nextcloud en cours…"
                cloudMsg.value = try {
                    val r = CloudSync.runOnce(db, p.syncConfig(), p.ncConfig())
                    if (r.received > 0) changed()
                    "Synchro Nextcloud à ${stamp()} : ${r.received} reçu(s), ${r.sent} envoyé(s), ${r.devices} autre(s) appareil(s)"
                } catch (e: Exception) {
                    "Synchro Nextcloud échouée à ${stamp()} : ${e.message}"
                }
                lastSeq = db.maxSeq()
            }
        }
    }

    fun syncNow() {
        lan.syncNow.set(true)
        cloudNow = true
    }

    // ---- profils et opérations ----

    fun activeProfile(): Doc? = db.profiles().firstOrNull { it.s("name") == prefs.activeProfile }
    fun activeOp(): Doc? = prefs.activeOp.takeIf { it.isNotEmpty() }?.let { u -> db.operations().firstOrNull { it.s("uuid") == u } }

    /** Indicatif utilisé pour les QSO : opération > profil > réglage du téléphone */
    fun myCall(): String = activeOp()?.s("station_callsign")?.takeIf { it.isNotBlank() }
        ?: activeProfile()?.s("station_callsign")?.takeIf { it.isNotBlank() } ?: prefs.callsign

    fun newOperation(title: String, program: String, refs: String, call: String): String {
        val o = JSONObject().put("uuid", "").put("title", title).put("program", program)
            .put("refs", refs.trim().uppercase()).put("station_callsign", call.trim().uppercase())
            .put("operator", prefs.operator).put("my_gridsquare", "").put("tx_pwr", prefs.txPwr)
            .put("date", Ham.utcNow().substring(0, 10)).put("notes", "Créée sur ${prefs.deviceName}").put("deleted", false)
        db.saveDoc("operations", o)
        changed()
        return o.getString("uuid")
    }

    fun deleteOperation(uuid: String) {
        db.operations().firstOrNull { it.s("uuid") == uuid }?.let {
            it.json.put("deleted", true)
            db.saveDoc("operations", it.json)
        }
        if (prefs.activeOp == uuid) prefs.activeOp = ""
        changed()
    }

    /**
     * Complète et enregistre un QSO saisi, comme save_form côté PC :
     * profil, opération, locator GPS, DXCC, référence contactée.
     */
    fun saveNew(q: Qso, p2pProg: String, p2pRef: String) {
        q.call = q.call.trim().uppercase()
        if (q.band.isEmpty()) q.band = Ham.bandFor(q.freq)
        q.gridsquare = q.gridsquare.trim().uppercase()
        activeProfile()?.let { p ->
            q.stationCallsign = p.s("station_callsign").uppercase()
            q.myGridsquare = p.s("my_gridsquare").uppercase()
            if (q.txPwr.isEmpty()) q.txPwr = p.s("tx_pwr")
            fun set(k: String, v: String) = if (v.isEmpty()) q.extra.remove(k) else q.extra.put(k, v)
            set("OPERATOR", p.s("operator").uppercase()); set("MY_CITY", p.s("my_city"))
            set("MY_COUNTRY", p.s("my_country")); set("MY_DXCC", p.s("my_dxcc"))
            set("MY_SOTA_REF", p.s("my_sota_ref").uppercase()); set("MY_POTA_REF", p.s("my_pota_ref").uppercase())
            set("MY_RIG", p.s("my_rig")); set("MY_ANTENNA", p.s("my_antenna")); set("APP_ONDELOG_PROFILE", p.s("name"))
        }
        if (q.stationCallsign.isEmpty()) q.stationCallsign = prefs.callsign
        if (q.txPwr.isEmpty()) q.txPwr = prefs.txPwr
        if (prefs.operator.isNotEmpty() && q.ex("OPERATOR").isEmpty()) q.extra["OPERATOR"] = prefs.operator
        activeOp()?.let { o ->
            if (o.s("station_callsign").isNotBlank()) q.stationCallsign = o.s("station_callsign").uppercase()
            if (o.s("my_gridsquare").isNotBlank()) q.myGridsquare = o.s("my_gridsquare").uppercase()
            if (o.s("operator").isNotBlank()) q.extra["OPERATOR"] = o.s("operator").uppercase()
            Ham.MY_KEYS.forEach { q.extra.remove(it) }
            Ham.myFields(o.s("program"), o.s("refs")).forEach { (k, v) -> q.extra[k] = v }
            q.extra["APP_ONDELOG_OP"] = o.s("uuid")
            if (q.txPwr.isEmpty()) q.txPwr = o.s("tx_pwr")
        }
        if (prefs.gpsLocator && gpsLoc.value.isNotEmpty()) q.myGridsquare = gpsLoc.value
        Ham.THEIR_KEYS.forEach { q.extra.remove(it) }
        Ham.theirFields(p2pProg, p2pRef).forEach { (k, v) -> q.extra[k] = v }
        Ham.dxcc(q.call)?.let { e ->
            q.extra.putIfAbsent("DXCC", e.dxcc.toString())
            q.extra.putIfAbsent("COUNTRY", e.name)
            q.extra.putIfAbsent("CONT", e.cont)
            if (e.cq.isNotEmpty()) q.extra.putIfAbsent("CQZ", e.cq)
        }
        q.extra["APP_ONDELOG_DEVICE"] = prefs.deviceName
        db.saveLocal(q, prefs.deviceId)
        lastLocalChange = System.currentTimeMillis()
        lan.syncNow.set(true)
        changed()
    }

    fun saveEdit(q: Qso) {
        db.saveLocal(q, prefs.deviceId)
        lastLocalChange = System.currentTimeMillis()
        lan.syncNow.set(true)
        changed()
    }

    fun refreshSpots() {
        scope.launch {
            spotsMsg.value = "Chargement des spots…"
            val (s, errs) = try { Spots.fetchAll() } catch (e: Exception) { emptyList<Spot>() to listOf(e.message ?: "erreur") }
            spots.value = s
            spotsMsg.value = if (errs.isEmpty()) "${s.size} spots à ${stamp()}" else "${s.size} spots à ${stamp()} (${errs.joinToString(" ; ")})"
        }
    }
}
