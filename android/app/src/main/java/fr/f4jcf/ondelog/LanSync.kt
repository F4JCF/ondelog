package fr.f4jcf.ondelog


import org.json.JSONObject
import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean

data class SyncConfig(
    val deviceId: String,
    val deviceName: String,
    val key: String,
    val port: Int = 47821,
    val enabled: Boolean = true,
    val intervalS: Long = 60,
)

data class Peer(
    val id: String,
    var name: String,
    var addr: InetSocketAddress,
    var lastSeen: Long,
    var lastSync: Long = 0,
    var lastResult: String = "",
)

/**
 * Synchro sur le réseau local, compatible avec src/sync.rs de l'appli PC :
 * annonce UDP en diffusion, échange TCP authentifié HMAC-SHA256, dernière modification gagnante.
 */
class LanSync(
    private val db: LogDb,
    private val cfg: () -> SyncConfig,
    private val onData: () -> Unit,
    private val onStatus: (String) -> Unit,
) {
    val peers = ConcurrentHashMap<String, Peer>()
    private val running = AtomicBoolean(false)
    val syncNow = AtomicBoolean(false)
    private var server: ServerSocket? = null
    private var udp: DatagramSocket? = null
    private val threads = mutableListOf<Thread>()

    private fun now() = SimpleDateFormat("HH:mm:ss", Locale.FRANCE).format(Date())

    fun start() {
        if (!running.compareAndSet(false, true)) return
        val port = cfg().port
        threads += Thread({ serverLoop(port) }, "ondelog-tcp").apply { isDaemon = true; start() }
        threads += Thread({ discovery(port) }, "ondelog-udp").apply { isDaemon = true; start() }
        threads += Thread({ scheduler() }, "ondelog-sched").apply { isDaemon = true; start() }
    }

    fun stop() {
        running.set(false)
        try { server?.close() } catch (_: Exception) {}
        try { udp?.close() } catch (_: Exception) {}
        peers.clear()
    }

    private fun serverLoop(port: Int) {
        try {
            val s = ServerSocket()
            s.reuseAddress = true
            s.bind(InetSocketAddress(port))
            server = s
            while (running.get()) {
                val c = try { s.accept() } catch (_: Exception) { break }
                Thread {
                    try {
                        serve(c)
                    } catch (e: Exception) {
                        onStatus("Synchro refusée/échouée (${c.inetAddress.hostAddress}) : ${e.message}")
                    } finally {
                        try { c.close() } catch (_: Exception) {}
                    }
                }.apply { isDaemon = true }.start()
            }
        } catch (e: Exception) {
            onStatus("Port TCP $port indisponible : ${e.message}")
        }
    }

    private fun broadcastAddrs(): List<InetAddress> {
        val v = mutableListOf<InetAddress>(InetAddress.getByName("255.255.255.255"))
        try {
            for (ni in NetworkInterface.getNetworkInterfaces()) {
                if (!ni.isUp || ni.isLoopback) continue
                for (ia in ni.interfaceAddresses) {
                    if (ia.address is Inet4Address) ia.broadcast?.let { v += it }
                }
            }
        } catch (_: Exception) {
        }
        return v.distinct()
    }

    private fun discovery(port: Int) {
        val sock = try {
            DatagramSocket(null).apply {
                reuseAddress = true
                broadcast = true
                bind(InetSocketAddress(port))
                soTimeout = 1000
            }
        } catch (e: Exception) {
            onStatus("Port UDP $port indisponible : ${e.message}")
            return
        }
        udp = sock
        var lastAnnounce = 0L
        val buf = ByteArray(2048)
        while (running.get()) {
            val c = cfg()
            val active = c.enabled && c.key.isNotEmpty()
            if (active && System.currentTimeMillis() - lastAnnounce > 5000) {
                lastAnnounce = System.currentTimeMillis()
                val a = JSONObject().put("app", "ondelog").put("device", c.deviceId).put("name", c.deviceName)
                    .put("port", port).put("group", Proto.groupId(c.key)).toString().toByteArray()
                for (addr in broadcastAddrs()) {
                    try { sock.send(DatagramPacket(a, a.size, addr, port)) } catch (_: Exception) {}
                }
            }
            val p = DatagramPacket(buf, buf.size)
            try {
                sock.receive(p)
            } catch (_: SocketTimeoutException) {
                continue
            } catch (_: Exception) {
                if (!running.get()) break else continue
            }
            if (!active) continue
            val a = try { JSONObject(String(p.data, 0, p.length)) } catch (_: Exception) { continue }
            val dev = a.optString("device")
            if (a.optString("app") != "ondelog" || dev == c.deviceId || a.optString("group") != Proto.groupId(c.key)) continue
            val addr = InetSocketAddress(p.address, a.optInt("port", port))
            val peer = peers.getOrPut(dev) { Peer(dev, a.optString("name"), addr, System.currentTimeMillis()) }
            peer.name = a.optString("name")
            peer.addr = addr
            peer.lastSeen = System.currentTimeMillis()
        }
        sock.close()
    }

    private fun scheduler() {
        while (running.get()) {
            Thread.sleep(1000)
            val c = cfg()
            if (!c.enabled || c.key.isEmpty()) {
                peers.clear(); continue
            }
            val force = syncNow.getAndSet(false)
            peers.values.removeIf { System.currentTimeMillis() - it.lastSeen > 30_000 }
            for (p in peers.values.toList()) {
                if (!force && p.lastSync != 0L && System.currentTimeMillis() - p.lastSync < maxOf(10, c.intervalS) * 1000) continue
                val msg = try {
                    val (rx, tx) = syncWith(p.addr)
                    "Synchro avec ${p.name} à ${now()} : $rx reçu(s), $tx envoyé(s)"
                } catch (e: Exception) {
                    "Synchro avec ${p.name} échouée à ${now()} : ${e.message}"
                }
                p.lastSync = System.currentTimeMillis()
                p.lastResult = msg
                onStatus(msg)
            }
        }
    }

    private class Conn(val s: Socket) {
        val r = BufferedReader(InputStreamReader(s.getInputStream(), Charsets.UTF_8), 65536)
        val w = BufferedWriter(OutputStreamWriter(s.getOutputStream(), Charsets.UTF_8), 65536)
        init {
            s.soTimeout = 60_000
            s.tcpNoDelay = true
        }
        fun send(o: JSONObject) {
            w.write(o.toString()); w.write("\n"); w.flush()
        }
        fun recv(): JSONObject {
            val l = r.readLine() ?: throw Exception("connexion fermée")
            return JSONObject(l)
        }
    }

    private fun applyIncoming(v: JSONObject): Int {
        val n = db.mergeMany(parseRows(v.optJSONArray("rows")))
        val p = db.mergeDocs("profiles", v.optJSONArray("profiles")) +
            db.mergeDocs("operations", v.optJSONArray("operations")) + db.mergeDocs("gear", v.optJSONArray("gear"))
        if (n > 0 || p > 0) onData()
        return n
    }

    /** Côté client : on se connecte à un pair découvert. Retourne (reçus, envoyés). */
    fun syncWith(addr: InetSocketAddress): Pair<Int, Int> {
        val c = cfg()
        val key = c.key
        val s = Socket()
        s.connect(addr, 4000)
        s.use {
            val k = Conn(s)
            val n1 = Proto.nonce()
            k.send(JSONObject().put("t", "hello").put("device", c.deviceId).put("name", c.deviceName).put("nonce", n1))
            val h = k.recv()
            val sdev = h.optString("device"); val sname = h.optString("name"); val n2 = h.optString("nonce")
            if (!Proto.verify(key, "S|$n1|$n2|$sdev", h.optString("mac"))) throw Exception("clé de synchro différente sur l'autre appareil")
            k.send(JSONObject().put("t", "auth").put("mac", Proto.mac(key, "C|$n1|$n2|${c.deviceId}")))
            k.send(JSONObject().put("t", "req").put("since", db.peerLastSeq(sdev)))
            val r = k.recv()
            if (r.optString("t") != "rows") throw Exception(r.optString("error"))
            val rx = applyIncoming(r)
            db.setPeer(sdev, sname, r.optLong("max_seq"))
            val theyHave = r.optLong("since")
            val myMax = db.maxSeq()
            val received = HashSet<Pair<String, Long>>()
            r.optJSONArray("rows")?.let { a ->
                for (i in 0 until a.length()) a.optJSONObject(i)?.let { received += it.optString("uuid") to it.optLong("updated_at") }
            }
            val mine = db.changedSince(theyHave).filter { (it.uuid to it.updatedAt) !in received }
            k.send(
                JSONObject().put("t", "rows").put("rows", db.rowsJson(mine)).put("max_seq", myMax)
                    .put("profiles", db.docsJson("profiles")).put("operations", db.docsJson("operations"))
                    .put("gear", db.docsJson("gear"))
            )
            val ok = k.recv()
            if (ok.optString("t") != "ok") throw Exception("réponse inattendue")
            return rx to mine.size
        }
    }

    /** Côté serveur : un PC se connecte à nous */
    fun serve(sock: Socket) {
        val c = cfg()
        if (!c.enabled || c.key.isEmpty()) throw Exception("synchro désactivée")
        val key = c.key
        val k = Conn(sock)
        val h = k.recv()
        val cdev = h.optString("device"); val cname = h.optString("name"); val n1 = h.optString("nonce")
        val n2 = Proto.nonce()
        k.send(JSONObject().put("t", "hello").put("device", c.deviceId).put("name", c.deviceName).put("nonce", n2)
            .put("mac", Proto.mac(key, "S|$n1|$n2|${c.deviceId}")))
        val a = k.recv()
        if (!Proto.verify(key, "C|$n1|$n2|$cdev", a.optString("mac"))) throw Exception("authentification refusée")
        val req = k.recv()
        val since = req.optLong("since")
        val myMax = db.maxSeq()
        val rows = db.changedSince(since)
        k.send(JSONObject().put("t", "rows").put("rows", db.rowsJson(rows)).put("max_seq", myMax)
            .put("since", db.peerLastSeq(cdev)).put("profiles", db.docsJson("profiles"))
            .put("operations", db.docsJson("operations")).put("gear", db.docsJson("gear")))
        val r = k.recv()
        val rx = applyIncoming(r)
        db.setPeer(cdev, cname, r.optLong("max_seq"))
        k.send(JSONObject().put("t", "ok"))
        onStatus("Synchro demandée par $cname à ${now()} : $rx reçu(s), ${rows.size} envoyé(s)")
    }
}

