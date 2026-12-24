package dev.syncmax.syncmax

import android.content.Context
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.util.Log
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import io.flutter.plugin.common.MethodCall
import java.io.File
import java.util.concurrent.TimeUnit

/**
 * Background sync on Android (M4 plan, choice 4): WorkManager jobs that
 * call Rust over JNI, with no Flutter engine and no foreground service.
 * One job syncs until every folder is idle and caught up, or 8 minutes
 * pass (WorkManager stops a job at 10).
 */
object SyncJobs {
    const val BUDGET_SECS = 8 * 60
    /** How long to wait for a peer to answer before giving up. */
    const val CONNECT_SECS = 20
    private const val PERIODIC = "syncmax-periodic"
    private const val NOW = "syncmax-now"

    fun home(ctx: Context): String = File(ctx.filesDir, "syncmax").path

    /**
     * What the job waits for, from the rules every live folder has (D29),
     * so WorkManager does not wake it for nothing. The folders' gates
     * still decide in Rust; this only saves a wake-up.
     */
    fun constraints(r: JobRules): Constraints {
        val b = Constraints.Builder()
        when {
            r.noMetered -> b.setRequiredNetworkType(NetworkType.UNMETERED)
            // WorkManager has no "not cellular" type. From Android 9 a
            // network request can ask for Wi-Fi or Ethernet; before that,
            // UNMETERED is the closest, and stricter (a metered Wi-Fi waits
            // for the app to open).
            r.noMobileData && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P -> {
                val req = NetworkRequest.Builder()
                    .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                    .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                    .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
                    .build()
                b.setRequiredNetworkRequest(req, NetworkType.UNMETERED)
            }
            r.noMobileData -> b.setRequiredNetworkType(NetworkType.UNMETERED)
            else -> b.setRequiredNetworkType(NetworkType.CONNECTED)
        }
        b.setRequiresCharging(r.onlyCharging)
        return b.build()
    }

    /** Every 15 minutes (WorkManager's minimum) while the rules allow.
     *  UPDATE keeps the schedule and swaps in new constraints when the
     *  rules change. */
    fun schedulePeriodic(ctx: Context, rules: JobRules) {
        val req = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES)
            .setConstraints(constraints(rules))
            .build()
        WorkManager.getInstance(ctx)
            .enqueueUniquePeriodicWork(PERIODIC, ExistingPeriodicWorkPolicy.UPDATE, req)
    }

    /** One job now. Expedited from Android 12; before that an expedited job
     *  needs a foreground service, which Syncmax does not use. Expedited
     *  jobs take only network constraints, so a charging rule is left to
     *  the folders' gates. */
    fun syncNow(ctx: Context, rules: JobRules) {
        val expedited = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
        val c = constraints(if (expedited) rules.copy(onlyCharging = false) else rules)
        val b = OneTimeWorkRequestBuilder<SyncWorker>().setConstraints(c)
        if (expedited) {
            b.setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
        }
        WorkManager.getInstance(ctx).enqueueUniqueWork(NOW, ExistingWorkPolicy.KEEP, b.build())
    }
}

class SyncWorker(ctx: Context, params: WorkerParameters) : Worker(ctx, params) {
    override fun doWork(): Result {
        Native.load(applicationContext)
        val home = SyncJobs.home(applicationContext)
        if (!File(home, "config.json").exists()) {
            Log.i(TAG, "sync job: this phone is not set up yet")
            return Result.success()
        }
        // The gates need the state before the run, and every change during
        // it: a rule that stops being met mid-run makes the folder wait.
        val report = Conditions.watch(applicationContext, home).use {
            // Rust never throws across JNI: an error comes back as "error: ...".
            Native.syncOnce(home, SyncJobs.BUDGET_SECS, SyncJobs.CONNECT_SECS)
        }
        Log.i(TAG, "sync job: $report")
        // Also after a failed run: a folder that stopped is news.
        val news = Native.newNotices(home) ?: emptyArray()
        for ((tag, title, text) in news.toList().chunked(3)) {
            Notices.show(applicationContext, tag, title, text)
        }
        return if (report.startsWith("error:")) Result.failure() else Result.success()
    }

    companion object {
        const val TAG = "syncmax"
    }
}

/** The rules every live folder has (Rust's `App::background_rules`). */
data class JobRules(val noMobileData: Boolean, val noMetered: Boolean, val onlyCharging: Boolean) {
    companion object {
        fun from(call: MethodCall) = JobRules(
            call.argument<Boolean>("noMobileData") ?: false,
            call.argument<Boolean>("noMetered") ?: false,
            call.argument<Boolean>("onlyCharging") ?: false,
        )
    }
}
