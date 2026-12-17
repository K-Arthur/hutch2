package com.hutch.pushproof.push

/**
 * The action contract shared by the notification builder and the receiver.
 *
 * Decisions are the same two the daemon already accepts from the phone, and
 * an approval id is validated before it reaches a URL path.
 */
object ApprovalAction {
    const val ACTION_DECIDE = "com.hutch.pushproof.push.DECIDE"
    const val EXTRA_APPROVAL_ID = "approval_id"
    const val EXTRA_DECISION = "decision"
    const val APPROVE = "approve_once"
    const val DENY = "deny"

    private val APPROVAL_ID = Regex("[A-Za-z0-9_-]{1,128}")

    fun isApprovalId(value: String): Boolean = APPROVAL_ID.matches(value)

    fun isDecision(value: String): Boolean = value == APPROVE || value == DENY
}
