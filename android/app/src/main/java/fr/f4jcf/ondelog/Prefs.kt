package fr.f4jcf.ondelog

import android.content.Context
import android.os.Build
import java.util.UUID

/** Réglages du téléphone (équivalent de settings.json côté PC). */
class Prefs(ctx: Context) {
    private val p = ctx.getSharedPreferences("ondelog", Context.MODE_PRIVATE)

    private fun s(k: String, d: String = "") = p.getString(k, d) ?: d
    private fun set(k: String, v: String) = p.edit().putString(k, v).apply()
    private fun b(k: String, d: Boolean) = p.getBoolean(k, d)
    private fun setB(k: String, v: Boolean) = p.edit().putBoolean(k, v).apply()

    val deviceId: String
        get() = s("device_id").ifEmpty { UUID.randomUUID().toString().also { set("device_id", it) } }

    var deviceName: String
        get() = s("device_name").ifEmpty { "Téléphone ${Build.MODEL}" }
        set(v) = set("device_name", v)
    var callsign: String get() = s("callsign"); set(v) = set("callsign", v.trim().uppercase())
    var operator: String get() = s("operator"); set(v) = set("operator", v.trim().uppercase())
    var txPwr: String get() = s("tx_pwr"); set(v) = set("tx_pwr", v.trim())
    var activeProfile: String get() = s("active_profile"); set(v) = set("active_profile", v)
    var activeOp: String get() = s("active_op"); set(v) = set("active_op", v)
    var gpsLocator: Boolean get() = b("gps_locator", true); set(v) = setB("gps_locator", v)
    var keepScreenOn: Boolean get() = b("keep_screen_on", true); set(v) = setB("keep_screen_on", v)
    /** "graphite", "soleil" ou "nuit" */
    var theme: String get() = s("theme", "graphite"); set(v) = set("theme", v)
    var lastBand: String get() = s("last_band", "40m"); set(v) = set("last_band", v)
    var lastFreq: String get() = s("last_freq", "7.100"); set(v) = set("last_freq", v)
    var lastMode: String get() = s("last_mode", "SSB"); set(v) = set("last_mode", v)

    var syncEnabled: Boolean get() = b("sync_enabled", true); set(v) = setB("sync_enabled", v)
    var syncKey: String get() = s("sync_key"); set(v) = set("sync_key", v.trim())
    var syncPort: Int get() = p.getInt("sync_port", 47821); set(v) = p.edit().putInt("sync_port", v).apply()

    var ncSync: Boolean get() = b("nc_sync", false); set(v) = setB("nc_sync", v)
    var ncUrl: String get() = s("nc_url"); set(v) = set("nc_url", v.trim())
    var ncUser: String get() = s("nc_user"); set(v) = set("nc_user", v.trim())
    var ncPassword: String get() = s("nc_password"); set(v) = set("nc_password", v)
    var ncFolder: String get() = s("nc_folder", "OndeLog"); set(v) = set("nc_folder", v.trim())
    var ncSyncMin: Int get() = p.getInt("nc_sync_min", 5); set(v) = p.edit().putInt("nc_sync_min", v).apply()

    fun syncConfig() = SyncConfig(deviceId, deviceName, syncKey, syncPort, syncEnabled)
    fun ncConfig() = NcConfig(ncUrl, ncUser, ncPassword, ncFolder)
}
