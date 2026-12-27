package fr.f4jcf.ondelog

import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

data class Spot(
    val source: String,
    val time: String,
    val call: String,
    val khz: Double,
    val mode: String,
    val reference: String,
    val info: String,
    val comment: String,
)

/** Spots des activations (mêmes sources que spots.rs côté PC) et auto-spot POTA. */
object Spots {
    private fun num(o: JSONObject, k: String): Double = when (val v = o.opt(k)) {
        is Number -> v.toDouble()
        is String -> v.trim().toDoubleOrNull() ?: 0.0
        else -> 0.0
    }

    private fun hhmm(ts: String) = if (ts.length >= 16) ts.substring(11, 16) else ts

    private fun modeNorm(m: String) = when (val u = m.uppercase()) {
        "USB", "LSB", "PHONE" -> "SSB"
        else -> u
    }

    private fun getArray(url: String): JSONArray {
        val r = http.newCall(Request.Builder().url(url).header("User-Agent", "OndeLog-Android").build()).execute()
        r.use {
            if (!it.isSuccessful) throw Exception("HTTP ${it.code}")
            return JSONArray(it.body?.string() ?: "[]")
        }
    }

    private fun objs(a: JSONArray) = (0 until a.length()).mapNotNull { a.optJSONObject(it) }

    fun parsePota(a: JSONArray) = objs(a).map {
        Spot("POTA", hhmm(it.optString("spotTime")), it.optString("activator").uppercase(), num(it, "frequency"),
            modeNorm(it.optString("mode")), it.optString("reference"),
            it.optString("name").ifEmpty { it.optString("parkName") }, it.optString("comments"))
    }

    fun parseSota(a: JSONArray): List<Spot> {
        val seen = HashSet<String>()
        return objs(a).filter { it.optString("type").let { t -> t.isEmpty() || t == "NORMAL" } }.mapNotNull {
            val call = it.optString("activatorCallsign").uppercase()
            if (!seen.add(call)) return@mapNotNull null
            var ref = it.optString("summitCode")
            val assoc = it.optString("associationCode")
            if (assoc.isNotEmpty() && !ref.contains('/')) ref = "$assoc/$ref"
            Spot("SOTA", hhmm(it.optString("timeStamp")), call, num(it, "frequency") * 1000.0, modeNorm(it.optString("mode")),
                ref, it.optString("summitName").ifEmpty { it.optString("summitDetails") }, it.optString("comments"))
        }
    }

    fun parseWwff(a: JSONArray) = objs(a).map {
        Spot("WWFF", hhmm(it.optString("spot_time")), it.optString("activator").uppercase(), num(it, "frequency_khz"),
            modeNorm(it.optString("mode")), it.optString("reference"), it.optString("reference_name"), it.optString("remarks"))
    }

    /** Tous les spots, le plus récent en haut ; erreurs par source dans le 2e élément */
    fun fetchAll(): Pair<List<Spot>, List<String>> {
        val out = mutableListOf<Spot>()
        val errs = mutableListOf<String>()
        val src = listOf<Triple<String, String, (JSONArray) -> List<Spot>>>(
            Triple("POTA", "https://api.pota.app/spot/activator", ::parsePota),
            Triple("WWFF", "https://spots.wwff.co/static/spots.json", ::parseWwff),
            Triple("SOTA", "https://api-db2.sota.org.uk/api/spots/-1/all/all/", ::parseSota),
        )
        for ((name, url, parse) in src) {
            try {
                out += parse(getArray(url))
            } catch (e: Exception) {
                errs += "$name : ${e.message}"
            }
        }
        return out.sortedByDescending { it.time } to errs
    }

    fun fmtKhz(k: Double): String = if (kotlin.math.abs(k - Math.round(k)) < 0.05) "%.0f".format(Locale.ROOT, k) else "%.1f".format(Locale.ROOT, k)

    /** Se signaler sur POTA (sans compte), comme autospot.rs */
    fun spotPota(activator: String, khz: Double, ref: String, mode: String, comment: String) {
        val body = JSONObject().put("activator", activator).put("spotter", activator).put("frequency", fmtKhz(khz))
            .put("reference", ref).put("mode", mode).put("source", "OndeLog").put("comments", comment)
        val r = http.newCall(
            Request.Builder().url("https://api.pota.app/spot")
                .post(body.toString().toRequestBody("application/json".toMediaType())).build()
        ).execute()
        r.use { if (!it.isSuccessful) throw Exception("POTA a répondu HTTP ${it.code}") }
    }
}
