package com.hutch.pushproof.push

/**
 * The action contract shared by the notification builder and the receiver.
 *
 * Decisions are the same ones the daemon accepts from the phone; the
 * notification actions still offer only Approve (once) and Deny, while the
 * in-app sheet may also use approve_class when the daemon offers it. An
 * approval id is validated before it reaches a URL path or intent extra.
 */
object ApprovalAction {
    const val ACTION_DECIDE = "com.hutch.pushproof.push.DECIDE"
    const val EXTRA_APPROVAL_ID = "approval_id"
    const val EXTRA_DECISION = "decision"
    const val APPROVE = "approve_once"
    const val APPROVE_CLASS = "approve_class"
    const val DENY = "deny"
    const val ACTION_OPEN_APPROVAL = "com.hutch.pushproof.push.OPEN_APPROVAL"

    private val APPROVAL_ID = Regex("[A-Za-z0-9_-]{1,128}")

    fun isApprovalId(value: String): Boolean = APPROVAL_ID.matches(value)

    fun isDecision(value: String): Boolean =
        value == APPROVE || value == APPROVE_CLASS || value == DENY
}
