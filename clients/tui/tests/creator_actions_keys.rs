//! Creator Studio queue keys and rendering: `a`/`v`/`x` on posts that already went
//! out explain instead of calling the daemon, filters and failure reasons are
//! visible, and a pre-flight refusal leads with its reasons.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::app::App;
use hutch_tui::events::InputEvent;
use hutch_tui::ui::render;
use hutch_tui::work::creator::{CreatorPane, CreatorQueueItem, CreatorSnapshot};

fn item(state: &str) -> CreatorQueueItem {
    CreatorQueueItem {
        plan_id: "p1".into(),
        campaign: "Launch".into(),
        item_id: "i1".into(),
        platform: "youtube_short".into(),
        state: state.into(),
        approval_state: "pending".into(),
        title: "Launch cut".into(),
        scheduled_for: "unscheduled".into(),
        media_path: "renders/a.mp4".into(),
        content_hash: String::new(),
        publish_mode: String::new(),
        failure: String::new(),
    }
}

fn notice(app: &App) -> String {
    app.notice.clone().unwrap_or_default()
}

fn key(app: &mut App, ch: char) {
    app.handle_input(InputEvent::Key(KeyEvent::new(
        KeyCode::Char(ch),
        KeyModifiers::NONE,
    )));
}

fn app_with(items: Vec<CreatorQueueItem>) -> App {
    let mut app = App::new(true);
    app.open_creator(Some(CreatorPane::Queue));
    app.apply_creator_snapshot(Ok(CreatorSnapshot {
        queue: items,
        ..CreatorSnapshot::default()
    }));
    app
}

fn screen(app: &App, w: usize, h: usize) -> String {
    let buf = render(app, w, h);
    (0..h)
        .map(|y| {
            (0..w)
                .filter_map(|x| buf.get(x, y).map(|c| c.ch))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn keys_on_a_published_post_explain_instead_of_calling_the_daemon() {
    let mut app = app_with(vec![item("published")]);
    key(&mut app, 'a');
    assert!(
        notice(&app).contains("already published"),
        "{}",
        notice(&app)
    );
    key(&mut app, 'x');
    assert!(
        notice(&app).contains("published posts cannot be cancelled"),
        "{}",
        notice(&app)
    );
}

#[test]
fn inbox_drafts_have_their_own_filter_and_are_not_counted_as_published() {
    let mut app = app_with(vec![
        item("published"),
        item("drafted_in_app"),
        item("publishing"),
        item("missed"),
        item("failed"),
    ]);
    let pick = |app: &mut App, name: &str| {
        while app.work.creator.state_filter_name() != name {
            key(app, 'f');
        }
        app.work
            .creator
            .filtered_queue()
            .iter()
            .map(|i| i.state.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(pick(&mut app, "published"), ["published"]);
    assert_eq!(pick(&mut app, "inbox_draft"), ["drafted_in_app"]);
    assert_eq!(pick(&mut app, "scheduled"), ["publishing"]);
    assert_eq!(pick(&mut app, "failed"), ["missed", "failed"]);
    assert!(screen(&app, 120, 40).contains("State [f]: failed"));
    pick(&mut app, "inbox_draft");
    assert!(screen(&app, 120, 40).contains("inbox draft"));
}

#[test]
fn a_failed_post_shows_why_and_a_tiktok_post_shows_its_delivery_mode() {
    let mut failed = item("failed");
    failed.failure = "reauth_required: TikTok needs you to sign in again".into();
    let mut tiktok = item("scheduled");
    tiktok.item_id = "i2".into();
    tiktok.platform = "tiktok_video".into();
    tiktok.publish_mode = "inbox".into();
    let mut app = app_with(vec![failed, tiktok]);
    let first = screen(&app, 120, 40);
    assert!(
        first.contains("reauth_required: TikTok needs you to sign in again"),
        "{first}"
    );
    key(&mut app, 'j');
    let second = screen(&app, 120, 40);
    assert!(
        second.contains("TT Video") && second.contains("inbox draft"),
        "{second}"
    );
    assert!(screen(&app, 80, 24).contains("CREATOR STUDIO"));
}

#[test]
fn a_pre_flight_refusal_leads_with_the_reasons_in_the_notice() {
    let mut app = app_with(vec![item("draft")]);
    app.apply_creator_action(Err(hutch_tui::model::Problem::new(
        0,
        "preflight_blocked",
        "blocked by pre-flight: Thumbnail: No thumbnail set",
    )));
    assert_eq!(
        notice(&app),
        "blocked by pre-flight: Thumbnail: No thumbnail set"
    );
    app.apply_creator_action(Err(hutch_tui::model::Problem::new(
        409,
        "invalid_state",
        "nope",
    )));
    assert!(
        notice(&app).starts_with("creator action failed: invalid_state"),
        "{}",
        notice(&app)
    );
}
