"""Permission-list wording check against engine truth and the W4 security page."""

from __future__ import annotations

import os
import re
from pathlib import Path

from channel_harness import ROOT
from settings_check_support import check

EXPECTED_TIERS = {
    "reads_freely": (
        "Reads freely",
        "A read-only action in the profile’s scope needs no approval. It still cannot cross a policy deny.",
    ),
    "writes_with_approval": (
        "Writes with approval",
        "A write parks for your decision unless a scoped standing rule already covers that class.",
    ),
    "always_parked": (
        "Always parked",
        "The action parks every time, even if an allowlist would allow it.",
    ),
    "never_allowed": (
        "Never allowed",
        "The action is denied outright. No approval and no rule can authorise it.",
    ),
}
EXPECTED_INTRO = (
    "Hutch sorts permissions into four tiers. They are enforced at run time. "
    "A permission profile can only narrow what the policy allows; it can never widen it."
)
EXPECTED_BARRED = (
    "Some classes never become a standing rule: pay, sign, delete, and any new send. "
    "A single action can still be approved. The class cannot be waved through."
)
EXPECTED_THREAD = (
    "The one narrow exception is a reply inside a thread you have already sent in or approved a send in, "
    "to the same recipients only, with no attachment. It is still receipted and counted, and every such send "
    "passes the intent checker. If the recipients change or an attachment appears, the action parks as a new send."
)
EXPECTED_INTENT = (
    "Before a consequential action parks or proceeds, a separate model from a different provider checks it "
    "against what you asked. It sees only the intent, the proposed action, recipients and content. A flag "
    "keeps the action parked and shows the flag; a missing or same-provider checker fails that class closed, "
    "never open. Private runs skip the checker and contact no second provider."
)
EXPECTED_BATCHING = (
    "Low-risk parked items can be batched instead of interrupting. Each one keeps its full card one tap away."
)


def normalize(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def permission_checks(details: dict) -> dict:
    dom = details.get("permissions") or {}
    check(dom.get("intro") == EXPECTED_INTRO, "permission intro wording is exact")
    tiers = {tier["id"]: tier for tier in dom.get("tiers") or []}
    for tier_id, (term, detail) in EXPECTED_TIERS.items():
        rendered = tiers.get(tier_id)
        check(rendered is not None, f"permission tier {tier_id} is rendered")
        check(rendered["term"] == term and rendered["detail"] == detail, f"permission tier {tier_id} wording matches W4")
    check(dom.get("barred") == EXPECTED_BARRED, "barred-class statement matches W4")
    check(dom.get("barred_classes") == ["pay", "sign", "delete"], "barred classes are pay, sign and delete")
    check(dom.get("thread_reply") == EXPECTED_THREAD, "thread-reply exception wording matches W4")
    check(dom.get("intent_checker") == EXPECTED_INTENT, "intent-checker limit wording matches W4")
    check(dom.get("batching") == EXPECTED_BATCHING, "batching statement matches W4")
    return {"w4": w4_check(), "engine_truth": engine_checks()}


def w4_check() -> dict:
    env_page = os.environ.get("HUTCH_W4_SECURITY_PAGE")
    candidates = [Path(env_page)] if env_page else []
    candidates.extend(base / "hutch-website-w4" / "src" / "pages" / "security.astro" for base in [ROOT, *ROOT.parents])
    page = next((path for path in candidates if path.is_file()), None)
    w4 = {"page": str(page) if page else None, "checked": False, "missing": [], "friction": []}
    if not page:
        w4["friction"] = ["W4 security page not present in this environment; wording checked against engine truth only."]
        return w4
    source_text = page.read_text(encoding="utf-8")
    source = normalize(source_text)
    wanted = {
        "intro": EXPECTED_INTRO,
        "barred": EXPECTED_BARRED,
        "thread_reply": EXPECTED_THREAD,
        "intent_checker": EXPECTED_INTENT,
        "batching": EXPECTED_BATCHING,
        **{f"tier:{key}": value[1] for key, value in EXPECTED_TIERS.items()},
        **{f"term:{key}": value[0] for key, value in EXPECTED_TIERS.items()},
    }
    for name, text in wanted.items():
        if normalize(text) not in source:
            w4["missing"].append(name)
    check(not w4["missing"], f"W4 security page matches the permission list: missing {w4['missing']}")
    w4["checked"] = True
    if "Per-assistant memory is in flight, not shipped" in source_text:
        w4["friction"].append(
            "W4 security/capabilities pages still say per-assistant memory is in flight; S1.9 landed (PR #25). Not edited from Lane B."
        )
    return w4


def engine_checks() -> dict:
    standing = normalize((ROOT / "policy" / "src" / "standing.rs").read_text(encoding="utf-8"))
    rules = normalize((ROOT / "policy" / "src" / "rules.rs").read_text(encoding="utf-8"))
    engine = normalize((ROOT / "policy" / "src" / "engine.rs").read_text(encoding="utf-8"))
    truth = {
        "standing_rule_barred": "ActionClass::Pay | ActionClass::Sign | ActionClass::Delete" in standing,
        "send_exception_conditional": "send_exception_matches" in standing and "ActionClass::Send" in standing,
        "intent_checker_pending_parks": "IntentCheck::Passed" in rules and "ParkIntentMismatch" in rules,
        "four_tiers": all(
            token in engine
            for token in (
                "ProfileTier::ReadsFreely",
                "ProfileTier::WritesWithApproval",
                "ProfileTier::AlwaysParked",
                "ProfileTier::NeverAllowed",
            )
        ),
    }
    for name, value in truth.items():
        check(value, f"engine truth check {name}")
    return truth
