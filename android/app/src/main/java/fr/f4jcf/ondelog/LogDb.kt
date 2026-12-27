package fr.f4jcf.ondelog

import org.json.JSONArray
import org.json.JSONObject
import java.util.TreeMap
import java.util.UUID

/** QSO : mêmes champs que `db::Qso` de l'appli PC (src/db.rs), pour la synchro. */
data class Qso(
    var uuid: String = "",
    var call: String = "",
    /** Début du QSO, UTC, « AAAA-MM-JJ HH:MM:SS » */
    var start: String = "",
    var freq: Double = 0.0,
    var band: String = "",
    var mode: String = "",
    var rstSent: String = "",
    var rstRcvd: String = "",
    var name: String = "",
    var qth: String = "",
    var gridsquare: String = "",
    var comment: String = "",
    var stationCallsign: String = "",
    var myGridsquare: String = "",
    var txPwr: String = "",
    var extra: TreeMap<String, String> = TreeMap(),
    var updatedAt: Long = 0,
    var updatedBy: String = "",
    var deleted: Boolean = false,
) {
    fun toJson(): JSONObject {
        val e = JSONObject()
        for ((k, v) in extra) e.put(k, v)
        return JSONObject()
            .put("uuid", uuid).put("call", call).put("start", start).put("freq", freq)
            .put("band", band).put("mode", mode).put("rst_sent", rstSent).put("rst_rcvd", rstRcvd)
            .put("name", name).put("qth", qth).put("gridsquare", gridsquare).put("comment", comment)
            .put("station_callsign", stationCallsign).put("my_gridsquare", myGridsquare)
            .put("tx_pwr", txPwr).put("extra", e).put("updated_at", updatedAt)
            .put("updated_by", updatedBy).put("deleted", deleted)
    }

    fun copyDeep(): Qso = copy(extra = TreeMap(extra))

    fun ex(k: String): String = extra[k] ?: ""

    companion object {
        fun fromJson(o: JSONObject): Qso {
            val ex = TreeMap<String, String>()
            o.optJSONObject("extra")?.let { e -> for (k in e.keys()) ex[k] = e.optString(k) }
            return Qso(
                uuid = o.optString("uuid"), call = o.optString("call"), start = o.optString("start"),
                freq = o.optDouble("freq", 0.0).let { if (it.isNaN()) 0.0 else it },
                band = o.optString("band"), mode = o.optString("mode"),
                rstSent = o.optString("rst_sent"), rstRcvd = o.optString("rst_rcvd"),
                name = o.optString("name"), qth = o.optString("qth"), gridsquare = o.optString("gridsquare"),
                comment = o.optString("comment"), stationCallsign = o.optString("station_callsign"),
                myGridsquare = o.optString("my_gridsquare"), txPwr = o.optString("tx_pwr"), extra = ex,
                updatedAt = o.optLong("updated_at"), updatedBy = o.optString("updated_by"),
                deleted = o.optBoolean("deleted"),
            )
        }
    }
}

/** Profil ou opération : on garde le JSON tel quel (champs du PC inconnus ici conservés). */
class Doc(val json: JSONObject) {
    fun s(k: String): String = json.optString(k)
    val updatedAt: Long get() = json.optLong("updated_at")
    val deleted: Boolean get() = json.optBoolean("deleted")
}

