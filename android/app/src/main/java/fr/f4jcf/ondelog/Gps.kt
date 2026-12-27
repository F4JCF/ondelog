package fr.f4jcf.ondelog

import android.annotation.SuppressLint
import android.content.Context
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Bundle
import android.os.Looper

/** Position du téléphone (GPS, ou réseau en attendant) -> locator */
class Gps(ctx: Context, private val onFix: (Location) -> Unit) : LocationListener {
    private val lm = ctx.getSystemService(Context.LOCATION_SERVICE) as LocationManager
    private var on = false

    @SuppressLint("MissingPermission")
    fun start() {
        if (on) return
        on = true
        for (p in listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER)) {
            try {
                if (lm.isProviderEnabled(p)) {
                    lm.getLastKnownLocation(p)?.let { onFix(it) }
                    lm.requestLocationUpdates(p, 15_000L, 20f, this, Looper.getMainLooper())
                }
            } catch (_: Exception) {
            }
        }
    }

    fun stop() {
        if (!on) return
        on = false
        try { lm.removeUpdates(this) } catch (_: Exception) {}
    }

    override fun onLocationChanged(l: Location) = onFix(l)
    @Deprecated("API < 29")
    override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) {}
    override fun onProviderEnabled(provider: String) {}
    override fun onProviderDisabled(provider: String) {}
}
