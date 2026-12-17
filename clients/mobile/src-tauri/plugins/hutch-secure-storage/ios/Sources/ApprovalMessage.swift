import Foundation

enum ApprovalMessageError: Error, LocalizedError {
    case malformed(String)

    var errorDescription: String? {
        switch self {
        case .malformed(let message):
            return message
        }
    }
}

struct ApprovalFields {
    let approvalId: String
    let decision: String
    let deviceId: String
    let timestamp: String
    let nonce: String
}

/// The only message shape the iOS device key will sign.
///
/// Mirrors the Android and Rust validation rules: the canonical
/// `hutch-approval-v1` message is rebuilt from structured fields and any
/// caller-supplied message must match it exactly.
enum ApprovalMessage {
    private static let prefix = "hutch-approval-v1"

    static func isValidApprovalId(_ value: String) -> Bool {
        return identifier(value, min: 1, max: 128)
    }

    static func isValidDecision(_ value: String) -> Bool {
        return value == "approve_once" || value == "approve_class" || value == "deny"
    }

    static func isValidDeviceId(_ value: String) -> Bool {
        return identifier(value, min: 1, max: 80)
    }

    static func isValidTimestamp(_ value: String) -> Bool {
        let bytes = Array(value.utf8)
        return !bytes.isEmpty && bytes.count <= 20 && bytes.allSatisfy { $0 >= 48 && $0 <= 57 }
    }

    static func isValidNonce(_ value: String) -> Bool {
        return identifier(value, min: 16, max: 128)
    }

    static func isValidSlot(_ value: String) -> Bool {
        let bytes = Array(value.utf8)
        if bytes.isEmpty || bytes.count > 64 { return false }
        return bytes.allSatisfy { byte in
            (byte >= 97 && byte <= 122) || (byte >= 48 && byte <= 57) || byte == 45 || byte == 95
        }
    }

    static func isValidCredentialValue(_ value: String) -> Bool {
        let bytes = Array(value.utf8)
        return !bytes.isEmpty && bytes.count <= 4096 && !bytes.contains(0)
    }

    static func build(_ fields: ApprovalFields) throws -> String {
        guard isValidApprovalId(fields.approvalId) else {
            throw ApprovalMessageError.malformed("the approval id is malformed")
        }
        guard isValidDecision(fields.decision) else {
            throw ApprovalMessageError.malformed(
                "the phone decision is not one of approve_once, approve_class or deny"
            )
        }
        guard isValidDeviceId(fields.deviceId) else {
            throw ApprovalMessageError.malformed("the device id is malformed")
        }
        guard isValidTimestamp(fields.timestamp) else {
            throw ApprovalMessageError.malformed("the timestamp is malformed")
        }
        guard isValidNonce(fields.nonce) else {
            throw ApprovalMessageError.malformed("the decision nonce is malformed")
        }
        return [
            prefix,
            fields.approvalId,
            fields.decision,
            fields.deviceId,
            fields.timestamp,
            fields.nonce,
        ].joined(separator: "\n")
    }

    static func parse(_ message: String) throws -> ApprovalFields {
        let parts = message.components(separatedBy: "\n")
        guard parts.count == 6, parts[0] == prefix else {
            throw ApprovalMessageError.malformed("refusing to sign a non-canonical approval message")
        }
        let fields = ApprovalFields(
            approvalId: parts[1],
            decision: parts[2],
            deviceId: parts[3],
            timestamp: parts[4],
            nonce: parts[5]
        )
        _ = try build(fields)
        return fields
    }

    private static func identifier(_ value: String, min: Int, max: Int) -> Bool {
        let bytes = Array(value.utf8)
        if bytes.count < min || bytes.count > max { return false }
        return bytes.allSatisfy { byte in
            (byte >= 65 && byte <= 90) || (byte >= 97 && byte <= 122)
                || (byte >= 48 && byte <= 57) || byte == 45 || byte == 95
        }
    }
}
