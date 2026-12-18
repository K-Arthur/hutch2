package com.hutch.pushproof.push

import android.app.job.JobParameters
import android.app.job.JobService

/**
 * Drains the cold-decision outbox as soon as a network is available again.
 *
 * Scheduled by [DecisionOutbox] when a lock-screen decision is written and
 * rescheduled while items remain. It cancels the approval notification for
 * each decision the daemon has answered.
 */
class DecisionOutboxJobService : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        val appContext = applicationContext
        Thread {
            var retry = true
            try {
                val result = DecisionOutbox.flush(appContext)
                for (approvalId in result.resolved) {
                    ApprovalNotifications.cancel(appContext, approvalId)
                }
                retry = result.pending > 0
                if (retry) {
                    BridgeConfig.recordResult(
                        appContext,
                        "decision outbox still has ${result.pending} waiting",
                    )
                }
                SurfaceRefresh.refresh(appContext)
            } catch (error: Exception) {
                BridgeConfig.recordResult(
                    appContext,
                    "decision outbox flush failed: ${error.message}",
                )
            } finally {
                jobFinished(params, retry)
            }
        }.start()
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean = true
}
