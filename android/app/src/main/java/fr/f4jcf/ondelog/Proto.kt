package fr.f4jcf.ondelog

import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** Briques cryptographiques identiques à src/sync.rs de l'appli PC. */
object Proto {
    fun hex(b: ByteArray): String = b.joinToString("") { "%02x".format(it) }

    fun unhex(s: String): ByteArray? {
        if (s.length % 2 != 0) return null
        return try {
            ByteArray(s.length / 2) { s.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
        } catch (_: NumberFormatException) {
            null
        }
    }

    fun groupId(key: String): String =
        hex(MessageDigest.getInstance("SHA-256").digest("ondelog-group:$key".toByteArray()).copyOf(8))

    fun mac(key: String, data: String): String {
        val m = Mac.getInstance("HmacSHA256")
        m.init(SecretKeySpec(key.toByteArray(), "HmacSHA256"))
        return hex(m.doFinal(data.toByteArray()))
    }

    fun verify(key: String, data: String, given: String): Boolean {
        val g = unhex(given) ?: return false
        val m = Mac.getInstance("HmacSHA256")
        m.init(SecretKeySpec(key.toByteArray(), "HmacSHA256"))
        return MessageDigest.isEqual(m.doFinal(data.toByteArray()), g)
    }

    fun nonce(): String = ByteArray(16).also { SecureRandom().nextBytes(it) }.let { hex(it) }

    fun sha8(s: String): String = hex(MessageDigest.getInstance("SHA-256").digest(s.toByteArray()).copyOf(8))
}
