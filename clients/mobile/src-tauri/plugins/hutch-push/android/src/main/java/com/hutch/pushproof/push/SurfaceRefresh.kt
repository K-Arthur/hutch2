package com.hutch.pushproof.push

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.concurrent.Executors

/**
 * Cold-process refresh for the notification and widget.
 *
 * FCM approval wakes, lock-screen decisions and widget updates use the paired
 * loopback transport directly in Kotlin. Every request is a shipped C1 GET;
 * only content-free fields from the JSON are kept and the surface HMAC key
 * stays in secure storage.
 */
object SurfaceRefresh {
    private const val CONNECT_TIMEOUT_MS = 5000
    private const val READ_TIMEOUT_MS = 15000
    private const val MAX_BODY_BYTES = 2 * 1024 * 1024
    private val executor = Executors.newSingleThreadExecutor()

    fun schedule(context: Context, onDone: (() -> Unit)? = null) {
        val appContext = context.applicationContext
        executor.execute {
            try {
                refresh(appContext)
            } finally {
                onDone?.invoke()
            }
        }
    }

    fun refresh(context: Context): Boolean {
        val baseUrl = BridgeConfig.baseUrl(context)
        val token = try {
            BridgeConfig.channelToken(context)
        } catch (error: Exception) {
            null
        }
        if (baseUrl == null || token == null) {
            SurfaceController.markStale(context)
            return false
        }
        return try {
            val runs = fetch(baseUrl, token, "/v1/runs?limit=20")
            val spend = fetch(baseUrl, token, "/v1/spend")
            applyJson(context, runs, spend)
        } catch (error: Exception) {
            android.util.Log.w(
                "HutchPush",
                "surface refresh failed: ${error.javaClass.simpleName}: ${error.message}",
            )
            SurfaceController.markStale(context)
            false
        }
    }

    private fun applyJson(context: Context, runsBody: String, spendBody: String): Boolean {
        val runs = JSONArray(runsBody)
        val spend = JSONObject(spendBody)
        val approvalIds = approvalIds(runs)
        val run = trackedRun(runs)
        val state = run?.optString("state", "").orEmpty()
        val status = when (state) {
            "waiting_approval" -> "needs_you"
            "queued", "starting", "running", "cancelling" -> "working"
            else -> null
        }
        val cost = run?.optJSONObject("cost")
        val costKnown = cost?.optBoolean("known", false) == true && !cost.isNull("amount_usd")
        val costUsd = if (costKnown) cost?.optDouble("amount_usd") else null
        val (spentKnown, spentUsd) = spentToday(spend)
        return SurfaceController.update(
            context = context,
            approvalCount = approvalIds.size,
            approvalId = approvalIds.firstOrNull(),
            runId = if (status != null) run?.optString("id") else null,
            runStatus = status,
            costKnown = costKnown,
            costUsd = costUsd,
            spentTodayKnown = spentKnown,
            spentTodayUsd = spentUsd,
        )
    }

    private fun approvalIds(runs: JSONArray): List<String> {
        val ids = mutableListOf<String>()
        for (index in 0 until runs.length()) {
            val run = runs.optJSONObject(index) ?: continue
            if (run.optBoolean("terminal", false)) continue
            if (run.optString("state", "") != "waiting_approval") continue
            val id = run.optString("pending_approval_id", "")
            if (id.isNotEmpty() && !id.startsWith("private-")) ids.add(id)
        }
        return ids
    }

    private fun trackedRun(runs: JSONArray): JSONObject? {
        var waiting: JSONObject? = null
        var working: JSONObject? = null
        for (index in 0 until runs.length()) {
            val run = runs.optJSONObject(index) ?: continue
            if (run.optBoolean("terminal", false)) continue
            val id = run.optString("id", "")
            if (id.isEmpty() || id.startsWith("private-")) continue
            when (run.optString("state", "")) {
                "waiting_approval" -> if (waiting == null) waiting = run
                "queued", "starting", "running", "cancelling" ->
                    if (working == null) working = run
            }
        }
        return waiting ?: working
    }

    private fun spentToday(spend: JSONObject): Pair<Boolean, Double?> {
        if (!spend.optBoolean("available", false)) return false to null
        val today = todayUtc()
        val days = spend.optJSONArray("days") ?: JSONArray()
        for (index in 0 until days.length()) {
            val day = days.optJSONObject(index) ?: continue
            if (day.optString("scope_id", "") == today && day.optBoolean("known", false)) {
                if (day.isNull("spent_usd")) return false to null
                return true to day.optDouble("spent_usd")
            }
        }
        val totals = spend.optJSONObject("totals")
        if (totals?.optBoolean("known", false) == true) return true to 0.0
        return false to null
    }

    private fun todayUtc(): String {
        val format = SimpleDateFormat("yyyy-MM-dd", Locale.US)
        format.timeZone = TimeZone.getTimeZone("UTC")
        return format.format(Date())
    }

    private fun fetch(baseUrl: String, token: String, path: String): String {
        val connection = URL(baseUrl.trimEnd('/') + path).openConnection() as HttpURLConnection
        try {
            connection.requestMethod = "GET"
            connection.connectTimeout = CONNECT_TIMEOUT_MS
            connection.readTimeout = READ_TIMEOUT_MS
            connection.setRequestProperty("Authorization", "Bearer $token")
            connection.setRequestProperty("Accept", "application/json")
            val status = connection.responseCode
            if (status !in 200..299) throw IOException("HTTP $status")
            return readLimited(connection.inputStream)
        } finally {
            connection.disconnect()
        }
    }

    private fun readLimited(stream: java.io.InputStream): String {
        return stream.use { input ->
            val out = java.io.ByteArrayOutputStream()
            val buffer = ByteArray(4096)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                if (out.size() + read > MAX_BODY_BYTES) throw IOException("response too large")
                out.write(buffer, 0, read)
            }
            out.toString(Charsets.UTF_8.name())
        }
    }
}
