package com.hutch.pushproof.push

import android.content.Context

/**
 * The app-private content-free snapshot shared by the notification and widget.
 *
 * Every field is a count, a generic state word, a cost number, a time or an
 * HMAC-keyed reference. Prompts, replies, bot names and approval details are
 * absent by construction and never read from the daemon.
 */
data class SurfaceSnapshot(
    val approvalCount: Int = 0,
    val approvalRef: String? = null,
    val runRef: String? = null,
    val runStatus: String? = null,
    val costKnown: Boolean = false,
    val costUsd: String? = null,
    val spentTodayKnown: Boolean = false,
    val spentTodayUsd: String? = null,
    val updatedAt: Long = 0L,
    val lastSyncedAt: Long = 0L,
    val syncedOnce: Boolean = false,
    val stale: Boolean = false,
)

/** Persistence for the single content-free surface snapshot. */
object SurfaceSnapshotStore {
    private const val PREFS = "hutch_surface"
    private const val KEY = "snapshot"

    fun load(context: Context): SurfaceSnapshot {
        val raw = context.applicationContext
            .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY, null)
        if (raw.isNullOrEmpty()) return SurfaceSnapshot()
        return parse(raw)
    }

    fun save(context: Context, snapshot: SurfaceSnapshot) {
        context.applicationContext
            .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY, encode(snapshot))
            .apply()
    }

    fun clear(context: Context) {
        context.applicationContext
            .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .remove(KEY)
            .apply()
    }

    private fun encode(snapshot: SurfaceSnapshot): String = listOf(
        snapshot.approvalCount.toString(),
        snapshot.approvalRef ?: "",
        snapshot.runRef ?: "",
        snapshot.runStatus ?: "",
        if (snapshot.costKnown) "1" else "0",
        snapshot.costUsd ?: "",
        if (snapshot.spentTodayKnown) "1" else "0",
        snapshot.spentTodayUsd ?: "",
        snapshot.updatedAt.toString(),
        snapshot.lastSyncedAt.toString(),
        if (snapshot.syncedOnce) "1" else "0",
        if (snapshot.stale) "1" else "0",
    ).joinToString("\n")

    private fun parse(raw: String): SurfaceSnapshot {
        val parts = raw.split('\n')
        if (parts.size != 12) return SurfaceSnapshot()
        return SurfaceSnapshot(
            approvalCount = parts[0].toIntOrNull()?.coerceAtLeast(0) ?: 0,
            approvalRef = parts[1].takeIf { it.isNotEmpty() && SurfaceRefs.isReference(it) },
            runRef = parts[2].takeIf { it.isNotEmpty() && SurfaceRefs.isReference(it) },
            runStatus = parts[3].takeIf { it == "working" || it == "needs_you" },
            costKnown = parts[4] == "1",
            costUsd = parts[5].toDoubleOrNull()?.toString(),
            spentTodayKnown = parts[6] == "1",
            spentTodayUsd = parts[7].toDoubleOrNull()?.toString(),
            updatedAt = parts[8].toLongOrNull() ?: 0L,
            lastSyncedAt = parts[9].toLongOrNull() ?: 0L,
            syncedOnce = parts[10] == "1",
            stale = parts[11] == "1",
        )
    }
}
