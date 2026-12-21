package fr.f4jcf.ondelog

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.sin
import kotlin.math.sqrt

/** Bandes, modes, locator, DXCC, références : repris de l'appli PC (bands.rs, refs.rs, dxcc.rs). */
object Ham {
    val BANDS = listOf(
        Triple("2190m", 0.1357, 0.1378), Triple("630m", 0.472, 0.479), Triple("160m", 1.8, 2.0),
        Triple("80m", 3.5, 4.0), Triple("60m", 5.06, 5.45), Triple("40m", 7.0, 7.3), Triple("30m", 10.1, 10.15),
        Triple("20m", 14.0, 14.35), Triple("17m", 18.068, 18.168), Triple("15m", 21.0, 21.45),
        Triple("12m", 24.89, 24.99), Triple("10m", 28.0, 29.7), Triple("6m", 50.0, 54.0), Triple("4m", 70.0, 71.0),
        Triple("2m", 144.0, 148.0), Triple("1.25m", 222.0, 225.0), Triple("70cm", 420.0, 450.0),
        Triple("33cm", 902.0, 928.0), Triple("23cm", 1240.0, 1300.0), Triple("13cm", 2300.0, 2450.0),
        Triple("3cm", 10000.0, 10500.0),
    )

    /** Bandes proposées en boutons sur le terrain, avec une fréquence par défaut (MHz) */
    val FIELD_BANDS = listOf(
        "160m" to 1.840, "80m" to 3.700, "60m" to 5.354, "40m" to 7.100, "30m" to 10.120, "20m" to 14.200,
        "17m" to 18.130, "15m" to 21.250, "12m" to 24.940, "10m" to 28.400, "6m" to 50.150, "2m" to 145.500,
        "70cm" to 433.500,
    )

    val MODES = listOf("SSB", "CW", "FM", "AM", "FT8", "FT4", "RTTY", "PSK", "C4FM", "DIGITALVOICE", "JS8", "SSTV")

    val PROGRAMS = listOf("POTA", "SOTA", "WWFF", "IOTA", "BOTA", "DDFM", "Autre")

    fun bandFor(mhz: Double): String = BANDS.firstOrNull { mhz >= it.second && mhz <= it.third }?.first ?: ""

    fun defaultRst(mode: String): String = when (mode) {
        "CW", "RTTY", "PSK" -> "599"
        "FT8", "FT4", "JT65", "MFSK", "JS8", "OLIVIA" -> "-10"
        else -> "59"
    }

