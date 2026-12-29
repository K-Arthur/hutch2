//! Editing an agent's job line, instructions and delegates from the terminal
//! (design screens 66 and 67): the editor loads the agent fresh, saves only
//! what changed in one keyed PATCH, keeps edits when the daemon refuses, and
//! asks once before throwing unsaved edits away.
mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::abc::editor::EditorPart;
use hutch_tui::abc::model::AgentRow;
use hutch_tui::abc::{AbcCommand, AbcEvent};
use hutch_tui::app::{App, Screen};
use hutch_tui::events::AppEvent;
use hutch_tui::model::Problem;
use support::abc::*;
use support::t3::{bot_view, drain, press, press_mod, type_text, wired};
use support::*;

fn scout() -> AgentRow {
    let mut row = agent("scout", "Scout");
    row.job_description = "Plans trips".into();
    row.persona = Some("You plan trips.\nAsk before booking.".into());
    row.delegates = vec!["ledger".into()];
    row.tools = Some(vec!["file.read".into(), "web.fetch".into()]);
    row
}

fn with_tools(id: &str, name: &str, tools: &[&str]) -> AgentRow {
    let mut row = agent(id, name);
    row.tools = Some(tools.iter().map(|tool| (*tool).to_string()).collect());
    row
}

/// The roster with Scout selected and its editor open and loaded.
fn open_editor() -> (
    App,
    std::sync::mpsc::Receiver<hutch_tui::events::WorkerCommand>,
) {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(120, 40);
    app.bots = vec![
        app.main_bot.clone().unwrap(),
        bot_view("scout", "Scout", "Hopper Hare", true),
    ];
    app.work.abc.agents = vec![
        scout(),
        with_tools("ledger", "Ledger", &["file.read"]),
        with_tools("keeper", "Keeper", &["file.read", "web.fetch"]),
        with_tools("wide", "Wide", &["file.read", "shell.run"]),
        with_tools("extra", "Extra", &[]),
    ];
    app.open_assistants(None);
    press(&mut app, KeyCode::Down);
    drain(&rx);
    press(&mut app, KeyCode::Char('e'));
    let sent = abc(&rx);
    assert!(
        matches!(sent.as_slice(), [AbcCommand::LoadAgent { id }] if id == "scout"),
        "{sent:?}"
    );
    assert_eq!(app.screen, Screen::AgentInstructions);
    app.update(AppEvent::Abc(AbcEvent::AgentLoaded(Ok(scout()))));
    (app, rx)
}

/// Selects the delegate choice `id` and presses space on it.
fn pick(app: &mut App, id: &str) {
    let editor = app.work.abc.editor.as_ref().unwrap();
    let at = editor
        .choices(&app.work.abc.agents)
        .iter()
        .position(|choice| choice.id == id)
        .expect(id);
    app.work.abc.editor.as_mut().unwrap().selected = at;
    press(app, KeyCode::Char(' '));
}

fn editor_error(app: &App) -> String {
    let editor = app.work.abc.editor.as_ref().unwrap();
    editor.error.clone().unwrap_or_default()
}

fn delegates(app: &App) -> Vec<String> {
    app.work.abc.editor.as_ref().unwrap().delegates.clone()
}

fn save(app: &mut App) {
    press_mod(app, KeyCode::Char('s'), KeyModifiers::CONTROL);
}

#[test]
fn e_on_the_roster_loads_the_agent_fresh_and_shows_its_instructions() {
    let (app, _rx) = open_editor();
    let frame = screen_text(&app, 120, 40);
    assert!(
        frame.contains("Assistants › Scout · instructions"),
        "{frame}"
    );
    assert!(frame.contains("You plan trips."), "{frame}");
    assert!(frame.contains("Ask before booking."), "{frame}");
    assert!(frame.contains("Plans trips"), "{frame}");
    assert!(frame.contains("DELEGATES TO"), "{frame}");
    let editor = app.work.abc.editor.as_ref().expect("editor");
    assert_eq!(editor.part, EditorPart::Instructions);
    assert!(!editor.dirty());
}

