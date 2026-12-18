import ActivityKit
import SwiftUI
import WidgetKit

/// The Swift widget view for the content-free run Live Activity.
///
/// It renders only a generic state word, cost so far or "Cost unknown", and a
/// time or honest stale line. Tapping opens the app, which resolves the active
/// activity's HMAC run reference inside the app process.
@available(iOS 16.1, *)
@main
struct RunLiveActivityWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: RunActivityAttributes.self) { context in
            RunLockScreenView(state: context.state)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Text("Hutch").font(.caption.bold())
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Text(RunSurfaceText.status(context.state.status)).font(.caption.bold())
                }
                DynamicIslandExpandedRegion(.bottom) {
                    RunStatusLine(state: context.state)
                }
            } compactLeading: {
                Image(systemName: "circle.dotted")
            } compactTrailing: {
                Text(RunSurfaceText.shortStatus(context.state.status))
            } minimal: {
                Image(systemName: "circle.dotted")
            }
        }
    }
}

@available(iOS 16.1, *)
private struct RunLockScreenView: View {
    let state: RunActivityAttributes.ContentState

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Hutch").font(.caption.bold())
            Text("Run status").font(.headline)
            RunStatusLine(state: state)
        }
        .padding()
    }
}

@available(iOS 16.1, *)
private struct RunStatusLine: View {
    let state: RunActivityAttributes.ContentState

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(RunSurfaceText.status(state.status))
                .font(.subheadline.bold())
            if state.status == "needs_you" {
                Text("Waiting for your approval").font(.caption)
            }
            Text(RunSurfaceText.costLine(state)).font(.caption)
            Text(RunSurfaceText.freshness(state)).font(.caption2)
        }
    }
}

enum RunSurfaceText {
    static func status(_ value: String) -> String {
        value == "needs_you" ? "Needs you" : "Working"
    }

    static func shortStatus(_ value: String) -> String {
        value == "needs_you" ? "Needs you" : "Working"
    }

    static func costLine(_ state: RunActivityAttributes.ContentState) -> String {
        guard state.costKnown, let amount = state.costUsd, amount.isFinite else {
            return "Cost unknown"
        }
        let text = amount < 0.01 ? String(format: "$%.4f", amount) : String(format: "$%.2f", amount)
        return "Cost so far \(text)"
    }

    static func freshness(_ state: RunActivityAttributes.ContentState) -> String {
        let time = timeString(state.stale ? state.lastSyncedAt : state.updatedAt)
        return state.stale ? "Last synced \(time) · actions wait" : "Updated \(time)"
    }

    private static func timeString(_ date: Date) -> String {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm"
        return formatter.string(from: date)
    }
}
