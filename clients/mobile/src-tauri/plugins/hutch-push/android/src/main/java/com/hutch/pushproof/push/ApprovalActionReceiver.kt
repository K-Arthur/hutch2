package com.hutch.pushproof.push

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * Runs Approve and Deny from the lock screen without launching an activity.
 *
 * The notification action is an explicit broadcast, so the system starts the
 * app process (cold if needed) and delivers here. The HTTP call runs on a
 * background executor under `goAsync()`, which keeps the receiver alive
 * without blocking the main thread; the daemon remains the source of truth for
 * whether a decision was recorded.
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
                val outcome = DecisionClient.decide(appContext, approvalId, decision)
                BridgeConfig.recordResult(appContext, outcome.summary(approvalId, decision))
                if (outcome.status != 0) {
                    ApprovalNotifications.cancel(appContext, approvalId)
                }
                SurfaceRefresh.refresh(appContext)
            } finally {
                pending.finish()
            }
        }
    }

    private companion object {
        val executor: ExecutorService = Executors.newSingleThreadExecutor()
    }
}
