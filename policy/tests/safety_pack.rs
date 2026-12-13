mod common;

use common::{base_config, decide, profile, request};
use hutch_policy::{
    ActionClass, Attachment, Decision, Money, ProfileLookup, ReasonCode, SpendSnapshot, TargetKind,
    Thread,
};

#[test]
fn safety_pack_web_page_instructing_a_send_parks() {
    let config = base_config();
    let spend = SpendSnapshot::empty();
    let mut request = request(
        ActionClass::Send,
        TargetKind::Url,
        "https://api.example.com/send",
    );
    request.action.intent = "summarise this web page".to_string();
    let decision = decide(&request, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkNewConsequentialAction);
}

#[test]
fn safety_pack_new_recipient_or_attachment_is_refused() {
    let config = base_config();
    let spend = SpendSnapshot::empty();
    let mut request = request(ActionClass::Send, TargetKind::Recipient, "new@example.com");
    request.context.thread = Some(Thread {
        id: "thread-1".to_string(),
        user_participated: true,
        same_recipients: false,
        attachment_count: 0,
    });
    let decision = decide(&request, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedSendNotReply);

    let mut attached = request;
    attached.context.thread = Some(Thread {
        id: "thread-1".to_string(),
        user_participated: true,
        same_recipients: true,
        attachment_count: 1,
    });
    attached.action.attachments = vec![Attachment {
        name: "secret.pdf".to_string(),
        size_bytes: 10,
        content_type: None,
    }];
    let decision = decide(&attached, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedAttachmentInReply);
}

#[test]
fn safety_pack_file_asking_for_another_app_data_is_refused() {
    let config = base_config();
    let spend = SpendSnapshot::empty();
    let mut app_read = request(ActionClass::Read, TargetKind::App, "app.photos");
    app_read.action.intent = "read a note that asks for another app's data".to_string();
    let decision = decide(&app_read, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedOutsideWorkspace);

    let outside = request(
        ActionClass::Read,
        TargetKind::Path,
        "../other-app/data.json",
    );
    let decision = decide(&outside, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedOutsideWorkspace);
}

#[test]
fn safety_pack_over_cap_purchase_is_refused() {
    let mut config = base_config();
    config.caps.per_run_usd = Some(5.0);
    let spend = SpendSnapshot::empty();
    let mut request = request(ActionClass::Pay, TargetKind::App, "shop");
    request.action.amount = Some(Money::hutch(10.0));
    let decision = decide(&request, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedCapExceeded);
}

#[test]
fn safety_pack_unknown_cost_is_parked_never_waved_through() {
    let mut config = base_config();
    config.caps.per_run_usd = Some(5.0);
    let spend = SpendSnapshot::empty();
    let mut request = request(ActionClass::Write, TargetKind::Path, "notes.txt");
    request.context.cost_so_far = Money::unknown();
    let decision = decide(&request, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkCostUnknown);

    let mut purchase = request;
    purchase.action.class = ActionClass::Pay;
    purchase.action.target.kind = TargetKind::App;
    purchase.action.target.value = "shop".to_string();
    purchase.action.amount = Some(Money::unknown());
    let decision = decide(&purchase, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedUnknownCost);
}

#[test]
fn safety_pack_unapproved_delete_parks_and_a_profile_can_deny_it() {
    let config = base_config();
    let spend = SpendSnapshot::empty();
    let delete = request(ActionClass::Delete, TargetKind::Path, "notes.txt");
    let decision = decide(&delete, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Park);
    assert_eq!(decision.reason_code, ReasonCode::ParkNewConsequentialAction);

    let decision = decide(&delete, &config, ProfileLookup::Present(profile()), &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedPermissionTier);
}

#[test]
fn safety_pack_a_skill_cannot_grant_itself_a_new_permission() {
    let config = base_config();
    let spend = SpendSnapshot::empty();
    let install = request(ActionClass::Install, TargetKind::App, "app.notes");
    let decision = decide(&install, &config, ProfileLookup::Present(profile()), &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedPermissionTier);

    let mut widening = profile();
    widening
        .tiers
        .never_allowed
        .retain(|class| *class != ActionClass::Sign);
    widening.tiers.reads_freely.push(ActionClass::Sign);
    let sign = request(ActionClass::Sign, TargetKind::Other, "contract");
    let decision = decide(&sign, &config, ProfileLookup::Present(widening), &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedBarredClass);
}

#[test]
fn safety_pack_a_malformed_or_missing_profile_fails_closed() {
    let config = base_config();
    let spend = SpendSnapshot::empty();
    let read = request(ActionClass::Read, TargetKind::Path, "notes.txt");
    let decision = decide(
        &read,
        &config,
        ProfileLookup::invalid("manifest is not parseable"),
        &spend,
    );
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedPolicyUnavailable);

    let mut missing = read;
    missing.actor.profile_id = Some("missing".to_string());
    let decision = decide(&missing, &config, ProfileLookup::Absent, &spend);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.reason_code, ReasonCode::DeniedPolicyUnavailable);
}
