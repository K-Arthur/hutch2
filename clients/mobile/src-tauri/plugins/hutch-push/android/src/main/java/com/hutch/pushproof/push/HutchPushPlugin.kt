package com.hutch.pushproof.push

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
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
import java.util.concurrent.Executors

@InvokeArg
class ConfigureArgs {
    var baseUrl: String? = null
    var channelToken: String? = null
}

@InvokeArg
class DeviceIdArgs {
    var deviceId: String? = null
}

@InvokeArg
class DecideArgs {
    var baseUrl: String? = null
    var channelToken: String? = null
    var approvalId: String? = null
    var decision: String? = null
    var idempotencyKey: String? = null
    var standingActionClass: String? = null
    var standingScopeKind: String? = null
    var standingScopeValue: String? = null
    var standingExpiresAt: String? = null
    var standingMaxUses: Int? = null
}

@InvokeArg
class ConfirmArgs {
    var title: String? = null
    var description: String? = null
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
    private val hostContext: Context = activity.applicationContext
    private val decideExecutor = Executors.newSingleThreadExecutor()

    override fun onNewIntent(intent: Intent) {
        captureApprovalIntent(intent)
        SurfaceRoutes.capture(hostContext, intent)
    }

    private fun captureApprovalIntent(intent: Intent?) {
        val id = intent?.getStringExtra(ApprovalAction.EXTRA_APPROVAL_ID).orEmpty()
        if (ApprovalAction.isApprovalId(id)) {
            BridgeConfig.storePendingApproval(hostContext, id)
        }
        intent?.removeExtra(ApprovalAction.EXTRA_APPROVAL_ID)
    }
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
    fun setDeviceId(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(DeviceIdArgs::class.java)
        val deviceId = args.deviceId?.trim().orEmpty()
        if (deviceId.isEmpty() || deviceId.length > 80 ||
            !deviceId.all { it.isLetterOrDigit() || it == '-' || it == '_' }
        ) {
            invoke.reject("the paired device id is malformed")
            return
        }
        BridgeConfig.storeDeviceId(host, deviceId)
        val result = JSObject()
        result.put("configured", true)
        invoke.resolve(result)
    }

    @Command
    fun bridgeState(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val result = JSObject()
        // Reading the token migrates a legacy S3.1b/S3.2 prefs value into the
        // secure storage slot so the shell sees the existing pairing.
        BridgeConfig.channelToken(host)
        BridgeConfig.baseUrl(host)?.let { result.put("baseUrl", it) }
        BridgeConfig.deviceId(host)?.let { result.put("deviceId", it) }
        invoke.resolve(result)
    }

    @Command
    fun publicKey(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        try {
            val result = JSObject()
            result.put("publicKey", DeviceKey.publicKeyHex(host))
            invoke.resolve(result)
        } catch (error: Exception) {
            invoke.reject("device key unavailable: ${error.message}")
        }
    }

    @Command
    fun decideSigned(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(DecideArgs::class.java)
        val baseUrl = args.baseUrl?.trim().orEmpty()
        val token = args.channelToken?.trim().orEmpty()
        val approvalId = args.approvalId?.trim().orEmpty()
        val decision = args.decision?.trim().orEmpty()
        if (!BridgeConfig.isLoopback(baseUrl) || token.isEmpty()) {
            invoke.reject("the bridge transport is not configured")
            return
        }
        if (!ApprovalAction.isApprovalId(approvalId)) {
            invoke.reject("the approval id contains invalid characters")
            return
        }
        if (!ApprovalAction.isDecision(decision)) {
            invoke.reject("the phone decision is not one of approve_once, approve_class or deny")
            return
        }
        val rule = standingRule(args)
        val requestKey = args.idempotencyKey?.trim().orEmpty()
        decideExecutor.execute {
            val outcome = try {
                DecisionClient.decide(
                    host,
                    approvalId,
                    decision,
                    baseUrl,
                    token,
                    standingRule = rule,
                    idempotencyKey = if (requestKey.isEmpty()) null else requestKey,
                )
            } catch (error: Exception) {
                host.runOnUiThread {
                    invoke.reject("the phone decision failed: ${error.message}")
                }
                return@execute
            }
            if (outcome.status == 0 && !outcome.recorded &&
                (outcome.detail.startsWith("a standing rule") ||
                    outcome.detail.startsWith("approve_class") ||
                    outcome.detail.startsWith("the standing rule"))
            ) {
                host.runOnUiThread { invoke.reject(outcome.detail) }
                return@execute
            }
            val result = JSObject()
            result.put("status", outcome.status)
            result.put("body", outcome.body)
            host.runOnUiThread { invoke.resolve(result) }
        }
    }

