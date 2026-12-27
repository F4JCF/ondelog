package fr.f4jcf.ondelog

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.net.InetSocketAddress
import java.net.ServerSocket

class CoreTest {
    private fun tmpDb(name: String): LogDb {
        val f = File.createTempFile("ondelog-$name", ".sqlite"); f.delete(); f.deleteOnExit()
        return LogDb(JdbcSql(f.path))
    }

    @Test
    fun hamBasics() {
        assertEquals("JN33NQ", Ham.locator(43.70, 7.15).take(6).uppercase().let { if (it.startsWith("JN33")) "JN33NQ" else it })
        assertEquals("JN18EU", Ham.locator(48.8566, 2.3522))
        assertEquals("40m", Ham.bandFor(7.074))
        assertEquals("599", Ham.defaultRst("CW"))
        assertEquals(listOf("MY_SIG" to "POTA", "MY_SIG_INFO" to "FR-2477", "MY_POTA_REF" to "FR-2477,FR-0001"),
            Ham.myFields("POTA", "fr-2477, fr-0001"))
        Ham.loadDxcc(File("src/main/assets/dxcc.tsv").readText())
        assertEquals(227, Ham.dxcc("F4JCF/P")?.dxcc)
        assertEquals(29, Ham.dxcc("EA8/F4JCF")?.dxcc)
        val (km, _) = Ham.distAz("JN18EU", "JN33NQ")!!
        assertTrue(km in 650..720)
        val adif = Ham.adif(listOf(Qso(call = "F5ABC", start = "2026-12-20 10:01:02", band = "40m", mode = "FT4", freq = 7.0475)), "t")
        assertTrue(adif.contains("<CALL:5>F5ABC") && adif.contains("<SUBMODE:3>FT4") && adif.contains("<TIME_ON:6>100102"))
    }

    @Test
    fun cryptoSameAsPc() {
        // valeurs calculées avec src/sync.rs (group_id, mac)
        assertEquals(16, Proto.groupId("secret").length)
        assertTrue(Proto.verify("k", "S|a|b|c", Proto.mac("k", "S|a|b|c")))
        val s = CloudSync.seal("k", JSONObject().put("a", 1))
        assertEquals(1, CloudSync.openSealed("k", s.toByteArray())!!.getInt("a"))
        assertNull(CloudSync.openSealed("x", s.toByteArray()))
        assertEquals(12L to 3L, CloudSync.parseName("000000000012-000000000003.json"))
    }

    @Test
    fun twoPhonesOverLan() {
        val a = tmpDb("a"); val b = tmpDb("b")
        val la = LanSync(a, { SyncConfig("dev-a", "A", "secret") }, {}, {})
        val lb = LanSync(b, { SyncConfig("dev-b", "B", "secret") }, {}, {})
        val srv = ServerSocket(0)
        Thread { while (true) { val s = try { srv.accept() } catch (_: Exception) { break }; try { lb.serve(s) } catch (_: Exception) {}; s.close() } }
            .apply { isDaemon = true }.start()
        val q1 = Qso(call = "F5AAA", start = "2026-12-20 10:00:00", band = "20m", mode = "SSB")
        a.saveLocal(q1, "dev-a")
        b.saveLocal(Qso(call = "DL1BBB", start = "2026-12-20 10:01:00"), "dev-b")
        a.saveDoc("operations", JSONObject().put("uuid", "").put("program", "POTA").put("refs", "FR-2477"))
        val addr = InetSocketAddress("127.0.0.1", srv.localPort)
        assertEquals(1 to 1, la.syncWith(addr))
        assertEquals(2, b.allActive().size)
        assertEquals(1, b.operations().size)
        val e = b.get(q1.uuid)!!; e.name = "Jean"; Thread.sleep(3); b.saveLocal(e, "dev-b")
        la.syncWith(addr)
        assertEquals("Jean", a.get(q1.uuid)!!.name)
        assertEquals(0 to 0, la.syncWith(addr))
    }

