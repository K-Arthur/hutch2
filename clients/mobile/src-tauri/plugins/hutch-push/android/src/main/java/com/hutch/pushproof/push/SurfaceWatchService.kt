package com.hutch.pushproof.push

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.content.ContextCompat

/**
 * Keeps the process alive while one active run is tracked.
 *
 * A short foreground service loop refreshes the content-free snapshot from
 * the fast run list so a terminal state clears the promoted notification and
 * widget instead of freezing as Working. It stops itself when no active run
 * remains, on a bounded watch window, or when surfaces are cleared on unpair.
 */
class SurfaceWatchService : Service() {
    @Volatile
    private var running = false
    private var worker: Thread? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val snapshot = SurfaceSnapshotStore.load(this)
        val notification = SurfaceNotifications.buildNotification(this, snapshot)
        if (!SurfaceNotifications.hasActive(snapshot) || notification == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                SurfaceNotifications.NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
            )
        } else {
            startForeground(SurfaceNotifications.NOTIFICATION_ID, notification)
        }
        active = true
        if (!running) {
            running = true
            val thread = Thread { loop() }
            worker = thread
            thread.start()
        }
        return START_NOT_STICKY
    }

    private fun loop() {
        val started = System.currentTimeMillis()
        while (running && System.currentTimeMillis() - started < MAX_WATCH_MS) {
            SurfaceRefresh.refresh(this)
            val snapshot = SurfaceSnapshotStore.load(this)
            if (!SurfaceNotifications.hasActive(snapshot)) break
            try {
                Thread.sleep(REFRESH_MS)
            } catch (error: InterruptedException) {
                Thread.currentThread().interrupt()
                break
            }
        }
        val snapshot = SurfaceSnapshotStore.load(this)
        if (SurfaceNotifications.hasActive(snapshot)) {
            SurfaceController.markStale(this)
        }
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        running = false
        worker?.interrupt()
        worker = null
        active = false
        super.onDestroy()
    }

    companion object {
        private const val REFRESH_MS = 1000L
        private const val MAX_WATCH_MS = 10 * 60 * 1000L
        @Volatile
        private var active = false

        fun ensure(context: Context) {
            if (active) return
            val snapshot = SurfaceSnapshotStore.load(context)
            if (!SurfaceNotifications.hasActive(snapshot)) return
            active = true
            try {
                ContextCompat.startForegroundService(
                    context,
                    Intent(context, SurfaceWatchService::class.java),
                )
            } catch (error: Exception) {
                active = false
                Log.w("HutchPush", "surface watch not started: ${error.javaClass.simpleName}")
            }
        }

        fun stop(context: Context) {
            active = false
            try {
                context.stopService(Intent(context, SurfaceWatchService::class.java))
            } catch (error: Exception) {
                Log.w("HutchPush", "surface watch stop failed: ${error.javaClass.simpleName}")
            }
        }
    }
}