    fun utcNow(): String = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.ROOT).apply {
        timeZone = TimeZone.getTimeZone("UTC")
    }.format(Date())

    /** Locator Maidenhead à 6 caractères */
    fun locator(lat: Double, lon: Double): String {
        var x = lon + 180.0
        var y = lat + 90.0
        val a = ('A' + floor(x / 20).toInt()); val b = ('A' + floor(y / 10).toInt())
        x %= 20.0; y %= 10.0
        val c = floor(x / 2).toInt(); val d = floor(y).toInt()
        x = (x % 2.0) * 12; y = (y % 1.0) * 24
        val e = ('a' + floor(x).toInt()); val f = ('a' + floor(y).toInt())
        return "$a$b$c$d$e$f".uppercase()
    }

    /** Centre d'un locator (4 ou 6 caractères) -> (lat, lon) */
    fun locToLatLon(loc: String): Pair<Double, Double>? {
        val l = loc.trim().uppercase()
        if (l.length < 4 || l[0] !in 'A'..'R' || l[1] !in 'A'..'R' || !l[2].isDigit() || !l[3].isDigit()) return null
        var lon = (l[0] - 'A') * 20.0 - 180 + (l[2] - '0') * 2.0
        var lat = (l[1] - 'A') * 10.0 - 90 + (l[3] - '0') * 1.0
        if (l.length >= 6 && l[4] in 'A'..'X' && l[5] in 'A'..'X') {
            lon += (l[4] - 'A') * (2.0 / 24) + 1.0 / 24
            lat += (l[5] - 'A') * (1.0 / 24) + 0.5 / 24
        } else {
            lon += 1.0; lat += 0.5
        }
        return lat to lon
    }

    /** Distance (km) et azimut (°) entre deux locators */
    fun distAz(from: String, to: String): Pair<Int, Int>? {
        val (la1, lo1) = locToLatLon(from) ?: return null
        val (la2, lo2) = locToLatLon(to) ?: return null
        val r = Math.PI / 180
        val dLat = (la2 - la1) * r; val dLon = (lo2 - lo1) * r
        val h = sin(dLat / 2).let { it * it } + cos(la1 * r) * cos(la2 * r) * sin(dLon / 2).let { it * it }
        val km = 2 * 6371.0 * atan2(sqrt(h), sqrt(1 - h))
        val y = sin(dLon) * cos(la2 * r)
        val x = cos(la1 * r) * sin(la2 * r) - sin(la1 * r) * cos(la2 * r) * cos(dLon)
        val az = ((Math.toDegrees(atan2(y, x)) + 360) % 360)
        return km.toInt() to az.toInt()
    }

    fun isLocator(s: String) = locToLatLon(s) != null && (s.length == 4 || s.length == 6 || s.length == 8)

    private fun clean(refs: String) = refs.split(',').map { it.trim().uppercase() }.filter { it.isNotEmpty() }.joinToString(",")

    /** Champs ADIF de MON activation (refs::my_fields) */
    fun myFields(program: String, refs: String): List<Pair<String, String>> {
        val r = clean(refs)
        if (program.isEmpty() || r.isEmpty()) return emptyList()
        val first = r.split(',').first()
        return when (program) {
            "POTA" -> listOf("MY_SIG" to "POTA", "MY_SIG_INFO" to first, "MY_POTA_REF" to r)
            "WWFF" -> listOf("MY_SIG" to "WWFF", "MY_SIG_INFO" to first, "MY_WWFF_REF" to first)
            "SOTA" -> listOf("MY_SOTA_REF" to first)
            "IOTA" -> listOf("MY_IOTA" to first)
            "CONTEST" -> listOf("CONTEST_ID" to first)
            else -> listOf("MY_SIG" to program, "MY_SIG_INFO" to first)
        }
    }

    val MY_KEYS = listOf("MY_SIG", "MY_SIG_INFO", "MY_POTA_REF", "MY_WWFF_REF", "MY_SOTA_REF", "MY_IOTA", "CONTEST_ID")
    val THEIR_KEYS = listOf("SIG", "SIG_INFO", "POTA_REF", "WWFF_REF", "SOTA_REF", "IOTA")

    /** Champs ADIF de la référence CONTACTÉE (refs::their_fields) */
    fun theirFields(program: String, refs: String): List<Pair<String, String>> {
        val r = clean(refs)
        if (program.isEmpty() || r.isEmpty()) return emptyList()
        val first = r.split(',').first()
        return when (program) {
            "POTA" -> listOf("SIG" to "POTA", "SIG_INFO" to first, "POTA_REF" to r)
            "WWFF" -> listOf("SIG" to "WWFF", "SIG_INFO" to first, "WWFF_REF" to first)
            "SOTA" -> listOf("SOTA_REF" to first)
            "IOTA" -> listOf("IOTA" to first)
            else -> listOf("SIG" to program, "SIG_INFO" to first)
        }
    }

    fun theirRef(q: Qso): String {
        fun g(k: String) = q.ex(k).takeIf { it.isNotBlank() }
        return g("POTA_REF")?.let { "POTA $it" } ?: g("WWFF_REF")?.let { "WWFF $it" } ?: g("SOTA_REF")?.let { "SOTA $it" }
            ?: (g("SIG")?.let { s -> g("SIG_INFO")?.let { "$s $it" } }) ?: g("IOTA")?.let { "IOTA $it" } ?: ""
    }

    /** QSO nécessaires pour valider une activation */
    fun needed(program: String): Int = when (program) {
        "POTA" -> 10; "WWFF" -> 44; "SOTA" -> 4; else -> 0
    }

    // ---- DXCC (assets/dxcc.tsv, même fichier que le PC) ----

    class Entity(val dxcc: Int, val name: String, val cont: String, val cq: String)

    private var entities: List<Entity> = emptyList()
    private var prefixes: Map<String, Int> = emptyMap()
    private var maxLen = 0

    fun loadDxcc(tsv: String) {
        val es = mutableListOf<Entity>()
        val ps = HashMap<String, Int>()
        for (line in tsv.lineSequence()) {
            val f = line.split('\t')
            if (f.size < 7) continue
            val idx = es.size
            es += Entity(f[0].toIntOrNull() ?: 0, f[1], f[4], f[5])
            for (p in f[6].split(',').filter { it.isNotEmpty() }) {
                maxLen = maxOf(maxLen, p.length)
                ps.putIfAbsent(p, idx)
            }
        }
        entities = es; prefixes = ps
    }

    private fun baseCall(call: String): String? {
        val parts = call.trim().uppercase().split('/').filter { it.isNotEmpty() }
        fun ignore(p: String) = p in setOf("P", "M", "A", "B", "QRP", "LH", "J", "R") || (p.length == 1 && p[0].isDigit())
        return when {
            parts.isEmpty() -> null
            parts.size == 1 -> parts[0]
            parts.last() == "MM" || parts.last() == "AM" -> null
            else -> {
                val (a, b) = parts[0] to parts[1]
                when {
                    ignore(b) -> a
                    ignore(a) -> b
                    a.length <= b.length -> a
                    else -> b
                }
            }
        }
    }

    fun dxcc(call: String): Entity? {
        val base = baseCall(call) ?: return null
        for (l in minOf(base.length, maxLen) downTo 1) {
            prefixes[base.substring(0, l)]?.let { return entities[it] }
        }
        return null
    }

    // ---- ADIF ----

    private fun field(sb: StringBuilder, name: String, v: String) {
        if (v.isNotEmpty()) sb.append("<").append(name).append(":").append(v.toByteArray().size).append(">").append(v).append(" ")
    }

    fun adif(qsos: List<Qso>, version: String): String {
        val sb = StringBuilder("Export OndeLog Android\n")
        field(sb, "ADIF_VER", "3.1.4"); field(sb, "PROGRAMID", "OndeLog"); field(sb, "PROGRAMVERSION", version)
        sb.append("<EOH>\n\n")
        for (q in qsos) {
            val d = q.start.replace("-", "").replace(":", "")
            val date = d.substringBefore(' '); val time = d.substringAfter(' ', "000000")
            field(sb, "CALL", q.call); field(sb, "QSO_DATE", date); field(sb, "TIME_ON", time)
            if (q.freq > 0) field(sb, "FREQ", "%.6f".format(Locale.ROOT, q.freq))
            field(sb, "BAND", q.band)
            when {
                q.mode == "FT4" || q.mode == "JS8" -> { field(sb, "MODE", "MFSK"); field(sb, "SUBMODE", q.mode) }
                q.mode == "C4FM" -> { field(sb, "MODE", "DIGITALVOICE"); field(sb, "SUBMODE", "C4FM") }
                q.mode.startsWith("VARA") -> { field(sb, "MODE", "DYNAMIC"); field(sb, "SUBMODE", q.mode) }
                else -> field(sb, "MODE", q.mode)
            }
            field(sb, "RST_SENT", q.rstSent); field(sb, "RST_RCVD", q.rstRcvd); field(sb, "NAME", q.name)
            field(sb, "QTH", q.qth); field(sb, "GRIDSQUARE", q.gridsquare); field(sb, "COMMENT", q.comment)
            field(sb, "STATION_CALLSIGN", q.stationCallsign); field(sb, "MY_GRIDSQUARE", q.myGridsquare)
            field(sb, "TX_PWR", q.txPwr)
            for ((k, v) in q.extra) field(sb, k, v)
            field(sb, "APP_ONDELOG_UUID", q.uuid)
            sb.append("<EOR>\n")
        }
        return sb.toString()
    }
}
