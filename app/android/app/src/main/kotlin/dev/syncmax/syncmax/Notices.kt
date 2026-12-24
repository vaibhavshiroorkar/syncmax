package dev.syncmax.syncmax

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log

/**
 * Android notifications (G5), from the app and from background jobs. Rust
 * decides what is news; this only shows it. One channel: the switches per
 * kind are in Syncmax's Settings, the same as on Windows.
 */
object Notices {
    private const val CHANNEL = "folders"

    fun allowed(ctx: Context): Boolean = manager(ctx).areNotificationsEnabled()

    /** One with the same tag is replaced. A tap opens Syncmax. */
    fun show(ctx: Context, tag: String, title: String, text: String) {
        if (!allowed(ctx)) {
            Log.i(SyncWorker.TAG, "a notification is not shown: Android has them off")
            return
        }
        val open = PendingIntent.getActivity(
            ctx,
            0,
            Intent(ctx, MainActivity::class.java)
                .setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val n = builder(ctx)
            .setSmallIcon(R.drawable.ic_notice)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        manager(ctx).notify(tag, 0, n)
    }

    private fun builder(ctx: Context): Notification.Builder {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
            @Suppress("DEPRECATION")
            return Notification.Builder(ctx)
        }
        // Making a channel that exists changes nothing.
        manager(ctx).createNotificationChannel(
            NotificationChannel(CHANNEL, "Folders", NotificationManager.IMPORTANCE_DEFAULT),
        )
        return Notification.Builder(ctx, CHANNEL)
    }

    private fun manager(ctx: Context): NotificationManager =
        ctx.getSystemService(NotificationManager::class.java)
}
