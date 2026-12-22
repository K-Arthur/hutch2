package com.hutch.pushproof.push

import android.content.Context
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/**
 * Relay subscription enrolment over the paired loopback transport.
 *
 * Registration rides S3.2 pairing: only a paired device id can mint an
 * endpoint. A subscription counts as set up only after the first relay push
 * decrypts on the device and the daemon records the verified answer.
 */
object RelayEnrolment {
    private const val CONNECT_TIMEOUT_MS = 5000
    private const val READ_TIMEOUT_MS = 15000

    data class Outcome(val ok: Boolean, val detail: String)

    fun enrol(context: Context): Outcome {
        val baseUrl = BridgeConfig.baseUrl(context)
        val token = BridgeConfig.channelToken(context)
        val deviceId = BridgeConfig.deviceId(context)
        if (baseUrl == null || token == null) return Outcome(false, "bridge is not armed")
        if (deviceId == null) return Outcome(false, "phone is not paired")
        val publicKey = try {
            RelayCrypto.publicKeyHex(context)
        } catch (error: Exception) {
            return Outcome(false, "relay key is unavailable")
        }
        val secret = try {
            RelayCrypto.authSecretHex(context)
        } catch (error: Exception) {
            return Outcome(false, "relay secret is unavailable")
        }
        val body = JSONObject()
            .put("device_id", deviceId)
            .put("device_public_key", publicKey)
            .put("auth_secret", secret)
            .toString()
            .toByteArray(Charsets.UTF_8)
        val response = request(context, "$baseUrl/v1/push/relay/subscriptions", token, body)
            ?: return Outcome(false, "relay registration failed")
        val subscriptionId = response.optString("subscription_id", "")
        if (subscriptionId.isEmpty()) return Outcome(false, "relay registration returned no id")
        BridgeConfig.storeRelaySubscription(context, subscriptionId)
        BridgeConfig.markRelayVerified(context, false)
        return Outcome(true, "subscription registered; waiting for a decrypted test push")
    }

    /** Last enrolment step: called only after a relay push decrypts on device. */
    fun confirmVerified(context: Context) {
        if (BridgeConfig.relayVerified(context)) return
        val subscriptionId = BridgeConfig.relaySubscriptionId(context) ?: return
        val baseUrl = BridgeConfig.baseUrl(context) ?: return
        val token = BridgeConfig.channelToken(context) ?: return
        val response = request(
            context,
            "$baseUrl/v1/push/relay/subscriptions/$subscriptionId/verified",
            token,
            ByteArray(0),
        ) ?: return
        if (response.optBoolean("verified", false)) {
            BridgeConfig.markRelayVerified(context, true)
        }
    }

    private fun request(
        context: Context,
        url: String,
        token: String,
        body: ByteArray,
    ): JSONObject? {
        val connection = try {
            URL(url).openConnection() as HttpURLConnection
        } catch (error: IOException) {
            return null
        }
        return try {
            connection.requestMethod = "POST"
            connection.connectTimeout = CONNECT_TIMEOUT_MS
            connection.readTimeout = READ_TIMEOUT_MS
            connection.doOutput = true
            connection.setRequestProperty("Authorization", "Bearer $token")
            connection.setRequestProperty("Content-Type", "application/json")
            if (body.isNotEmpty()) {
                connection.outputStream.use { stream -> stream.write(body) }
            } else {
                connection.outputStream.use { stream -> stream.write(ByteArray(0)) }
            }
            val status = connection.responseCode
            if (status !in 200..299) return null
            val text = connection.inputStream.bufferedReader().use { it.readText() }
            JSONObject(text)
        } catch (error: IOException) {
            null
        } finally {
            connection.disconnect()
        }
    }
}
