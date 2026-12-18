import ActivityKit
import Foundation

/// Starts, updates and ends the content-free Live Activity for one run.
///
/// This controller runs in the app process and is the local update source on
/// iOS. Push-to-update requires APNs and a daemon sender, which do not exist
/// yet; until a Mac and that daemon work land, the app-process update path is
/// the only one, and stale content is shown honestly.
@available(iOS 16.1, *)
final class RunLiveActivityController {
    static let shared = RunLiveActivityController()

    private init() {}

    func start(runRef: String, startedAt: Date = Date()) throws {
        guard RunActivityAttributes.isValid(runRef) else { return }
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        let attributes = RunActivityAttributes(runRef: runRef, startedAt: startedAt)
        let state = RunActivityAttributes.ContentState(
            status: "working",
            costKnown: false,
            costUsd: nil,
            approvalRef: nil,
            updatedAt: Date(),
            lastSyncedAt: Date(),
            stale: false
        )
        let content = ActivityContent(state: state, staleDate: Date().addingTimeInterval(120))
        _ = try Activity<RunActivityAttributes>.request(
            attributes: attributes,
            content: content,
            pushType: nil
        )
    }

    func update(
        status: String,
        costKnown: Bool,
        costUsd: Double?,
        approvalRef: String?,
        stale: Bool
    ) async {
        guard RunActivityAttributes.validStatuses.contains(status) else { return }
        guard RunActivityAttributes.isValidApprovalRef(approvalRef) else { return }
        let now = Date()
        for activity in Activity<RunActivityAttributes>.activities {
            let previous = activity.content.state
            let state = RunActivityAttributes.ContentState(
                status: status,
                costKnown: costKnown && costUsd != nil,
                costUsd: costKnown ? costUsd : nil,
                approvalRef: approvalRef,
                updatedAt: now,
                lastSyncedAt: stale ? previous.lastSyncedAt : now,
                stale: stale
            )
            let content = ActivityContent(
                state: state,
                staleDate: stale ? now : now.addingTimeInterval(120)
            )
            await activity.update(content)
        }
    }

    func end() async {
        for activity in Activity<RunActivityAttributes>.activities {
            await activity.end(nil, dismissalPolicy: .immediate)
        }
    }

    func clear() {
        SurfaceRefs.shared.clear()
    }
}
