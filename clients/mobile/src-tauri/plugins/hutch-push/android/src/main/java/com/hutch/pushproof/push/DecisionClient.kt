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
 * It sends the same `X-Hutch-Client: android` origin the daemon already maps
 * to `decided_by: "phone"`, and a fresh idempotency key per tap. Expired and
 * already-decided approvals come back as the daemon's normal refusals; this
 * client records the status, it does not interpret or retry it.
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

    fun decide(context: Context, approvalId: String, decision: String): Outcome {
        val baseUrl = BridgeConfig.baseUrl(context)
        val token = BridgeConfig.channelToken(context)
        if (baseUrl == null || token == null) {
            return Outcome(0, false, "bridge is not armed")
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
            connection.setRequestProperty("X-Hutch-Client", "android")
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

    private fun collapse(text: String): String {
        val collapsed = text.replace(Regex("\\s+"), " ").trim()
        return if (collapsed.length <= MAX_DETAIL) collapsed else collapsed.take(MAX_DETAIL) + "…"
    }
}
