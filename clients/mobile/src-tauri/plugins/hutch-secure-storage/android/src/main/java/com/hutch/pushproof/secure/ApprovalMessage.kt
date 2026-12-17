package com.hutch.pushproof.secure

/**
 * The only message shape the device key will sign.
 *
 * Approval ids, decisions, device ids, timestamps and nonces follow the same
 * rules as S3.2's daemon verification. Callers cannot pass a raw blob to the
 * signing surface: the canonical message is rebuilt here from structured
 * fields and parsed messages are accepted only when they match exactly.
 */
object ApprovalMessage {
    private const val PREFIX = "hutch-approval-v1"
    private val APPROVAL_ID = Regex("[A-Za-z0-9_-]{1,128}")
    private val DEVICE_ID = Regex("[A-Za-z0-9_-]{1,80}")
    private val TIMESTAMP = Regex("[0-9]{1,20}")
    private val NONCE = Regex("[A-Za-z0-9_-]{16,128}")

    fun isValidApprovalId(value: String): Boolean = APPROVAL_ID.matches(value)

    fun isValidDecision(value: String): Boolean =
        value == "approve_once" || value == "approve_class" || value == "deny"

    fun isValidDeviceId(value: String): Boolean = DEVICE_ID.matches(value)

    fun isValidTimestamp(value: String): Boolean = TIMESTAMP.matches(value)

    fun isValidNonce(value: String): Boolean = NONCE.matches(value)

    fun build(
        approvalId: String,
        decision: String,
        deviceId: String,
        timestamp: String,
        nonce: String,
    ): String {
        require(isValidApprovalId(approvalId)) { "the approval id is malformed" }
        require(isValidDecision(decision)) {
            "the phone decision is not one of approve_once, approve_class or deny"
        }
        require(isValidDeviceId(deviceId)) { "the device id is malformed" }
        require(isValidTimestamp(timestamp)) { "the timestamp is malformed" }
        require(isValidNonce(nonce)) { "the decision nonce is malformed" }
        return listOf(PREFIX, approvalId, decision, deviceId, timestamp, nonce).joinToString("\n")
    }

    fun parse(message: String): List<String>? {
        val parts = message.split("\n")
        if (parts.size != 6 || parts[0] != PREFIX) return null
        val fields = parts.drop(1)
        if (!isValidApprovalId(fields[0])) return null
        if (!isValidDecision(fields[1])) return null
        if (!isValidDeviceId(fields[2])) return null
        if (!isValidTimestamp(fields[3])) return null
        if (!isValidNonce(fields[4])) return null
        return fields
    }
}