    private fun standingRule(args: DecideArgs): DecisionClient.StandingRule? {
        val actionClass = args.standingActionClass?.trim().orEmpty()
        val scopeKind = args.standingScopeKind?.trim().orEmpty()
        val scopeValue = args.standingScopeValue?.trim().orEmpty()
        val expiresAt = args.standingExpiresAt?.trim().orEmpty()
        val maxUses = args.standingMaxUses
        if (actionClass.isEmpty() && scopeKind.isEmpty() && scopeValue.isEmpty() &&
            expiresAt.isEmpty() && maxUses == null
        ) {
            return null
        }
        return DecisionClient.StandingRule(
            actionClass,
            scopeKind,
            scopeValue,
            expiresAt,
            maxUses ?: 0,
        )
    }

    @Command
    fun flushOutbox(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val appContext = host.applicationContext
        decideExecutor.execute {
            try {
                val result = DecisionOutbox.flush(appContext)
                for (approvalId in result.resolved) {
                    ApprovalNotifications.cancel(appContext, approvalId)
                }
                val payload = JSObject()
                payload.put("pending", result.pending)
                host.runOnUiThread { invoke.resolve(payload) }
            } catch (error: Exception) {
                host.runOnUiThread {
                    invoke.reject("cannot flush the decision outbox: ${error.message}")
                }
            }
        }
    }

    @Command
    fun clearOutbox(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        try {
            DecisionOutbox.clear(host.applicationContext)
            val payload = JSObject()
            payload.put("cleared", true)
            invoke.resolve(payload)
        } catch (error: Exception) {
            invoke.reject("cannot clear the decision outbox: ${error.message}")
        }
    }

    @Command
    fun confirmItIsYou(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(ConfirmArgs::class.java)
        BiometricGate.confirm(host, args.title, args.description, invoke)
    }

    @Command
    fun takePendingApproval(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        captureApprovalIntent(host.intent)
        val result = JSObject()
        BridgeConfig.takePendingApproval(host)?.let { result.put("approvalId", it) }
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
    fun enrolRelay(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val outcome = RelayEnrolment.enrol(host)
        val result = JSObject()
        result.put("enrolled", outcome.ok)
        result.put("detail", outcome.detail)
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

    @Command
    fun updateSurfaces(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(UpdateSurfacesArgs::class.java)
        val result = JSObject()
        result.put("updated", SurfacePluginCommands.update(hostContext, args))
        invoke.resolve(result)
    }

    @Command
    fun markSurfacesStale(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val result = JSObject()
        result.put("updated", SurfacePluginCommands.markStale(hostContext))
        invoke.resolve(result)
    }

    @Command
    fun clearSurfaces(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val result = JSObject()
        result.put("updated", SurfacePluginCommands.clear(hostContext))
        invoke.resolve(result)
    }

    @Command
    fun takePendingSurface(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        SurfaceRoutes.capture(hostContext, host.intent)
        val result = JSObject()
        SurfacePluginCommands.takePending(hostContext)?.let { (kind, ref) ->
            result.put("kind", kind)
            result.put("reference", ref)
        }
        invoke.resolve(result)
    }

    @Command
    fun resolveSurfaceRef(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(ResolveSurfaceArgs::class.java)
        val resolved = SurfacePluginCommands.resolve(hostContext, args)
        val result = JSObject()
        if (resolved.isNotEmpty()) result.put("id", resolved)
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