/** Base du carnet : même schéma SQLite que l'appli PC. */
class LogDb(val sql: Sql) {
    init {
        sql.exec(
            """CREATE TABLE IF NOT EXISTS qso (
                uuid TEXT PRIMARY KEY, call TEXT NOT NULL, start TEXT NOT NULL,
                freq REAL NOT NULL DEFAULT 0, band TEXT NOT NULL DEFAULT '', mode TEXT NOT NULL DEFAULT '',
                rst_sent TEXT NOT NULL DEFAULT '', rst_rcvd TEXT NOT NULL DEFAULT '', name TEXT NOT NULL DEFAULT '',
                qth TEXT NOT NULL DEFAULT '', gridsquare TEXT NOT NULL DEFAULT '', comment TEXT NOT NULL DEFAULT '',
                station_callsign TEXT NOT NULL DEFAULT '', my_gridsquare TEXT NOT NULL DEFAULT '',
                tx_pwr TEXT NOT NULL DEFAULT '', extra TEXT NOT NULL DEFAULT '{}', updated_at INTEGER NOT NULL,
                updated_by TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0, seq INTEGER NOT NULL DEFAULT 0)"""
        )
        sql.exec("CREATE INDEX IF NOT EXISTS qso_start ON qso(start)")
        sql.exec("CREATE INDEX IF NOT EXISTS qso_call ON qso(call)")
        sql.exec("CREATE INDEX IF NOT EXISTS qso_seq ON qso(seq)")
        sql.exec("CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT NOT NULL)")
        for (t in listOf("operations", "gear")) {
            sql.exec("CREATE TABLE IF NOT EXISTS $t (uuid TEXT PRIMARY KEY, data TEXT NOT NULL, updated_at INTEGER NOT NULL)")
        }
        sql.exec("CREATE TABLE IF NOT EXISTS profiles (name TEXT PRIMARY KEY, data TEXT NOT NULL, updated_at INTEGER NOT NULL)")
        sql.exec(
            """CREATE TABLE IF NOT EXISTS peers (device_id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '',
               last_seq INTEGER NOT NULL DEFAULT 0, last_sync INTEGER NOT NULL DEFAULT 0)"""
        )
    }

    private val cols = "uuid, call, start, freq, band, mode, rst_sent, rst_rcvd, name, qth, gridsquare, comment, " +
        "station_callsign, my_gridsquare, tx_pwr, extra, updated_at, updated_by, deleted"

    private fun row(r: Array<Any?>): Qso {
        val ex = TreeMap<String, String>()
        try {
            val e = JSONObject(r[15].asStr().ifEmpty { "{}" })
            for (k in e.keys()) ex[k] = e.optString(k)
        } catch (_: Exception) {
        }
        return Qso(
            r[0].asStr(), r[1].asStr(), r[2].asStr(), r[3].asDouble(), r[4].asStr(), r[5].asStr(), r[6].asStr(),
            r[7].asStr(), r[8].asStr(), r[9].asStr(), r[10].asStr(), r[11].asStr(), r[12].asStr(), r[13].asStr(),
            r[14].asStr(), ex, r[16].asLong(), r[17].asStr(), r[18].asLong() != 0L,
        )
    }

    fun metaGet(k: String): String? = sql.query("SELECT v FROM meta WHERE k=?", k).firstOrNull()?.get(0)?.asStr()
    fun metaSet(k: String, v: String) =
        sql.exec("INSERT INTO meta(k,v) VALUES(?,?) ON CONFLICT(k) DO UPDATE SET v=excluded.v", k, v)

    fun maxSeq(): Long = sql.query("SELECT COALESCE(MAX(seq),0) FROM qso").first()[0].asLong()

    private fun write(q: Qso, seq: Long) {
        val e = JSONObject()
        for ((k, v) in q.extra) e.put(k, v)
        sql.exec(
            "INSERT OR REPLACE INTO qso ($cols, seq) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            q.uuid, q.call, q.start, q.freq, q.band, q.mode, q.rstSent, q.rstRcvd, q.name, q.qth,
            q.gridsquare, q.comment, q.stationCallsign, q.myGridsquare, q.txPwr, e.toString(),
            q.updatedAt, q.updatedBy, if (q.deleted) 1L else 0L, seq,
        )
    }

    /** Enregistre une modification faite sur ce téléphone (création, édition ou suppression) */
    fun saveLocal(q: Qso, deviceId: String) = sql.tx {
        if (q.uuid.isEmpty()) q.uuid = UUID.randomUUID().toString()
        q.updatedAt = System.currentTimeMillis()
        q.updatedBy = deviceId
        write(q, maxSeq() + 1)
    }

    fun get(uuid: String): Qso? =
        sql.query("SELECT $cols FROM qso WHERE uuid=?", uuid).firstOrNull()?.let { row(it) }

    /** La modification la plus récente gagne (même règle que le PC). */
    private fun merge(q: Qso): Boolean {
        val cur = get(q.uuid)
        if (cur != null) {
            val c = q.updatedAt.compareTo(cur.updatedAt).let { if (it != 0) it else q.updatedBy.compareTo(cur.updatedBy) }
            if (c <= 0) return false
        }
        write(q, maxSeq() + 1)
        return true
    }

    fun mergeMany(qs: List<Qso>): Int = sql.tx { qs.count { merge(it) } }

