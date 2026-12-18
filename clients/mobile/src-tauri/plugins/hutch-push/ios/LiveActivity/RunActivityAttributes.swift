import ActivityKit
import Foundation

/// Content-free attributes for one active run's Live Activity.
///
/// Only an HMAC-keyed run reference and a start time are static. The dynamic
/// content state carries generic state words, cost numbers, times and optional
/// HMAC approval reference. Prompts, replies, bot names and approval details
/// never enter this type or any Live Activity update.
struct RunActivityAttributes: ActivityAttributes {
    public struct ContentState: Codable, Hashable {
        var status: String
        var costKnown: Bool
        var costUsd: Double?
        var approvalRef: String?
        var updatedAt: Date
        var lastSyncedAt: Date
        var stale: Bool
    }

    var runRef: String
    var startedAt: Date

    static let validStatuses: Set<String> = ["working", "needs_you"]

    static func isValid(_ ref: String) -> Bool {
        ref.range(of: "^hrun_[0-9a-f]{64}$", options: .regularExpression) != nil
    }

    static func isValidApprovalRef(_ ref: String?) -> Bool {
        guard let ref = ref else { return true }
        return ref.range(of: "^hapv_[0-9a-f]{64}$", options: .regularExpression) != nil
    }
}
