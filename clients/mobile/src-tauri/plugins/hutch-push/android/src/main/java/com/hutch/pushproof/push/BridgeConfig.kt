package com.hutch.pushproof.push

import android.content.Context
import android.content.SharedPreferences
import java.net.URI
import java.net.URISyntaxException

/**
 * App-private transport storage for the cold-process action receiver.
 *
 * This is proof scaffolding, not the pairing design: S3.2 replaces it with a
 * real device credential (Keystore-backed). The channel token is never logged
 * or placed in a notification or its result line.
 */
object BridgeConfig {
    private const val PREFS = "hutch_push_bridge"
    private const val BASE_URL = "base_url"
    private const val CHANNEL_TOKEN = "channel_token"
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

    fun recordResult(context: Context, result: String) {
        prefs(context).edit().putString(LAST_RESULT, result).apply()
    }

    fun lastResult(context: Context): String? = prefs(context).getString(LAST_RESULT, null)
}
