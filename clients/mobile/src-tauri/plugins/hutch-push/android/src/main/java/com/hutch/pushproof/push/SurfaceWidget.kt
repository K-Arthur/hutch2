package com.hutch.pushproof.push

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.widget.RemoteViews

/**
 * Renders the home-screen widget from the content-free snapshot.
 *
 * The count and run rows are separate tap targets carrying only HMAC refs: the
 * older pending approval opens the S3.5 sheet and the active run opens the S3.4
 * job chat. Staleness is always visible in the footer.
 */
object SurfaceWidget {
    private const val ROOT_REQUEST = 4200
    private const val COUNT_REQUEST = 4201
    private const val STATE_REQUEST = 4202
    private const val FOOTER_REQUEST = 4203

    fun updateAll(context: Context) {
        val manager = AppWidgetManager.getInstance(context) ?: return
        val ids = manager.getAppWidgetIds(ComponentName(context, SurfaceWidgetProvider::class.java))
        if (ids == null || ids.isEmpty()) return
        val snapshot = SurfaceSnapshotStore.load(context)
        for (id in ids) update(context, manager, id, snapshot)
    }

    private fun update(
        context: Context,
        manager: AppWidgetManager,
        widgetId: Int,
        snapshot: SurfaceSnapshot,
    ) {
        val views = RemoteViews(context.packageName, R.layout.hutch_widget)
        views.setTextViewText(R.id.widget_count, SurfaceText.countLine(snapshot))
        views.setTextViewText(R.id.widget_state, SurfaceText.stateLine(snapshot))
        views.setTextViewText(R.id.widget_footer, SurfaceText.widgetFooter(snapshot))
        views.setOnClickPendingIntent(
            R.id.widget_root,
            fallback(context, ROOT_REQUEST),
        )
        views.setOnClickPendingIntent(
            R.id.widget_count,
            approvalOrFallback(context, snapshot, COUNT_REQUEST),
        )
        views.setOnClickPendingIntent(
            R.id.widget_state,
            runOrFallback(context, snapshot, STATE_REQUEST),
        )
        views.setOnClickPendingIntent(
            R.id.widget_footer,
            footerTarget(context, snapshot, FOOTER_REQUEST),
        )
        manager.updateAppWidget(widgetId, views)
    }

    private fun approvalOrFallback(
        context: Context,
        snapshot: SurfaceSnapshot,
        requestCode: Int,
    ): PendingIntent {
        val ref = snapshot.approvalRef
        if (ref != null && SurfaceRefs.kindForPrefix(ref) == "approval") {
            return target(context, "approval", ref, requestCode)
        }
        return fallback(context, requestCode)
    }

    private fun runOrFallback(
        context: Context,
        snapshot: SurfaceSnapshot,
        requestCode: Int,
    ): PendingIntent {
        val ref = snapshot.runRef
        if (ref != null && SurfaceRefs.kindForPrefix(ref) == "run") {
            return target(context, "run", ref, requestCode)
        }
        return fallback(context, requestCode)
    }

    private fun footerTarget(
        context: Context,
        snapshot: SurfaceSnapshot,
        requestCode: Int,
    ): PendingIntent {
        val approval = snapshot.approvalRef
        if (approval != null && SurfaceRefs.kindForPrefix(approval) == "approval") {
            return target(context, "approval", approval, requestCode)
        }
        val run = snapshot.runRef
        if (run != null && SurfaceRefs.kindForPrefix(run) == "run") {
            return target(context, "run", run, requestCode)
        }
        return fallback(context, requestCode)
    }

    private fun target(
        context: Context,
        kind: String,
        ref: String,
        requestCode: Int,
    ): PendingIntent {
        val intent = SurfaceRoutes.openIntent(context, kind, ref)
            ?: SurfaceRoutes.fallbackIntent(context)
            ?: return fallback(context, requestCode)
        return PendingIntent.getActivity(context, requestCode, intent, pendingFlags())
    }

    private fun fallback(context: Context, requestCode: Int): PendingIntent {
        val intent = SurfaceRoutes.fallbackIntent(context) ?: android.content.Intent()
        return PendingIntent.getActivity(context, requestCode, intent, pendingFlags())
    }

    private fun pendingFlags(): Int = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
}
