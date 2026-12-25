package fr.f4jcf.ondelog

import org.json.JSONArray
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Synchro par Nextcloud, même format que src/cloudsync.rs de l'appli PC :
 * `<dossier>/synchro/<appareil>/TTTTTTTTTTTT-FFFFFFFFFFFF.json`, contenu signé HMAC avec la clé de synchro.
 */
object CloudSync {
    const val COMPACT_AT = 40

    data class Report(val received: Int, val sent: Int, val devices: Int)

    fun parseName(n: String): Pair<Long, Long>? {
        val b = n.removeSuffix(".json")
        if (b == n) return null
        val parts = b.split('-')
        if (parts.size != 2 || parts[0].length != 12 || parts[1].length != 12) return null
        return (parts[0].toLongOrNull() ?: return null) to (parts[1].toLongOrNull() ?: return null)
    }

    fun fileName(to: Long, from: Long) = "%012d-%012d.json".format(to, from)

    fun seal(key: String, payload: JSONObject): String {
        val p = payload.toString()
        return JSONObject().put("app", "ondelog").put("v", 1).put("group", Proto.groupId(key))
            .put("mac", Proto.mac(key, p)).put("payload", p).toString()
    }

    fun openSealed(key: String, data: ByteArray): JSONObject? = try {
        val v = JSONObject(String(data, Charsets.UTF_8))
        val p = v.getString("payload")
        if (v.optString("group") != Proto.groupId(key) || !Proto.verify(key, p, v.optString("mac"))) null else JSONObject(p)
    } catch (_: Exception) {
        null
    }

    private fun isDeviceDir(n: String) = n.length in 8..64 && n.all { it.isLetterOrDigit() && it.code < 128 || it == '-' }

    private fun metaHash(db: LogDb): String {
        fun part(t: String, k: String) = JSONArray().also { a ->
            db.let { if (t == "profiles") it.profiles(true) else if (t == "operations") it.operations(true) else it.gear(true) }
                .sortedBy { it.s(k) }.forEach { d -> a.put(JSONArray().put(d.s(k)).put(d.updatedAt)) }
        }
        val t = JSONArray().put(part("profiles", "name")).put(part("operations", "uuid")).put(part("gear", "uuid"))
        return Proto.sha8(t.toString())
    }

    private class F(val to: Long, val from: Long, val name: String)

    private fun files(d: Dav) = d.list().mapNotNull { n -> parseName(n)?.let { F(it.first, it.second, n) } }
        .distinctBy { it.name }.sortedWith(compareBy({ it.to }, { it.from }))

    fun runOnce(db: LogDb, sync: SyncConfig, nc: NcConfig): Report {
        val key = sync.key
        if (key.isEmpty()) throw Exception("clé de synchro vide")
        val root = Dav(nc, "synchro")
        root.check()
        val me = Dav(nc, "synchro/${sync.deviceId}")
        me.ensureFolder()
        var received = 0
        var devices = 0
        val pulled = HashSet<Pair<String, Long>>()
        for (dev in root.list().filter { isDeviceDir(it) && it != sync.deviceId }.distinct().sorted()) {
            val d = Dav(nc, "synchro/$dev")
            val seenKey = "cloud_seen:$dev"
            val seen = db.metaGet(seenKey)?.toLongOrNull() ?: 0L
            val fs = files(d)
            if (fs.isNotEmpty()) devices++
            val full = fs.lastOrNull { it.from == 0L && it.to > seen }
            val todo = fs.filter { it.to > seen && (full == null || it.from >= full.to || it === full) }
            var upto = seen
            for (f in todo) {
                val v = openSealed(key, d.get(f.name))
                if (v != null) {
                    val rows = parseRows(v.optJSONArray("rows"))
                    rows.forEach { pulled += it.uuid to it.updatedAt }
                    received += db.mergeMany(rows)
                    db.mergeDocs("profiles", v.optJSONArray("profiles"))
                    db.mergeDocs("operations", v.optJSONArray("operations"))
                    db.mergeDocs("gear", v.optJSONArray("gear"))
                }
                upto = maxOf(upto, f.to)
            }
            if (upto > seen) db.metaSet(seenKey, upto.toString())
        }
        val up = db.metaGet("cloud_up_seq")?.toLongOrNull() ?: 0L
        val changed = db.changedSince(up)
        val to = maxOf(db.maxSeq(), up)
        val mine = changed.filter { (it.uuid to it.updatedAt) !in pulled }
        val mh = metaHash(db)
        val metaChanged = db.metaGet("cloud_up_meta") != mh
        val existing = files(me)
        var sent = 0
        if (mine.isNotEmpty() || metaChanged || (existing.isEmpty() && to > 0)) {
            val compact = existing.size + 1 >= COMPACT_AT || existing.isEmpty()
            val rows = if (compact) db.changedSince(0) else mine
            val from = if (compact) 0L else up
            val payload = JSONObject().put("device", sync.deviceId).put("name", sync.deviceName).put("from", from)
                .put("to", to).put("rows", db.rowsJson(rows)).put("profiles", db.docsJson("profiles"))
                .put("operations", db.docsJson("operations")).put("gear", db.docsJson("gear"))
            val name = fileName(to, from)
            me.put(name, seal(key, payload).toByteArray())
            sent = rows.size
            if (compact) existing.filter { it.name != name }.forEach { me.delete(it.name) }
            db.metaSet("cloud_up_meta", mh)
        }
        db.metaSet("cloud_up_seq", to.toString())
        db.metaSet("cloud_last_time", SimpleDateFormat("dd/MM/yyyy HH:mm", Locale.FRANCE).format(Date()))
        return Report(received, sent, devices)
    }
}
