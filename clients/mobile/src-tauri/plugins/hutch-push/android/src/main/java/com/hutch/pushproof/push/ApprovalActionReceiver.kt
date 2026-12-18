package com.hutch.pushproof.push

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * Persists and delivers Approve and Deny from the lock screen without
 * launching an activity.
 *
 * The notification action is an explicit broadcast, so the system starts the
 * app process (cold if needed) and delivers here. The decision is first
 * committed to [DecisionOutbox]; the HTTP call runs on a background executor
 * under `goAsync()` and uses the outbox's stable idempotency key. Offline
 * decisions stay queued for the network job and the next app start; the daemon
 * remains the source of truth for whether a decision was recorded.
 */
class ApprovalActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ApprovalAction.ACTION_DECIDE) return
        val approvalId = intent.getStringExtra(ApprovalAction.EXTRA_APPROVAL_ID).orEmpty()
        val decision = intent.getStringExtra(ApprovalAction.EXTRA_DECISION).orEmpty()
        if (!ApprovalAction.isApprovalId(approvalId)) return
        if (!ApprovalAction.isDecision(decision)) return
        val pending = goAsync()
        val appContext = context.applicationContext
        executor.execute {
            try {
                val enqueued = DecisionOutbox.enqueue(appContext, approvalId, decision)
                if (enqueued.alreadyAnswered) {
                    BridgeConfig.recordResult(
                        appContext,
                        "$approvalId $decision already answered; not sent again",
                    )
                    ApprovalNotifications.cancel(appContext, approvalId)
                } else {
                    val flushed = DecisionOutbox.flush(appContext, enqueued.item.idempotencyKey)
                    val outcome = flushed.outcome
                    if (outcome != null) {
                        BridgeConfig.recordResult(appContext, outcome.summary(approvalId, decision))
                        if (outcome.status != 0) {
                            ApprovalNotifications.cancel(appContext, approvalId)
                        }
                    } else {
                        BridgeConfig.recordResult(
                            appContext,
                            "$approvalId $decision queued on this phone; will send when connected",
                        )
                    }
                    if (flushed.resolved.contains(approvalId)) {
                        ApprovalNotifications.cancel(appContext, approvalId)
                    }
                }
                SurfaceRefresh.refresh(appContext)
            } catch (error: Exception) {
                BridgeConfig.recordResult(
                    appContext,
                    "$approvalId $decision outbox error: ${error.message}",
                )
            } finally {
                pending.finish()
            }
        }
    }

    private companion object {
        val executor: ExecutorService = Executors.newSingleThreadExecutor()
    }
}
