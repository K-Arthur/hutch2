package com.hutch.pushproof.push

import android.content.Context
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID

/**
 * The cold-process daemon decision call over the adb-reverse loopback.
 *
 * Each decision is signed with the phone's Ed25519 device key over the
 * approval id, decision, paired device id, timestamp and nonce. The daemon
 * records `decided_by: "phone"` from the signature, not a header claim. A
 * fresh idempotency key and nonce are generated per tap; expired, replayed and
 * already-decided approvals come back as the daemon's normal refusals.
 */
object DecisionClient {
    private const val CONNECT_TIMEOUT_MS = 3000
    private const val READ_TIMEOUT_MS = 4000
    private const val MAX_DETAIL = 160

    data class Outcome(val status: Int, val recorded: Boolean, val detail: String) {
        /** A redacted line for the proof screen; never includes the token. */
        fun summary(approvalId: String, decision: String): String {
            val state = if (recorded) "recorded" else "not recorded"
            return "$approvalId $decision HTTP $status $state: $detail"
        }
    }

    fun decide(
        context: Context,
        approvalId: String,
        decision: String,
        baseUrlOverride: String? = null,
        channelTokenOverride: String? = null,
    ): Outcome {
        val (baseUrl, token, deviceId) = try {
            Triple(
                baseUrlOverride ?: BridgeConfig.baseUrl(context),
                channelTokenOverride ?: BridgeConfig.channelToken(context),
                BridgeConfig.deviceId(context),
            )
        } catch (error: Exception) {
            return Outcome(0, false, "secure storage is unavailable")
        }
        if (baseUrl == null || token == null) {
            return Outcome(0, false, "bridge is not armed")
        }
        if (deviceId == null) {
            return Outcome(0, false, "phone is not paired")
        }
        val timestamp = System.currentTimeMillis().toString()
        val nonce = UUID.randomUUID().toString().replace("-", "")
        val message = canonicalMessage(approvalId, decision, deviceId, timestamp, nonce)
        val signature = try {
            DeviceKey.sign(context, message)
        } catch (error: Exception) {
            return Outcome(0, false, "device key signing failed: ${error.message}")
        }
        val connection = try {
            URL("$baseUrl/v1/approvals/$approvalId/decision").openConnection() as HttpURLConnection
        } catch (error: IOException) {
            return Outcome(0, false, "bad transport: ${error.message}")
        }
        return try {
            connection.requestMethod = "POST"
            connection.connectTimeout = CONNECT_TIMEOUT_MS
            connection.readTimeout = READ_TIMEOUT_MS
            connection.doOutput = true
            connection.setRequestProperty("Authorization", "Bearer $token")
            connection.setRequestProperty("X-Hutch-Device-Id", deviceId)
            connection.setRequestProperty("X-Hutch-Timestamp", timestamp)
            connection.setRequestProperty("X-Hutch-Nonce", nonce)
            connection.setRequestProperty("X-Hutch-Signature", signature)
            connection.setRequestProperty("Idempotency-Key", UUID.randomUUID().toString())
            connection.setRequestProperty("Content-Type", "application/json")
            val body = JSONObject().put("decision", decision).toString().toByteArray()
            connection.outputStream.use { stream -> stream.write(body) }
            val status = connection.responseCode
            val stream = if (status in 200..299) connection.inputStream else connection.errorStream
            val text = stream?.bufferedReader()?.use { it.readText() }.orEmpty()
            Outcome(status, status in 200..299, collapse(text))
        } catch (error: IOException) {
            Outcome(0, false, "transport error: ${error.message}")
        } finally {
            connection.disconnect()
        }
    }

    private fun canonicalMessage(
        approvalId: String,
        decision: String,
        deviceId: String,
        timestamp: String,
        nonce: String,
    ): String = listOf(
        "hutch-approval-v1",
        approvalId,
        decision,
        deviceId,
        timestamp,
        nonce,
    ).joinToString("\n")

    private fun collapse(text: String): String {
        val collapsed = text.replace(Regex("\\s+"), " ").trim()
        return if (collapsed.length <= MAX_DETAIL) collapsed else collapsed.take(MAX_DETAIL) + "…"
    }
}
