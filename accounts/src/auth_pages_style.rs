//! Shared server-rendered page layout and design tokens for the web accounts
//! service. Follows the Hutch palette: emerald is brand and primary action,
//! azure is keyboard focus, amber warns that a person must act, rose marks
//! failure, and every status pairs a shape with a word.

pub const STYLE: &str = r#":root { color-scheme: dark; --bg:#09090b; --panel:#101013; --raised:#16161a; --line:rgba(255,255,255,.09); --line-strong:rgba(255,255,255,.16); --text:#ededf0; --muted:#a3a3ae; --primary:#34d399; --ink:#052e21; --warn:#fbbf24; --danger:#fb7185; --focus:#38bdf8; }
* { box-sizing: border-box; }
body { margin:0; background:var(--bg); color:var(--text); font:15px/1.55 system-ui, sans-serif; }
main { max-width: 760px; margin: 0 auto; padding: 40px 24px 72px; }
h1 { font-size: 28px; line-height:1.2; margin: 0 0 6px; font-weight:600; }
h2 { font-size: 16px; margin: 0 0 4px; font-weight:600; }
h3 { font-size: 14px; margin: 14px 0 4px; font-weight:600; }
p { margin: 6px 0; }
.lead { color: var(--muted); margin: 0 0 22px; }
.muted { color: var(--muted); font-size: 13px; }
.card { background: var(--panel); border: 1px solid var(--line); border-radius: 10px; padding: 16px; margin: 14px 0; }
.card-head { display:flex; align-items:center; justify-content:space-between; gap:12px; margin-bottom:8px; }
.stack { display:grid; gap:10px; }
.row { display:flex; flex-wrap:wrap; align-items:center; gap:10px; }
.grow { flex:1 1 220px; }
form { display:grid; gap:10px; margin: 10px 0 0; }
form.inline { display:flex; flex-wrap:wrap; align-items:center; gap:8px; margin: 8px 0 0; }
label { display:grid; gap:5px; font-size: 13px; color: var(--muted); }
input, button, select { font: inherit; }
input { background:#060608; color:var(--text); border:1px solid var(--line); border-radius:8px; padding:9px 11px; min-height:38px; width:100%; }
input:focus-visible, button:focus-visible, a:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
button { border-radius:8px; padding:9px 13px; min-height:36px; font-weight:600; cursor:pointer; border:1px solid transparent; background:var(--primary); color:var(--ink); }
button.secondary { background:transparent; color:var(--text); border-color:var(--line-strong); }
button.danger { background:transparent; color:var(--danger); border-color:rgba(251,113,133,.45); }
button:hover { filter:brightness(1.08); }
a { color:var(--text); text-decoration-color:var(--line-strong); text-underline-offset:3px; }
a:hover { text-decoration-color:var(--focus); }
a.primary-link { color:var(--primary); text-decoration:none; font-weight:600; }
.error { border:1px solid rgba(251,113,133,.5); background:rgba(251,113,133,.08); padding:10px 12px; border-radius:8px; }
.notice { border:1px solid rgba(52,211,153,.4); background:rgba(52,211,153,.08); padding:10px 12px; border-radius:8px; }
.warn { border:1px solid rgba(251,191,36,.4); background:rgba(251,191,36,.08); padding:10px 12px; border-radius:8px; }
.state { display:inline-flex; align-items:center; gap:6px; font-size:13px; color:var(--muted); white-space:nowrap; }
.state::before { content:""; width:8px; height:8px; flex:none; }
.state.ok::before { background:var(--primary); border-radius:50%; }
.state.warn::before { background:var(--warn); border-radius:50%; }
.state.err::before { background:var(--danger); transform:rotate(45deg); }
.state.idle::before { border:1px solid var(--muted); border-radius:50%; }
pre, code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; }
pre { white-space: pre-wrap; background:#060608; border:1px solid var(--line); border-radius:8px; padding:12px; overflow-wrap:anywhere; }
code { background:#060608; border:1px solid var(--line); border-radius:4px; padding:1px 4px; overflow-wrap:anywhere; }
ul.list { list-style:none; margin:8px 0 0; padding:0; display:grid; gap:8px; }
ul.list li { border-top:1px solid var(--line); padding-top:8px; display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:10px; }
ul.codes { list-style:none; margin:8px 0 0; padding:0; display:grid; grid-template-columns:repeat(auto-fit,minmax(160px,1fr)); gap:6px; }
ul.codes li { background:#060608; border:1px solid var(--line); border-radius:6px; padding:6px 8px; font-family:ui-monospace,monospace; }
.table { width:100%; border-collapse:collapse; font-size:13px; }
.table th, .table td { text-align:left; padding:6px 4px; border-top:1px solid var(--line); vertical-align:top; }
.table th { color:var(--muted); font-weight:500; border-top:0; }
.footnote { color:var(--muted); font-size:12px; margin-top:6px; }
"#;

pub fn layout(title: &str, body: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<title>Hutch — {title}</title>
<style>{style}</style>
</head>
<body><main>{body}</main></body>
</html>"#,
        title = escape(title),
        style = STYLE,
        body = body
    )
}

pub fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub fn notice_html(message: Option<&str>) -> String {
    message
        .map(|text| format!("<p class=\"notice\" role=\"status\">{}</p>", escape(text)))
        .unwrap_or_default()
}

pub fn error_html(error: Option<&str>) -> String {
    error
        .map(|text| format!("<p class=\"error\" role=\"alert\">{}</p>", escape(text)))
        .unwrap_or_default()
}

/// Format a unix timestamp as UTC `YYYY-MM-DD HH:MM` without pulling in a date
/// library. Invalid or zero timestamps render as an em dash.
pub fn format_utc(ts: u64) -> String {
    if ts == 0 {
        return "—".to_string();
    }
    let days = (ts / 86_400) as i64;
    let seconds = ts % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        seconds / 3600,
        (seconds % 3600) / 60
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}
