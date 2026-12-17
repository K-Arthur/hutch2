package com.hutch.pushproof.push

import android.Manifest
import android.app.Activity
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.firebase.messaging.FirebaseMessaging

@InvokeArg
class ConfigureArgs {
    var baseUrl: String? = null
    var channelToken: String? = null
}

@InvokeArg
class ShowApprovalArgs {
    var approvalId: String? = null
    var title: String? = null
    var body: String? = null
    var actionClass: String? = null
    var summary: String? = null
    var expiresAt: String? = null
}

/**
 * The Rust-facing half of the bridge: arm the transport, fetch the FCM token,
 * post a local approval notification and read the last action outcome.
 *
 * The FCM token is returned to the Rust layer only; the app command keeps it
 * in memory and never hands it to the webview.
 */
@TauriPlugin
class HutchPushPlugin(activity: Activity) : Plugin(activity) {
    @Command
    fun configure(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(ConfigureArgs::class.java)
        val baseUrl = args.baseUrl?.trim().orEmpty()
        val token = args.channelToken?.trim().orEmpty()
        if (!BridgeConfig.isLoopback(baseUrl)) {
            invoke.reject("use http://127.0.0.1:<port> (adb reverse is plain loopback)")
            return
        }
        if (token.isEmpty()) {
            invoke.reject("the channel token is required")
            return
        }
        BridgeConfig.store(host, baseUrl, token)
        ApprovalNotifications.ensureChannel(host)
        requestNotificationPermission(host)
        val result = JSObject()
        result.put("configured", true)
        result.put("notificationsEnabled", NotificationManagerCompat.from(host).areNotificationsEnabled())
        invoke.resolve(result)
    }

    @Command
    fun registerPush(invoke: Invoke) {
        FirebaseMessaging.getInstance().token.addOnCompleteListener { task ->
            if (!task.isSuccessful) {
                invoke.reject("cannot obtain the FCM token: ${task.exception?.message}")
                return@addOnCompleteListener
            }
            val token = task.result.orEmpty()
            if (token.isBlank()) {
                invoke.reject("the FCM token is empty")
                return@addOnCompleteListener
            }
            val result = JSObject()
            result.put("token", token)
            invoke.resolve(result)
        }
    }

    @Command
    fun showApproval(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(ShowApprovalArgs::class.java)
        val approvalId = args.approvalId?.trim().orEmpty()
        if (!ApprovalAction.isApprovalId(approvalId)) {
            invoke.reject("the approval id contains invalid characters")
            return
        }
        val title = args.title?.trim().orEmpty().ifEmpty { "Hutch: approval needed" }
        val body = args.body?.trim().orEmpty()
        ApprovalNotifications.show(host, approvalId, title, body)
        val result = JSObject()
        result.put("shown", true)
        invoke.resolve(result)
    }

    @Command
    fun lastActionResult(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val result = JSObject()
        BridgeConfig.lastResult(host)?.let { last -> result.put("result", last) }
        invoke.resolve(result)
    }

    private fun requestNotificationPermission(activity: Activity) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val granted = ContextCompat.checkSelfPermission(
            activity,
            Manifest.permission.POST_NOTIFICATIONS,
        ) == PackageManager.PERMISSION_GRANTED
        if (granted) return
        activity.runOnUiThread {
            activity.requestPermissions(
                arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                PERMISSION_REQUEST,
            )
        }
    }

    private companion object {
        const val PERMISSION_REQUEST = 4817
    }
}
