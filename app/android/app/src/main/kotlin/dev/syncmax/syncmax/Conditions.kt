package dev.syncmax.syncmax

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.BatteryManager
import android.util.Log

/**
 * What the phone is on now, for the folders' network and power rules
 * (D29): mobile data, a metered connection, battery. Rust's gates read
 * it; this side only reports, over JNI ([Native.setConditions]).
 *
 * Packed as bits, the same as Rust's `Facts::from_bits`: 1 mobile data,
 * 2 metered, 4 on battery. No network at all reads as neither: nothing
 * syncs then anyway.
 */
object Conditions {
    const val MOBILE_DATA = 1
    const val METERED = 2
    const val ON_BATTERY = 4

    fun read(ctx: Context): Int = network(ctx) or battery(ctx)

    private fun network(ctx: Context): Int {
        val cm = ctx.getSystemService(ConnectivityManager::class.java) ?: return 0
        val caps = cm.getNetworkCapabilities(cm.activeNetwork ?: return 0) ?: return 0
        var bits = 0
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) bits = bits or MOBILE_DATA
        if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)) bits = bits or METERED
        return bits
    }

    /** Plugged in to any charger counts as charging, as for WorkManager's
     *  `setRequiresCharging`. The sticky intent needs no receiver. */
    private fun battery(ctx: Context): Int {
        val status = ctx.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val plugged = status?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0
        return if (plugged == 0) ON_BATTERY else 0
    }

    /**
     * Report the state to the Rust home at `home` now and on every change
     * of the default network or the charger, until the result is closed.
     */
    fun watch(ctx: Context, home: String): AutoCloseable {
        val app = ctx.applicationContext
        var last = -1
        val report = {
            synchronized(this) {
                val now = read(app)
                if (now != last) {
                    last = now
                    Log.i(SyncWorker.TAG, "conditions: ${describe(now)}")
                    Native.setConditions(home, now)
                }
            }
        }
        report()
        val cm = app.getSystemService(ConnectivityManager::class.java)
        val net = object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(n: Network, c: NetworkCapabilities) = report()
            override fun onLost(n: Network) = report()
        }
        cm?.registerDefaultNetworkCallback(net)
        val power = object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) = report()
        }
        app.registerReceiver(
            power,
            IntentFilter().apply {
                addAction(Intent.ACTION_POWER_CONNECTED)
                addAction(Intent.ACTION_POWER_DISCONNECTED)
            },
        )
        return AutoCloseable {
            cm?.unregisterNetworkCallback(net)
            app.unregisterReceiver(power)
        }
    }

    fun describe(bits: Int): String = listOf(
        if (bits and MOBILE_DATA != 0) "mobile data" else "no mobile data",
        if (bits and METERED != 0) "metered" else "unmetered",
        if (bits and ON_BATTERY != 0) "on battery" else "charging",
    ).joinToString(", ")
}
