package com.hutch.pushproof.push

import android.content.Context

/**
 * Glue between the Tauri push plugin commands and the surface layer.
 *
 * Keeps the plugin class inside the project file-size limit while preserving
 * the same validated argument shapes sent by the Rust bridge.
 */
object SurfacePluginCommands {
    fun update(context: Context, args: UpdateSurfacesArgs): Boolean =
        SurfaceController.update(
            context = context,
            approvalCount = args.approvalCount ?: 0,
            approvalId = args.approvalId,
            runId = args.runId,
            runStatus = args.runStatus,
            costKnown = args.costKnown == true,
            costUsd = args.costUsd,
            spentTodayKnown = args.spentTodayKnown == true,
            spentTodayUsd = args.spentTodayUsd,
        )

    fun markStale(context: Context): Boolean = SurfaceController.markStale(context)

    fun clear(context: Context): Boolean = SurfaceController.clear(context)

    fun takePending(context: Context): Pair<String, String>? =
        SurfaceRoutes.takePending(context)

    fun resolve(context: Context, args: ResolveSurfaceArgs): String {
        val kind = args.kind.orEmpty()
        val reference = args.reference.orEmpty()
        if (kind != "run" && kind != "approval") return ""
        if (!SurfaceRefs.isReference(reference)) return ""
        return SurfaceController.resolve(
            context,
            kind,
            reference,
            args.candidates.orEmpty(),
        )
    }
}
