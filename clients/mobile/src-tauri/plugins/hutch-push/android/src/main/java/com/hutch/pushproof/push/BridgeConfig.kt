package com.hutch.pushproof.push

import android.content.Context
import android.content.SharedPreferences
import com.hutch.pushproof.secure.SecureCredentialStore
import java.net.URI
import java.net.URISyntaxException

/**
 * App-private transport and device identity storage for the cold-process
 * action receiver.
 *
 * Non-secret bridge state (loopback base URL, device id and last result) stays
 * in SharedPreferences. The channel bearer token and the device key now live
 * behind S3.3's secure storage plugin: the token uses an encrypted credential
 * slot, the device key is wrapped by the Android Keystore. Legacy plaintext
 * values from S3.1b/S3.2 are migrated and removed on first read.
 */
object BridgeConfig {
    private const val PREFS = "hutch_push_bridge"
    private const val BASE_URL = "base_url"
    private const val LEGACY_CHANNEL_TOKEN = "channel_token"
    private const val CHANNEL_TOKEN_SLOT = "channel_token"
    private const val DEVICE_ID = "device_id"
    private const val LAST_RESULT = "last_action_result"
    private const val PENDING_APPROVAL = "pending_approval_id"
    private const val RELAY_SUBSCRIPTION = "relay_subscription_id"
    private const val RELAY_VERIFIED = "relay_verified"

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Accept only the adb-reverse loopback transport, with no path or query. */
    fun isLoopback(baseUrl: String): Boolean {
        val uri = try {
            URI(baseUrl.trim())
        } catch (error: URISyntaxException) {
            return false
        }
        val loopback = uri.host == "127.0.0.1" || uri.host == "localhost"
        val path = uri.path
        return uri.scheme == "http" &&
            loopback &&
            uri.port in 1..65535 &&
            (path.isNullOrEmpty() || path == "/") &&
            uri.query == null
    }

    fun store(context: Context, baseUrl: String, channelToken: String) {
        val token = channelToken.trim()
        SecureCredentialStore.put(context, CHANNEL_TOKEN_SLOT, token)
        prefs(context)
            .edit()
            .putString(BASE_URL, baseUrl.trim().trimEnd('/'))
            .remove(LEGACY_CHANNEL_TOKEN)
            .apply()
    }

    fun baseUrl(context: Context): String? = prefs(context).getString(BASE_URL, null)

    fun channelToken(context: Context): String? {
        val legacy = prefs(context)
            .getString(LEGACY_CHANNEL_TOKEN, null)
            ?.takeIf { it.isNotBlank() }
        if (legacy != null) {
            SecureCredentialStore.put(context, CHANNEL_TOKEN_SLOT, legacy)
            prefs(context).edit().remove(LEGACY_CHANNEL_TOKEN).apply()
            return legacy
        }
        return SecureCredentialStore.get(context, CHANNEL_TOKEN_SLOT)?.takeIf { it.isNotBlank() }
    }

    fun storeDeviceId(context: Context, deviceId: String) {
        prefs(context).edit().putString(DEVICE_ID, deviceId.trim()).apply()
    }

    fun deviceId(context: Context): String? =
        prefs(context).getString(DEVICE_ID, null)?.takeIf { it.isNotBlank() }

    fun recordResult(context: Context, result: String) {
        prefs(context).edit().putString(LAST_RESULT, result).apply()
    }

    fun lastResult(context: Context): String? = prefs(context).getString(LAST_RESULT, null)

    /** Remember the approval id from a notification body tap until the shell takes it. */
    fun storePendingApproval(context: Context, approvalId: String) {
        if (!ApprovalAction.isApprovalId(approvalId)) return
        prefs(context).edit().putString(PENDING_APPROVAL, approvalId).apply()
    }

    fun storeRelaySubscription(context: Context, subscriptionId: String) {
        prefs(context).edit().putString(RELAY_SUBSCRIPTION, subscriptionId.trim()).apply()
    }

    fun relaySubscriptionId(context: Context): String? =
        prefs(context).getString(RELAY_SUBSCRIPTION, null)?.takeIf { it.isNotBlank() }

    fun markRelayVerified(context: Context, verified: Boolean) {
        prefs(context).edit().putBoolean(RELAY_VERIFIED, verified).apply()
    }

    fun relayVerified(context: Context): Boolean =
        prefs(context).getBoolean(RELAY_VERIFIED, false)

    /** Consume the pending notification approval id once. */
    fun takePendingApproval(context: Context): String? {
        val store = prefs(context)
        val id = store.getString(PENDING_APPROVAL, null)
        if (id != null) store.edit().remove(PENDING_APPROVAL).apply()
        return id?.takeIf { ApprovalAction.isApprovalId(it) }
    }
}
