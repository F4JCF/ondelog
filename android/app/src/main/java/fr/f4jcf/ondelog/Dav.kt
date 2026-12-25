package fr.f4jcf.ondelog

import okhttp3.Credentials
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.net.URLEncoder
import java.util.concurrent.TimeUnit

data class NcConfig(val url: String, val user: String, val password: String, val folder: String)

val http: OkHttpClient by lazy {
    OkHttpClient.Builder().connectTimeout(8, TimeUnit.SECONDS).readTimeout(120, TimeUnit.SECONDS)
        .writeTimeout(120, TimeUnit.SECONDS).build()
}

private fun enc(s: String): String = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

/** WebDAV de Nextcloud, comme src/backup.rs (Dav) côté PC. */
class Dav(nc: NcConfig, sub: String = "") {
    private val auth = Credentials.basic(nc.user.trim(), nc.password, Charsets.UTF_8)
    private val userRoot = nc.url.trim().trimEnd('/') + "/remote.php/dav/files/" + enc(nc.user.trim()) + "/"
    private val folder = "${nc.folder.trim()}/$sub".trim('/').split('/').filter { it.isNotEmpty() }.joinToString("/") { enc(it) }
    private val folderUrl = if (folder.isEmpty()) userRoot else "$userRoot$folder/"

    private fun call(method: String, url: String, body: ByteArray? = null, depth: String? = null): Pair<Int, ByteArray> {
        val b = Request.Builder().url(url).header("Authorization", auth)
        if (depth != null) b.header("Depth", depth)
        b.method(method, body?.toRequestBody() ?: if (method == "PUT" || method == "PROPFIND" || method == "MKCOL") ByteArray(0).toRequestBody() else null)
        http.newCall(b.build()).execute().use { r -> return r.code to (r.body?.bytes() ?: ByteArray(0)) }
    }

    fun check() {
        val (c, _) = try { call("PROPFIND", userRoot, depth = "0") } catch (e: Exception) {
            throw Exception("serveur injoignable (${e.message})")
        }
        when {
            c == 401 -> throw Exception("identifiants Nextcloud refusés")
            c >= 300 -> throw Exception("réponse HTTP $c")
        }
    }

    fun ensureFolder() {
        var url = userRoot
        for (p in folder.split('/').filter { it.isNotEmpty() }) {
            url += "$p/"
            val (c, _) = call("MKCOL", url)
            if (c >= 300 && c != 405) throw Exception("création du dossier : HTTP $c")
        }
    }

    fun put(name: String, data: ByteArray) {
        val (c, _) = call("PUT", folderUrl + enc(name), data)
        if (c >= 300) throw Exception("envoi $name : HTTP $c")
    }

    fun get(name: String): ByteArray {
        val (c, b) = call("GET", folderUrl + enc(name))
        if (c >= 300) throw Exception("lecture $name : HTTP $c")
        return b
    }

    fun delete(name: String) {
        try { call("DELETE", folderUrl + enc(name)) } catch (_: Exception) {}
    }

    /** Noms des éléments du dossier (le dossier lui-même compris, comme côté PC) */
    fun list(): List<String> {
        val (c, b) = try { call("PROPFIND", folderUrl, depth = "1") } catch (_: Exception) { return emptyList() }
        if (c >= 300) return emptyList()
        val body = String(b, Charsets.UTF_8)
        val out = mutableListOf<String>()
        for (piece in body.split('<')) {
            val i = piece.indexOf('>')
            if (i < 0) continue
            val tag = piece.substring(0, i)
            if (tag.startsWith("/") || !(tag == "href" || tag.endsWith(":href"))) continue
            val name = piece.substring(i + 1).trim().trimEnd('/').substringAfterLast('/')
            out += java.net.URLDecoder.decode(name, "UTF-8")
        }
        return out
    }
}