    fun allActive(): List<Qso> = sql.query("SELECT $cols FROM qso WHERE deleted=0 ORDER BY start DESC").map { row(it) }

    fun recent(limit: Int): List<Qso> =
        sql.query("SELECT $cols FROM qso WHERE deleted=0 ORDER BY start DESC LIMIT $limit").map { row(it) }

    fun count(): Long = sql.query("SELECT COUNT(*) FROM qso WHERE deleted=0").first()[0].asLong()

    fun byCall(call: String): List<Qso> =
        sql.query("SELECT $cols FROM qso WHERE deleted=0 AND call=? ORDER BY start DESC", call).map { row(it) }

    /** QSO rattachés à une opération (champ APP_ONDELOG_OP) */
    fun byOperation(uuid: String): List<Qso> =
        sql.query("SELECT $cols FROM qso WHERE deleted=0 AND extra LIKE ? ORDER BY start DESC", "%$uuid%")
            .map { row(it) }.filter { it.ex("APP_ONDELOG_OP") == uuid }

    fun changedSince(seq: Long): List<Qso> =
        sql.query("SELECT $cols FROM qso WHERE seq>? ORDER BY seq", seq).map { row(it) }

    fun peerLastSeq(dev: String): Long =
        sql.query("SELECT last_seq FROM peers WHERE device_id=?", dev).firstOrNull()?.get(0).asLong()

    fun setPeer(dev: String, name: String, lastSeq: Long) = sql.exec(
        """INSERT INTO peers(device_id,name,last_seq,last_sync) VALUES(?,?,?,?)
           ON CONFLICT(device_id) DO UPDATE SET name=excluded.name, last_seq=excluded.last_seq, last_sync=excluded.last_sync""",
        dev, name, lastSeq, System.currentTimeMillis(),
    )

    // ---- profils, opérations, matériel : JSON du PC conservé tel quel ----

    private fun docs(table: String, includeDeleted: Boolean): List<Doc> =
        sql.query("SELECT data FROM $table").mapNotNull {
            try {
                Doc(JSONObject(it[0].asStr()))
            } catch (_: Exception) {
                null
            }
        }.filter { includeDeleted || !it.deleted }

    fun profiles(includeDeleted: Boolean = false) = docs("profiles", includeDeleted).sortedBy { it.s("name") }
    fun operations(includeDeleted: Boolean = false) =
        docs("operations", includeDeleted).sortedWith(compareByDescending<Doc> { it.s("date") }.thenByDescending { it.updatedAt })
    fun gear(includeDeleted: Boolean = false) = docs("gear", includeDeleted)

    private fun keyOf(table: String) = if (table == "profiles") "name" else "uuid"

    private fun writeDoc(table: String, d: JSONObject) =
        sql.exec("INSERT OR REPLACE INTO $table(${keyOf(table)},data,updated_at) VALUES(?,?,?)",
            d.optString(keyOf(table)), d.toString(), d.optLong("updated_at"))

    fun saveDoc(table: String, d: JSONObject) {
        if (table != "profiles" && d.optString("uuid").isEmpty()) d.put("uuid", UUID.randomUUID().toString())
        d.put("updated_at", System.currentTimeMillis())
        writeDoc(table, d)
    }

    /** Fusion des profils / opérations / matériel reçus : le plus récent gagne */
    fun mergeDocs(table: String, arr: JSONArray?): Int {
        if (arr == null) return 0
        val k = keyOf(table)
        val local = docs(table, true).associateBy { it.s(k) }
        var n = 0
        sql.tx {
            for (i in 0 until arr.length()) {
                val d = arr.optJSONObject(i) ?: continue
                val cur = local[d.optString(k)]
                if (d.optString(k).isNotEmpty() && (cur == null || d.optLong("updated_at") > cur.updatedAt)) {
                    writeDoc(table, d); n++
                }
            }
        }
        return n
    }

    fun docsJson(table: String): JSONArray = JSONArray().also { a -> docs(table, true).forEach { a.put(it.json) } }

    fun rowsJson(rows: List<Qso>): JSONArray = JSONArray().also { a -> rows.forEach { a.put(it.toJson()) } }
}

fun parseRows(a: JSONArray?): List<Qso> {
    if (a == null) return emptyList()
    return (0 until a.length()).mapNotNull { a.optJSONObject(it)?.let { o -> Qso.fromJson(o) } }
}
