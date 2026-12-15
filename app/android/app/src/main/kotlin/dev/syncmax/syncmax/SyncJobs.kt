package dev.syncmax.syncmax

import android.content.Context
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

    private val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

    /** Every 15 minutes (WorkManager's minimum) while a network is up. */
    fun schedulePeriodic(ctx: Context) {
        val req = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES)
            .setConstraints(online)
            .build()
        WorkManager.getInstance(ctx)
            .enqueueUniquePeriodicWork(PERIODIC, ExistingPeriodicWorkPolicy.KEEP, req)
    }

    /** One job now. Expedited from Android 12; before that an expedited job
     *  needs a foreground service, which Syncmax does not use. */
    fun syncNow(ctx: Context) {
        val b = OneTimeWorkRequestBuilder<SyncWorker>().setConstraints(online)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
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
        // Rust never throws across JNI: an error comes back as "error: ...".
        val report = Native.syncOnce(home, SyncJobs.BUDGET_SECS, SyncJobs.CONNECT_SECS)
        Log.i(TAG, "sync job: $report")
        return if (report.startsWith("error:")) Result.failure() else Result.success()
    }

    companion object {
        const val TAG = "syncmax"
    }
}