#[test]
fn a_save_sends_only_what_changed_in_one_keyed_patch() {
    let (mut app, rx) = open_editor();
    press_mod(&mut app, KeyCode::End, KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "Answer briefly.");
    let frame = screen_text(&app, 120, 40);
    assert!(frame.contains("unsaved changes"), "{frame}");
    save(&mut app);
    let sent = abc(&rx);
    let [AbcCommand::SaveAgent { id, body, key }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(id, "scout");
    assert!(key.len() >= 8);
    assert_eq!(
        body,
        &serde_json::json!({ "persona": "You plan trips.\nAsk before booking.\nAnswer briefly." })
    );
    let mut saved = scout();
    saved.persona = Some("You plan trips.\nAsk before booking.\nAnswer briefly.".into());
    app.update(AppEvent::Abc(AbcEvent::AgentSaved(Ok(saved))));
    assert_eq!(app.screen, Screen::Assistants);
    assert!(app.work.abc.editor.is_none());
    assert!(app.notice.as_deref().unwrap_or("").contains("Scout saved"));
}

#[test]
fn the_job_line_edits_on_its_own_and_enter_does_not_add_a_line() {
    let (mut app, rx) = open_editor();
    press(&mut app, KeyCode::BackTab);
    assert_eq!(app.work.abc.editor.as_ref().unwrap().part, EditorPart::Job);
    for _ in 0.."trips".len() {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "errands");
    press(&mut app, KeyCode::Enter);
    let sent = abc(&rx);
    let [AbcCommand::SaveAgent { body, .. }] = sent.as_slice() else {
        panic!("enter on the job line saves: {sent:?}");
    };
    assert_eq!(
        body,
        &serde_json::json!({ "job_description": "Plans errands" })
    );
}

#[test]
fn delegates_are_up_to_three_never_wider_never_itself() {
    let (mut app, rx) = open_editor();
    press(&mut app, KeyCode::Tab);
    let editor = app.work.abc.editor.as_ref().unwrap();
    assert_eq!(editor.part, EditorPart::Delegates);
    let ids: Vec<_> = editor
        .choices(&app.work.abc.agents)
        .iter()
        .map(|c| c.id.clone())
        .collect();
    assert!(
        !ids.contains(&"scout".to_string()),
        "an agent never delegates to itself"
    );
    let frame = screen_text(&app, 120, 40);
    assert!(
        frame.contains("can use shell.run, which Scout cannot"),
        "{frame}"
    );
    // ledger is already picked; add keeper and extra, then try wide and a fourth.
    pick(&mut app, "wide");
    assert!(editor_error(&app).contains("shell.run"));
    pick(&mut app, "keeper");
    pick(&mut app, "extra");
    assert_eq!(delegates(&app), ["ledger", "keeper", "extra"]);
    pick(&mut app, "ledger");
    pick(&mut app, "ledger");
    pick(&mut app, "wide");
    assert_eq!(delegates(&app), ["keeper", "extra", "ledger"]);
    save(&mut app);
    let sent = abc(&rx);
    let [AbcCommand::SaveAgent { body, .. }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(
        body,
        &serde_json::json!({ "delegates": ["keeper", "extra", "ledger"] })
    );
}

#[test]
fn a_fourth_delegate_is_refused_before_it_is_sent() {
    let (mut app, _rx) = open_editor();
    press(&mut app, KeyCode::Tab);
    {
        let editor = app.work.abc.editor.as_mut().unwrap();
        editor.delegates = vec!["ledger".into(), "keeper".into(), "extra".into()];
    }
    let at = app
        .work
        .abc
        .editor
        .as_ref()
        .unwrap()
        .choices(&app.work.abc.agents)
        .iter()
        .position(|choice| choice.id == "wide")
        .unwrap();
    app.work
        .abc
        .agents
        .iter_mut()
        .find(|a| a.id == "wide")
        .unwrap()
        .tools = Some(vec![]);
    app.work.abc.editor.as_mut().unwrap().selected = at;
    press(&mut app, KeyCode::Char(' '));
    let editor = app.work.abc.editor.as_ref().unwrap();
    assert_eq!(editor.delegates.len(), 3);
    assert!(editor.error.as_deref().unwrap_or("").contains("at most 3"));
}

#[test]
fn a_refused_save_keeps_the_edits_and_shows_the_daemons_reason() {
    let (mut app, rx) = open_editor();
    type_text(&mut app, "!");
    save(&mut app);
    drain(&rx);
    app.update(AppEvent::Abc(AbcEvent::AgentSaved(Err(Problem::new(
        409,
        "delegate_archived",
        "agent ledger is archived",
    )))));
    assert_eq!(app.screen, Screen::AgentInstructions);
    let editor = app.work.abc.editor.as_ref().unwrap();
    assert!(editor.dirty());
    let frame = screen_text(&app, 120, 40);
    assert!(
        frame.contains("Not saved: agent ledger is archived"),
        "{frame}"
    );
}

#[test]
fn esc_with_unsaved_edits_asks_once_then_discards_without_a_request() {
    let (mut app, rx) = open_editor();
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::AgentInstructions);
    let frame = screen_text(&app, 120, 40);
    assert!(frame.contains("esc again to discard them"), "{frame}");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Assistants);
    assert!(app.work.abc.editor.is_none());
    assert!(abc(&rx).is_empty());
}

#[test]
fn nothing_to_save_sends_nothing_and_a_load_failure_says_why() {
    let (mut app, rx) = open_editor();
    save(&mut app);
    assert!(abc(&rx).is_empty());
    assert!(
        app.work
            .abc
            .editor
            .as_ref()
            .unwrap()
            .error
            .as_deref()
            .unwrap_or("")
            .contains("nothing changed")
    );
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('e'));
    drain(&rx);
    app.update(AppEvent::Abc(AbcEvent::AgentLoaded(Err(Problem::new(
        404,
        "unknown_bot",
        "unknown bot scout",
    )))));
    let frame = screen_text(&app, 120, 40);
    assert!(frame.contains("unknown bot scout"), "{frame}");
    type_text(&mut app, "typed before load");
    save(&mut app);
    assert!(
        abc(&rx).is_empty(),
        "an editor that never loaded cannot save"
    );
}

#[test]
fn the_editor_draws_a_clean_frame_large_and_compact() {
    let (mut app, _rx) = open_editor();
    for (width, height) in [(120, 40), (100, 30), (80, 24)] {
        app.set_viewport(width, height);
        screen_text(&app, width, height);
    }
    press(&mut app, KeyCode::Tab);
    screen_text(&app, 80, 24);
}

#[test]
fn the_main_agent_without_a_config_reads_as_empty_instructions() {
    let row: AgentRow = serde_json::from_value(serde_json::json!({
        "id": "default", "name": "Hutch", "persona": null, "tools": null,
        "job_description": "Hutch's main assistant", "state": "active"
    }))
    .expect("a null persona still decodes");
    let mut editor = hutch_tui::abc::editor::AgentEditor::loading("default");
    editor.load(row);
    assert_eq!(editor.persona.content, "");
    assert!(!editor.dirty());
}
