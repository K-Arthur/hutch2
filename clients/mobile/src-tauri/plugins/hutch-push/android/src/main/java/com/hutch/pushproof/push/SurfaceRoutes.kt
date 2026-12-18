package com.hutch.pushproof.push

import android.content.Context
import android.content.Intent

/**
 * Pending surface tap routing and launch intents carrying only HMAC refs.
 *
 * Neither the notification nor the widget puts a raw run or approval id into an
 * intent extra. The shell resolves the opaque ref after opening the app.
 */
object SurfaceRoutes {
    const val ACTION_OPEN_SURFACE = "com.hutch.pushproof.push.OPEN_SURFACE"
    const val EXTRA_KIND = "hutch_surface_kind"
    const val EXTRA_REF = "hutch_surface_ref"

    private const val PREFS = "hutch_surface_routes"
    private const val PENDING_KIND = "pending_kind"
    private const val PENDING_REF = "pending_ref"

    fun capture(context: Context, intent: Intent?) {
        if (intent == null) return
        val kind = intent.getStringExtra(EXTRA_KIND).orEmpty()
        val ref = intent.getStringExtra(EXTRA_REF).orEmpty()
        if ((kind != "run" && kind != "approval") || !SurfaceRefs.isReference(ref)) return
        if (SurfaceRefs.kindForPrefix(ref) != kind) return
        context.applicationContext
            .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(PENDING_KIND, kind)
            .putString(PENDING_REF, ref)
            .apply()
    }

    fun takePending(context: Context): Pair<String, String>? {
        val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val kind = prefs.getString(PENDING_KIND, null)
        val ref = prefs.getString(PENDING_REF, null)
        if (kind != null || ref != null) {
            prefs.edit().remove(PENDING_KIND).remove(PENDING_REF).apply()
        }
        if ((kind != "run" && kind != "approval") || ref == null) return null
        if (!SurfaceRefs.isReference(ref) || SurfaceRefs.kindForPrefix(ref) != kind) return null
        return kind to ref
    }

    fun openIntent(context: Context, kind: String, ref: String): Intent? {
        if (!SurfaceRefs.isReference(ref) || SurfaceRefs.kindForPrefix(ref) != kind) return null
        val intent = context.packageManager.getLaunchIntentForPackage(context.packageName)
            ?: return null
        intent.action = ACTION_OPEN_SURFACE
        intent.putExtra(EXTRA_KIND, kind)
        intent.putExtra(EXTRA_REF, ref)
        intent.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        return intent
    }

    fun fallbackIntent(context: Context): Intent? =
        context.packageManager.getLaunchIntentForPackage(context.packageName)?.apply {
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        }
}
