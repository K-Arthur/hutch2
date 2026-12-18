package com.hutch.pushproof.push

import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/**
 * Durable outbox for approvals decided from the cold lock-screen receiver.
 *
 * The receiver runs without the Tauri Rust runtime, so its decisions need a
 * native queue with the same contract as the Rust outbox: each intent is
 * committed to app-private storage before any send attempt, pending items
 * flush in submission order with one stable idempotency key, and an answered
 * set stops an approval being sent twice. The key is reused on retry; the
 * device key still signs each attempt with a fresh timestamp and nonce.
 */
object DecisionOutbox {
    private const val PREFS = "hutch_push_outbox"
    private const val KEY_PENDING = "pending"
    private const val KEY_ANSWERED = "answered"
    private const val KEY_NEXT_SEQ = "next_seq"
    private const val JOB_ID = 4820
    private const val MAX_ANSWERED = 256

    data class Pending(
        val seq: Long,
        val approvalId: String,
        val decision: String,
        val idempotencyKey: String,
    )

    data class EnqueueResult(
        val item: Pending,
        val duplicate: Boolean,
        val alreadyAnswered: Boolean,
    )

    data class FlushResult(
        val pending: Int,
        val outcome: DecisionClient.Outcome?,
        val resolved: List<String>,
    )

    private class State(
        val pending: JSONArray,
        val answered: JSONObject,
        var nextSeq: Long,
    )

    @Synchronized
    fun enqueue(context: Context, approvalId: String, decision: String): EnqueueResult {
        require(ApprovalAction.isApprovalId(approvalId)) { "the approval id contains invalid characters" }
        require(ApprovalAction.isDecision(decision)) {
            "the phone decision is not one of approve_once, approve_class or deny"
        }
        val prefs = prefs(context)
        val state = read(prefs)
        if (state.answered.has(approvalId)) {
            scheduleRetry(context)
            return EnqueueResult(Pending(0, approvalId, decision, ""), true, true)
        }
        val existing = findPending(state.pending, approvalId)
        if (existing != null) {
            if (existing.decision != decision) {
                throw IllegalStateException("a different decision for this approval is already waiting")
            }
            scheduleRetry(context)
            return EnqueueResult(existing, true, false)
        }
        val item = Pending(
            state.nextSeq,
            approvalId,
            decision,
            "mobile-decision-" + UUID.randomUUID().toString(),
        )
        state.pending.put(state.pending.length(), toJson(item))
        state.nextSeq += 1
        commit(prefs, state)
        scheduleRetry(context)
        return EnqueueResult(item, false, false)
    }

    @Synchronized
    fun flush(context: Context, targetKey: String? = null): FlushResult {
        val prefs = prefs(context)
        val state = read(prefs)
        val resolved = mutableListOf<String>()
        var targetOutcome: DecisionClient.Outcome? = null
        var stopped = false
        var index = 0
        while (index < state.pending.length()) {
            val item = fromJson(state.pending.getJSONObject(index))
            val outcome = DecisionClient.decide(
                context,
                item.approvalId,
                item.decision,
                idempotencyKey = item.idempotencyKey,
            )
            if (targetKey != null && item.idempotencyKey == targetKey) targetOutcome = outcome
            when {
                outcome.status in 200..299 -> {
                    recordAnswer(state.answered, item, "delivered")
                    state.pending.remove(index)
                    resolved.add(item.approvalId)
                    commit(prefs, state)
                }
                outcome.status == 0 || outcome.status == 408 ||
                    outcome.status == 429 || outcome.status >= 500 -> {
                    stopped = true
                    break
                }
                else -> {
                    recordAnswer(state.answered, item, "refused:${outcome.status}")
                    state.pending.remove(index)
                    resolved.add(item.approvalId)
                    commit(prefs, state)
                }
            }
        }
        if (stopped) scheduleRetry(context)
        return FlushResult(state.pending.length(), targetOutcome, resolved)
    }

    @Synchronized
    fun pendingCount(context: Context): Int = read(prefs(context)).pending.length()

    @Synchronized
    fun clear(context: Context) {
        val prefs = prefs(context)
        if (!prefs.edit().clear().commit()) {
            throw IllegalStateException("cannot clear the decision outbox")
        }
        val scheduler = context.applicationContext
            .getSystemService(Context.JOB_SCHEDULER_SERVICE) as? JobScheduler
        scheduler?.cancel(JOB_ID)
    }

    fun scheduleRetry(context: Context) {
        val appContext = context.applicationContext
        val scheduler = appContext
            .getSystemService(Context.JOB_SCHEDULER_SERVICE) as? JobScheduler ?: return
        if (scheduler.getAllPendingJobs().any { it.id == JOB_ID }) return
        val component = ComponentName(appContext, DecisionOutboxJobService::class.java)
        val job = JobInfo.Builder(JOB_ID, component)
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
            .setMinimumLatency(1000L)
            .build()
        scheduler.schedule(job)
    }

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun read(prefs: SharedPreferences): State {
        val pendingText = prefs.getString(KEY_PENDING, null)
        val answeredText = prefs.getString(KEY_ANSWERED, null)
        val pending = try {
            if (pendingText.isNullOrBlank()) JSONArray() else JSONArray(pendingText)
        } catch (error: Exception) {
            throw IllegalStateException("the decision outbox is malformed: ${error.message}")
        }
        val answered = try {
            if (answeredText.isNullOrBlank()) JSONObject() else JSONObject(answeredText)
        } catch (error: Exception) {
            throw IllegalStateException("the decision outbox is malformed: ${error.message}")
        }
        var nextSeq = prefs.getLong(KEY_NEXT_SEQ, 1L)
        for (index in 0 until pending.length()) {
            val seq = pending.getJSONObject(index).optLong("seq", 0L)
            if (seq >= nextSeq) nextSeq = seq + 1
        }
        return State(pending, answered, maxOf(1L, nextSeq))
    }

    private fun commit(prefs: SharedPreferences, state: State) {
        val saved = prefs.edit()
            .putString(KEY_PENDING, state.pending.toString())
            .putString(KEY_ANSWERED, state.answered.toString())
            .putLong(KEY_NEXT_SEQ, state.nextSeq)
            .commit()
        if (!saved) throw IllegalStateException("cannot persist the decision outbox")
    }

    private fun findPending(pending: JSONArray, approvalId: String): Pending? {
        for (index in 0 until pending.length()) {
            val item = fromJson(pending.getJSONObject(index))
            if (item.approvalId == approvalId) return item
        }
        return null
    }

    private fun toJson(item: Pending): JSONObject = JSONObject()
        .put("seq", item.seq)
        .put("approval_id", item.approvalId)
        .put("decision", item.decision)
        .put("idempotency_key", item.idempotencyKey)

    private fun fromJson(value: JSONObject): Pending = Pending(
        value.getLong("seq"),
        value.getString("approval_id"),
        value.getString("decision"),
        value.getString("idempotency_key"),
    )

    private fun recordAnswer(answered: JSONObject, item: Pending, outcome: String) {
        answered.put(
            item.approvalId,
            JSONObject()
                .put("decision", item.decision)
                .put("outcome", outcome)
                .put("at", System.currentTimeMillis()),
        )
        while (answered.length() > MAX_ANSWERED) {
            val first = answered.keys().next()
            answered.remove(first)
        }
    }
}
