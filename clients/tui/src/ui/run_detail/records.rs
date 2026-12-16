use crate::cell::{Line, Style, push_span, wrap_spans, wrap_text};
use crate::model::RunDetail;
use crate::theme::Role;
use crate::work::receipts::ReceiptView;

pub(crate) fn run_record_lines(detail: &RunDetail, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    for event in detail.events.iter().chain(detail.unmapped.iter()) {
        let seq = event
            .get("run_seq")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        let store = event
            .get("store_seq")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        let kind = event
            .get("type")
            .and_then(|value| value.as_str())
            .or_else(|| event.get("record_kind").and_then(|value| value.as_str()))
            .unwrap_or("record");
        let at = event
            .get("occurred_at")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let payload = event.get("payload").or_else(|| event.get("raw"));
        let payload_text = payload
            .map(|value| value.to_string())
            .unwrap_or_else(|| "null".to_string());
        let text = format!("run seq {seq} · store #{store} · {kind} · {at} · {payload_text}");
        let mut line = Line::new();
        push_span(&mut line, text, Style::new().fg(Role::Text));
        let wrapped = wrap_spans(&line, width);
        lines.extend(wrapped);
    }
    if lines.is_empty() {
        lines.push(
            wrap_text(
                "No records in this run detail.",
                width,
                Style::new().fg(Role::Secondary),
            )
            .into_iter()
            .next()
            .unwrap_or_default(),
        );
    }
    lines
}

pub(crate) fn receipt_record_lines(receipt: &ReceiptView, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let text = format!(
        "receipt_id {} · kind {} · outcome {} · source_form {} · approval_id {} · tool_call_id {} · command {} · target {} · recorded_at {} · trace {}",
        receipt.receipt_id,
        receipt.kind,
        receipt.outcome,
        receipt.source_form,
        receipt.approval_id.as_deref().unwrap_or("null"),
        receipt.tool_call_id,
        receipt.command.as_deref().unwrap_or("null"),
        receipt.target.as_deref().unwrap_or("null"),
        receipt.recorded_at,
        receipt.trace.label()
    );
    let mut line = Line::new();
    push_span(&mut line, text, Style::new().fg(Role::Text));
    lines.extend(wrap_spans(&line, width));
    if let Some(output) = &receipt.output {
        let mut heading = Line::new();
        push_span(
            &mut heading,
            if receipt.output_truncated {
                "output (truncated in record):"
            } else {
                "output:"
            },
            Style::new().fg(Role::Secondary).bold(),
        );
        lines.push(heading);
        for row in output.lines() {
            let mut line = Line::new();
            push_span(&mut line, row.to_string(), Style::new().fg(Role::Text));
            lines.extend(wrap_spans(&line, width).into_iter().take(6));
        }
    }
    lines
}
