package com.hutch.pushproof.push

import android.content.Context

/**
 * Writes one content-free snapshot and fans it out to visible surfaces.
 *
 * Raw ids are accepted only as arguments and are converted to HMAC refs before
 * the snapshot is stored or passed to an OS surface. The HMAC key stays inside
 * S3.3 secure storage.
 */
object SurfaceController {
    fun update(
        context: Context,
        approvalCount: Int,
        approvalId: String?,
        runId: String?,
        runStatus: String?,
        costKnown: Boolean,
        costUsd: Double?,
        spentTodayKnown: Boolean,
        spentTodayUsd: Double?,
    ): Boolean {
        return try {
            val now = System.currentTimeMillis()
            val previous = SurfaceSnapshotStore.load(context)
            val approvalRef = if (approvalCount > 0 && !approvalId.isNullOrBlank()) {
                SurfaceRefs.reference(context, "approval", approvalId)
            } else {
                null
            }
            val runRef = if (!runId.isNullOrBlank() && runStatus != null) {
                SurfaceRefs.reference(context, "run", runId)
            } else {
                null
            }
            val snapshot = SurfaceSnapshot(
                approvalCount = approvalCount.coerceAtLeast(0),
                approvalRef = approvalRef,
                runRef = runRef,
                runStatus = runStatus,
                costKnown = costKnown && costUsd != null,
                costUsd = if (costKnown) costUsd?.toString() else null,
                spentTodayKnown = spentTodayKnown && spentTodayUsd != null,
                spentTodayUsd = if (spentTodayKnown) spentTodayUsd?.toString() else null,
                updatedAt = if (runRef == null && previous.runRef == null) 0L else now,
                lastSyncedAt = now,
                syncedOnce = true,
                stale = false,
            )
            apply(context, snapshot)
            if (snapshot.runRef != null && snapshot.runStatus != null) {
                SurfaceWatchService.ensure(context)
            }
            true
        } catch (error: Exception) {
            false
        }
    }

    fun markStale(context: Context): Boolean {
        return try {
            val previous = SurfaceSnapshotStore.load(context)
            if (!previous.syncedOnce) return true
            val snapshot = previous.copy(stale = true, updatedAt = System.currentTimeMillis())
            apply(context, snapshot)
        } catch (error: Exception) {
            false
        }
    }

    fun clear(context: Context): Boolean {
        return try {
            SurfaceWatchService.stop(context)
            SurfaceSnapshotStore.clear(context)
            runCatching { SurfaceRefs.clear(context) }
            SurfaceNotifications.cancel(context)
            SurfaceWidget.updateAll(context)
            true
        } catch (error: Exception) {
            false
        }
    }

    fun resolve(context: Context, kind: String, reference: String, candidates: String): String {
        if (!SurfaceRefs.isReference(reference)) return ""
        return candidates
            .split('\n')
            .asSequence()
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .firstOrNull { raw -> SurfaceRefs.matches(context, kind, reference, raw) }
            .orEmpty()
    }

    private fun apply(context: Context, snapshot: SurfaceSnapshot): Boolean {
        SurfaceSnapshotStore.save(context, snapshot)
        SurfaceNotifications.update(context, snapshot)
        SurfaceWidget.updateAll(context)
        return true
    }
}
