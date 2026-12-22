package com.hutch.pushproof.push

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat

/**
 * Builds the approval notification with lock-screen-safe actions.
 *
 * The actions are broadcast [PendingIntent]s to [ApprovalActionReceiver]; no
 * action intent targets an activity, so a secure keyguard never turns a tap
 * into an unlock. Tapping the notification body (not its actions) opens the
 * app carrying the approval id so the in-app sheet can show the same record.
 */
object ApprovalNotifications {
    const val CHANNEL_ID = "hutch_approvals"

    private const val TAG = "HutchPush"
    private const val APPROVE_REQUEST = 100
    private const val DENY_REQUEST = 200
    private const val OPEN_REQUEST = 300
    private const val RELAY_NOTIFICATION_ID = 410
    private const val GENERIC_NOTIFICATION_ID = 420

    fun ensureChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Approvals",
            NotificationManager.IMPORTANCE_HIGH,
        ).apply {
            description = "Hutch approval requests"
            lockscreenVisibility = Notification.VISIBILITY_PUBLIC
        }
        manager.createNotificationChannel(channel)
    }

    fun show(context: Context, approvalId: String, title: String, body: String) {
        ensureChannel(context)
        if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) {
            Log.w(TAG, "not posting approval: notifications are disabled")
            return
        }
        val notification = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_hutch)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openApproval(context, approvalId))
            .addAction(
                R.drawable.ic_hutch,
                "Approve",
                action(context, approvalId, ApprovalAction.APPROVE, APPROVE_REQUEST),
            )
            .addAction(
                R.drawable.ic_hutch,
                "Deny",
                action(context, approvalId, ApprovalAction.DENY, DENY_REQUEST),
            )
            .build()
        try {
            NotificationManagerCompat.from(context).notify(notificationId(approvalId), notification)
        } catch (error: SecurityException) {
            Log.w(TAG, "cannot post approval: ${error.message}")
        }
    }

    /** Content-free relay notification: counts and time only, no actions. */
    fun showRelay(context: Context, payload: RelayCrypto.Payload) {
        ensureChannel(context)
        if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return
        val title = if (payload.state == "needs_you") "Hutch: Needs you" else "Hutch: Working"
        val body = if (payload.state == "needs_you") {
            "Waiting for your approval"
        } else {
            "1 run working"
        }
        val updated = payload.issuedAt.substringAfter('T', "").take(5)
        val text = if (updated.isEmpty()) body else "$body · Updated $updated"
        val notification = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_hutch)
            .setContentTitle(title)
            .setContentText(text)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setAutoCancel(true)
            .setContentIntent(openApp(context))
            .build()
        try {
            NotificationManagerCompat.from(context).notify(RELAY_NOTIFICATION_ID, notification)
        } catch (error: SecurityException) {
            Log.w(TAG, "cannot post relay notification: ${error.message}")
        }
    }

    /** Fixed fallback when decryption fails: no content, no actions, no extras. */
    fun showGeneric(context: Context) {
        ensureChannel(context)
        if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return
        val notification = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_hutch)
            .setContentTitle("Hutch")
            .setContentText("New notification")
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(context).notify(GENERIC_NOTIFICATION_ID, notification)
        } catch (error: SecurityException) {
            Log.w(TAG, "cannot post generic notification: ${error.message}")
        }
    }

    fun cancel(context: Context, approvalId: String) {
        NotificationManagerCompat.from(context).cancel(notificationId(approvalId))
    }

    private fun action(
        context: Context,
        approvalId: String,
        decision: String,
        request: Int,
    ): PendingIntent {
        val intent = Intent(context, ApprovalActionReceiver::class.java).apply {
            action = ApprovalAction.ACTION_DECIDE
            putExtra(ApprovalAction.EXTRA_APPROVAL_ID, approvalId)
            putExtra(ApprovalAction.EXTRA_DECISION, decision)
        }
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        return PendingIntent.getBroadcast(
            context,
            request + notificationId(approvalId),
            intent,
            flags,
        )
    }

    private fun openApproval(context: Context, approvalId: String): PendingIntent {
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)
            ?: Intent()
        launch.action = ApprovalAction.ACTION_OPEN_APPROVAL
        launch.putExtra(ApprovalAction.EXTRA_APPROVAL_ID, approvalId)
        launch.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        return PendingIntent.getActivity(
            context,
            OPEN_REQUEST + notificationId(approvalId),
            launch,
            flags,
        )
    }

    private fun openApp(context: Context): PendingIntent {
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)
            ?: Intent()
        launch.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        return PendingIntent.getActivity(context, OPEN_REQUEST + 99, launch, flags)
    }

    private fun notificationId(approvalId: String): Int = approvalId.hashCode()
}
