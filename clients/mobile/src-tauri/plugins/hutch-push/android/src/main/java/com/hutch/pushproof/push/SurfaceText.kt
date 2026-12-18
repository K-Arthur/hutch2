package com.hutch.pushproof.push

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.math.abs

/**
 * Renders the content-free surface words from one snapshot.
 *
 * Output is limited to counts, generic state words, cost numbers and times.
 * A stale snapshot keeps its last known numbers and shows when it was synced.
 */
object SurfaceText {
    fun notificationTitle(snapshot: SurfaceSnapshot): String = when (snapshot.runStatus) {
        "needs_you" -> "Hutch: Needs you"
        "working" -> "Hutch: Working"
        else -> "Hutch"
    }

    fun notificationBody(snapshot: SurfaceSnapshot): String {
        val parts = mutableListOf<String>()
        if (snapshot.runStatus == "needs_you") parts.add("Waiting for your approval")
        if (snapshot.runStatus != null) {
            parts.add(if (snapshot.costKnown) "Cost so far ${costLabel(snapshot)}" else "Cost unknown")
        }
        if (snapshot.syncedOnce) {
            parts.add(if (snapshot.stale) staleness(snapshot) else "Updated ${clock(snapshot.updatedAt)}")
        }
        return parts.joinToString(" · ")
    }

    fun countLine(snapshot: SurfaceSnapshot): String = when {
        !snapshot.syncedOnce -> "Not synced yet"
        snapshot.approvalCount == 0 -> "Nothing needs you"
        snapshot.approvalCount == 1 -> "1 thing needs you"
        else -> "${snapshot.approvalCount} things need you"
    }

    fun stateLine(snapshot: SurfaceSnapshot): String = when (snapshot.runStatus) {
        "needs_you" -> "1 run needs you"
        "working" -> "1 run working"
        else -> "No run active"
    }

    fun widgetFooter(snapshot: SurfaceSnapshot): String {
        if (!snapshot.syncedOnce) return "Not synced yet"
        if (snapshot.stale) return staleness(snapshot)
        val spent = if (snapshot.spentTodayKnown) {
            " · ${formatUsd(snapshot.spentTodayUsd?.toDoubleOrNull())} spent today"
        } else {
            ""
        }
        return "Tap to review$spent"
    }

    fun staleness(snapshot: SurfaceSnapshot): String =
        "Last synced ${clock(snapshot.lastSyncedAt)} · actions wait"

    fun costLabel(snapshot: SurfaceSnapshot): String {
        if (!snapshot.costKnown) return "Cost unknown"
        return formatUsd(snapshot.costUsd?.toDoubleOrNull())
    }

    fun formatUsd(value: Double?): String {
        if (value == null || !value.isFinite()) return "Cost unknown"
        if (abs(value) < 0.01) return "$" + String.format(Locale.US, "%.4f", value)
        return "$" + String.format(Locale.US, "%.2f", value)
    }

    fun clock(millis: Long): String {
        if (millis <= 0L) return "--:--"
        return SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(millis))
    }
}
