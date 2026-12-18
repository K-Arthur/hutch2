package com.hutch.pushproof.push

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat

/**
 * The promoted ongoing notification for one active run.
 *
 * It carries no prompt, bot name, reply or approval detail: only a generic
 * state word, cost so far, time and an HMAC run ref in the tap intent. Android
 * 16+ may promote it as a Live Update; on older or opted-out devices it stays
 * a normal ongoing notification. Terminal states cancel it.
 */
object SurfaceNotifications {
    const val CHANNEL_ID = "hutch_runs"
    const val NOTIFICATION_ID = 0x4855
    private const val OPEN_REQUEST = 4100
    private const val LOG_TAG = "HutchPush"

    fun hasActive(snapshot: SurfaceSnapshot): Boolean =
        snapshot.runRef != null && snapshot.runStatus != null

    fun ensureChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        if (manager.getNotificationChannel(CHANNEL_ID) != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Run status",
            NotificationManager.IMPORTANCE_DEFAULT,
        ).apply {
            description = "Ongoing status for an active run"
            lockscreenVisibility = android.app.Notification.VISIBILITY_PUBLIC
        }
        manager.createNotificationChannel(channel)
    }

    fun buildNotification(context: Context, snapshot: SurfaceSnapshot): android.app.Notification? {
        val runRef = snapshot.runRef ?: return null
        val status = snapshot.runStatus ?: return null
        ensureChannel(context)
        if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) {
            Log.w(LOG_TAG, "not posting run surface: notifications are disabled")
            return null
        }
        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_hutch)
            .setContentTitle(SurfaceText.notificationTitle(snapshot))
            .setContentText(SurfaceText.notificationBody(snapshot))
            .setStyle(
                NotificationCompat.BigTextStyle()
                    .bigText(SurfaceText.notificationBody(snapshot)),
            )
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .setCategory(NotificationCompat.CATEGORY_PROGRESS)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setContentIntent(openRun(context, runRef))
        if (status == "working" || status == "needs_you") requestPromotion(builder, snapshot)
        return builder.build()
    }

    fun update(context: Context, snapshot: SurfaceSnapshot) {
        val notification = buildNotification(context, snapshot)
        if (notification == null) {
            cancel(context)
            return
        }
        try {
            NotificationManagerCompat.from(context).notify(NOTIFICATION_ID, notification)
        } catch (error: SecurityException) {
            Log.w(LOG_TAG, "cannot post run surface: ${error.message}")
        }
    }

    fun cancel(context: Context) {
        NotificationManagerCompat.from(context).cancel(NOTIFICATION_ID)
    }

    private fun requestPromotion(
        builder: NotificationCompat.Builder,
        snapshot: SurfaceSnapshot,
    ) {
        if (Build.VERSION.SDK_INT < 36) return
        builder.setRequestPromotedOngoing(true)
        builder.setShortCriticalText(if (snapshot.runStatus == "needs_you") "Needs you" else "Working")
    }

    private fun openRun(context: Context, runRef: String): PendingIntent {
        val intent = SurfaceRoutes.openIntent(context, "run", runRef)
            ?: SurfaceRoutes.fallbackIntent(context)
            ?: android.content.Intent()
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        return PendingIntent.getActivity(context, OPEN_REQUEST, intent, flags)
    }
}
