package com.hutch.pushproof.push

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent

/**
 * AppWidgetProvider for the content-free home widget.
 *
 * Every system update first paints the cached snapshot, then refreshes from the
 * daemon over the paired loopback transport. If that refresh fails the cached
 * snapshot is marked stale and keeps its last synced time.
 */
class SurfaceWidgetProvider : AppWidgetProvider() {
    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        SurfaceWidget.updateAll(context)
    }

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        if (intent.action == AppWidgetManager.ACTION_APPWIDGET_UPDATE) {
            val pending = goAsync()
            SurfaceRefresh.schedule(context) { pending.finish() }
        }
    }
}