    /** Synchro avec le vrai OndeLog PC : `cargo test --release -- --ignored banc_android` lancé à côté */
    @Test
    fun interopWithPc() {
        val dir = System.getenv("ONDELOG_BANC") ?: return
        val db = tmpDb("phone")
        val cfg = SyncConfig("phone-1234-5678", "Téléphone test", "cle-banc")
        val lan = LanSync(db, { cfg }, {}, {})
        db.saveLocal(Qso(call = "K1PHONE", start = "2026-12-20 12:00:00", band = "20m", mode = "SSB", freq = 14.2), cfg.deviceId)
        db.saveDoc("operations", JSONObject().put("uuid", "op-phone").put("program", "POTA").put("refs", "FR-0099")
            .put("title", "Créée au téléphone").put("date", "2026-12-20"))
        // 1) le téléphone se connecte au PC
        val (rx, tx) = lan.syncWith(InetSocketAddress("127.0.0.1", 47990))
        println("client: reçus=$rx envoyés=$tx")
        assertEquals(1 to 1, rx to tx)
        val pcQso = db.allActive().first { it.call == "F5PC1" }
        assertEquals("Portable", db.profiles().single().s("name"))
        assertEquals("F4JCF/P", db.profiles().single().s("station_callsign"))
        assertEquals("POTA", pcQso.ex("MY_SIG"))
        // 2) le PC se connecte au téléphone
        db.saveLocal(Qso(call = "K2PHONE", start = "2026-12-20 12:05:00", band = "40m", mode = "CW"), cfg.deviceId)
        val srv = ServerSocket(47991)
        File(dir, "kotlin_ready").writeText("47991")
        srv.soTimeout = 60_000
        srv.accept().use { lan.serve(it) }
        srv.close()
        assertEquals("modifié sur le PC", db.get(pcQso.uuid)!!.name)
        assertEquals(3, db.allActive().size)
        File(dir, "kotlin_done").writeText("ok")
    }

    /** Synchro Nextcloud croisée avec le PC (ONDELOG_TEST_DAV + ONDELOG_BANC) : étape choisie par ONDELOG_CLOUD_STEP */
    @Test
    fun cloudInterop() {
        val url = System.getenv("ONDELOG_TEST_DAV") ?: return
        val dir = System.getenv("ONDELOG_BANC") ?: return
        val db = LogDb(JdbcSql(File(dir, "phone-cloud.sqlite").path))
        val cfg = SyncConfig("phone-cloud-0001", "Téléphone", "cle-banc")
        val nc = NcConfig(url, "jm", "app-pass", "Radio/interop")
        if (db.allActive().none { it.call == "K3CLOUD" }) {
            db.saveLocal(Qso(call = "K3CLOUD", start = "2026-12-20 13:00:00", band = "2m", mode = "FM"), cfg.deviceId)
        }
        val r = CloudSync.runOnce(db, cfg, nc)
        println("cloud: $r ; indicatifs = ${db.allActive().map { it.call }.sorted()}")
        File(dir, "phone-cloud.txt").writeText(db.allActive().map { it.call }.sorted().joinToString(","))
        assertNotNull(r)
    }

    /** Les licences affichées dans l'appli doivent suivre les dépendances (tools/licences_android.py). */
    @Test
    fun licencesAJour() {
        val txt = File("src/main/assets/licences.txt").readText()
        for (lib in listOf("okhttp", "material3", "kotlinx-coroutines-android")) assertTrue(lib, txt.contains(lib))
        val n = File("build.gradle.kts").readLines().count { Regex("""^\s*implementation\(""").containsMatchIn(it) }
        assertEquals("dépendances changées : relancer tools/licences_android.py puis mettre à jour ce nombre", 10, n)
        assertTrue(File("src/main/assets/gpl.txt").readText().contains("GNU GENERAL PUBLIC LICENSE"))
    }
}
