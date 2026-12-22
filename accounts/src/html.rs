//! The web checkout page and account page. One screen carries the price pair,
//! the trial terms and the lapse sentence in plain words.

use crate::plans::{self, Plan};

pub fn checkout_page() -> String {
    let plan_cards = plans::plans()
        .into_iter()
        .map(plan_card)
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Hutch — Relay + Sync checkout</title>
<style>
:root {{ color-scheme: dark; --bg:#09090b; --panel:#101013; --line:rgba(255,255,255,.09); --text:#ededf0; --muted:#a3a3ae; --primary:#34d399; --ink:#052e21; --warn:#fbbf24; }}
* {{ box-sizing: border-box; }}
body {{ margin:0; background:var(--bg); color:var(--text); font:15px/1.5 system-ui, sans-serif; }}
main {{ max-width: 980px; margin: 0 auto; padding: 40px 24px 64px; }}
h1 {{ font-size: 30px; margin: 0 0 8px; }}
.lead {{ color: var(--muted); margin: 0 0 28px; max-width: 760px; }}
.grid {{ display:grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 12px; }}
.card {{ background:var(--panel); border:1px solid var(--line); border-radius:10px; padding:16px; }}
.card h2 {{ font-size:15px; margin:0 0 6px; }}
.price {{ font-size:22px; font-weight:600; margin: 6px 0; }}
.muted {{ color: var(--muted); font-size:13px; }}
.lapse {{ margin: 24px 0; padding:14px 16px; border:1px solid rgba(251,191,36,.34); background:rgba(251,191,36,.08); border-radius:10px; }}
form {{ display:flex; gap:8px; flex-wrap:wrap; margin-top: 20px; }}
input {{ background:#060608; color:var(--text); border:1px solid var(--line); border-radius:8px; padding:10px 12px; min-width:240px; }}
button {{ background:var(--primary); color:var(--ink); border:0; border-radius:8px; padding:10px 14px; font-weight:600; cursor:pointer; }}
</style>
</head>
<body>
<main data-checkout-page>
  <h1>Relay + Sync</h1>
  <p class="lead">Relay and Sync is one product: $9 a month or $90 a year, household-inclusive for up to 3 computers and 5 phones. Encrypted sync of settings, assistant configs, skill library and encrypted transcript index is included.</p>
  <div class="grid">
    {plan_cards}
  </div>
  <div class="lapse" data-lapse-terms>
    <strong>When you pay, and when you stop.</strong>
    <p>{lapse}</p>
    <p class="muted">{lan}</p>
  </div>
  <p class="muted">30-day trial with no card: the trial auto-stops at day 30 and never auto-charges. Student relay is $4.99 a month, with annual re-verification. Founder lifetime relay is $149 once, relay only, capped at 500 buyers, with a minimum 3-year guarantee and pro-rata refund if the relay service closes earlier. Supporter is a voluntary $3 to $5 a month tier with no features attached. Referral: give a month, get a month, up to 6 earned months a year.</p>
  <form method="POST" action="/web/signup">
    <input type="email" name="email" placeholder="you@example.com" required aria-label="Email">
    <button type="submit">Create account and choose a plan</button>
  </form>
</main>
</body>
</html>"#,
        plan_cards = plan_cards,
        lapse = plans::LAPSE_SENTENCE,
        lan = plans::FREE_LAN_SENTENCE
    )
}

fn plan_card(plan: Plan) -> String {
    let action = if plan.id == "founder_lifetime" {
        "Buy Founder once"
    } else if plan.id == "supporter_monthly" {
        "Support Hutch"
    } else {
        "Subscribe"
    };
    format!(
        r#"<section class="card" data-plan="{id}">
      <h2>{name}</h2>
      <div class="price">{price}</div>
      <div class="muted">{details}</div>
      <div class="muted">{action} through Stripe-hosted test checkout.</div>
    </section>"#,
        id = plan.id,
        name = plan.name,
        price = plan.price_label,
        details = plan.details,
        action = action
    )
}

pub fn account_page(account_id: &str, email: &str, token: &str, entitlement_json: &str) -> String {
    let plans_html = plans::plans()
        .into_iter()
        .map(|plan| {
            let label = if plan.id == "supporter_monthly" {
                format!("{} (${} to ${} a month)", plan.name, 3, 5)
            } else {
                format!("{} — {}", plan.name, plan.price_label)
            };
            format!(
                r#"<form method="POST" action="/web/checkout">
          <input type="hidden" name="account_id" value="{id}">
          <input type="hidden" name="token" value="{token}">
          <input type="hidden" name="plan" value="{plan_id}">
          <button type="submit">{label}</button>
        </form>"#,
                id = escape(account_id),
                token = escape(token),
                plan_id = plan.id,
                label = escape(&label)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Hutch account</title></head>
<body data-account-page>
  <h1>Your Hutch account</h1>
  <p data-account-email>{email}</p>
  <p data-lapse-terms>{lapse}</p>
  <pre data-entitlement>{entitlement}</pre>
  <h2>Choose a plan</h2>
  {plans_html}
  <form method="POST" action="/web/trial">
    <input type="hidden" name="account_id" value="{id}">
    <input type="hidden" name="token" value="{token}">
    <button type="submit">Start the 30-day trial, no card</button>
  </form>
</body>
</html>"#,
        email = escape(email),
        lapse = plans::LAPSE_SENTENCE,
        entitlement = escape(entitlement_json),
        plans_html = plans_html,
        id = escape(account_id),
        token = escape(token)
    )
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn form_pairs(query: &str, body: &str) -> Vec<(String, String)> {
    let source = if body.is_empty() { query } else { body };
    source
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            (
                crate::stripe::url_decode(key),
                crate::stripe::url_decode(value),
            )
        })
        .collect()
}
