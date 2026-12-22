package com.hutch.pushproof.push

import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage

/**
 * The app's FCM message handler, woken by the Firebase SDK in any app state.
 *
 * Only Hutch approval data messages are turned into notifications; anything
 * else is ignored. The approval id is validated before it becomes a
 * notification tag and a decision path.
 */
class HutchFirebaseMessagingService : FirebaseMessagingService() {
    override fun onMessageReceived(message: RemoteMessage) {
        val data = message.data
        if (data["kind"] == "hutch_relay") {
            handleRelay(data["body"].orEmpty())
            return
        }
        if (data["kind"] != "hutch_approval") return
        val approvalId = data["approval_id"].orEmpty()
        if (!ApprovalAction.isApprovalId(approvalId)) return
        val title = message.notification?.title
            ?: "Hutch: ${data["bot_id"] ?: "approval"} needs approval"
        val body = message.notification?.body
            ?: listOfNotNull(data["action_class"], data["summary"]).joinToString(": ")
        ApprovalNotifications.show(this, approvalId, title, body)
        SurfaceRefresh.schedule(this)
    }

    /**
     * Relay pushes carry only ciphertext. On decryption failure show the
     * fixed generic fallback and nothing else; on success show counts and
     * times only, mark enrolment verified, and wake the direct fetch.
     */
    private fun handleRelay(encoded: String) {
        val payload = if (encoded.isEmpty()) null else RelayCrypto.decryptPayload(this, encoded)
        if (payload == null) {
            ApprovalNotifications.showGeneric(this)
            return
        }
        ApprovalNotifications.showRelay(this, payload)
        RelayEnrolment.confirmVerified(this)
        SurfaceRefresh.schedule(this)
    }
}
