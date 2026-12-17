package com.hutch.pushproof.push

import android.content.Context
import android.content.SharedPreferences
import java.net.URI
import java.net.URISyntaxException

/**
 * App-private transport and device identity storage for the cold-process
 * action receiver.
 *
 * The pairing flow stores the paired device id and the interim Ed25519 key
 * material here; S3.3 replaces this storage with Hutch's own Keystore plugin
 * behind the DeviceKey seam. The channel token and private key are never
 * logged or placed in a notification or its result line.
 */
object BridgeConfig {
    private const val PREFS = "hutch_push_bridge"
    private const val BASE_URL = "base_url"
    private const val CHANNEL_TOKEN = "channel_token"
    private const val DEVICE_ID = "device_id"
    private const val DEVICE_PRIVATE_KEY = "device_private_key"
    private const val DEVICE_PUBLIC_KEY = "device_public_key"
    private const val LAST_RESULT = "last_action_result"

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
        prefs(context)
            .edit()
            .putString(BASE_URL, baseUrl.trim().trimEnd('/'))
            .putString(CHANNEL_TOKEN, channelToken.trim())
            .apply()
    }

    fun baseUrl(context: Context): String? = prefs(context).getString(BASE_URL, null)

    fun channelToken(context: Context): String? = prefs(context).getString(CHANNEL_TOKEN, null)

    fun storeDeviceId(context: Context, deviceId: String) {
        prefs(context).edit().putString(DEVICE_ID, deviceId.trim()).apply()
    }

    fun deviceId(context: Context): String? =
        prefs(context).getString(DEVICE_ID, null)?.takeIf { it.isNotBlank() }

    fun storeDeviceKey(context: Context, privateKeyBase64: String, publicKeyHex: String) {
        prefs(context)
            .edit()
            .putString(DEVICE_PRIVATE_KEY, privateKeyBase64)
            .putString(DEVICE_PUBLIC_KEY, publicKeyHex)
            .apply()
    }

    fun devicePrivateKey(context: Context): String? =
        prefs(context).getString(DEVICE_PRIVATE_KEY, null)?.takeIf { it.isNotBlank() }

    fun devicePublicKey(context: Context): String? =
        prefs(context).getString(DEVICE_PUBLIC_KEY, null)?.takeIf { it.isNotBlank() }

    fun recordResult(context: Context, result: String) {
        prefs(context).edit().putString(LAST_RESULT, result).apply()
    }

    fun lastResult(context: Context): String? = prefs(context).getString(LAST_RESULT, null)
}
