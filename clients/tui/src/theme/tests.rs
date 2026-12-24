use super::*;

#[test]
fn every_theme_passes_the_measured_contrast_bar() {
    let all = themes();
    assert_eq!(all.len(), 18);
    for theme in &all {
        for role in Role::ALL {
            let _ = theme.color(role);
        }
        assert!(
            theme.passes_contrast_bar(),
            "{} fails the contrast bar",
            theme.name
        );
    }
}

#[test]
fn a_focused_rail_is_visible_against_the_selection_fill_in_every_theme() {
    for theme in &themes() {
        let role = theme.focus_rail_role();
        assert!(
            theme.contrast_ratio(role, Role::Selection) >= 3.0,
            "{}: {role:?} on Selection is {:.2}",
            theme.name,
            theme.contrast_ratio(role, Role::Selection)
        );
    }
    let nord = themes()
        .into_iter()
        .find(|t| t.name == "Nord")
        .expect("Nord");
    assert_eq!(
        nord.focus_rail_role(),
        Role::Primary,
        "Nord's Focus is too weak"
    );
}

#[test]
fn theme_names_and_corrected_values_match_the_contract() {
    let names: Vec<&str> = themes().iter().map(|theme| theme.name).collect();
    assert_eq!(
        names,
        vec![
            "Hutch Dark",
            "Hutch Light",
            "Dracula",
            "Nord",
            "Gruvbox Dark",
            "Solarized Dark",
            "Tokyo Night",
            "Catppuccin Mocha",
            "One Dark",
            "Monokai",
            "Ayu Dark",
            "Rose Pine",
            "Kanagawa",
            "Everforest Dark",
            "GitHub Dark",
            "Night Owl",
            "Palenight",
            "Synthwave 84",
        ]
    );
    let index = theme_index("dracula").expect("case-insensitive lookup");
    assert_eq!(themes()[index].name, "Dracula");
    assert_eq!(themes()[0].appearance(), "dark");
    assert_eq!(themes()[1].appearance(), "light");
}

#[test]
fn no_color_and_monochrome_terminals_disable_colour() {
    assert!(!color_enabled(Some("1"), Some("xterm-256color")));
    assert!(!color_enabled(None, Some("dumb")));
    assert!(!color_enabled(None, Some("vt100")));
    assert!(!color_enabled(None, Some("xterm-mono")));
    assert!(!color_enabled(None, None));
    assert!(color_enabled(None, Some("xterm-256color")));
    assert!(color_enabled(Some(""), Some("screen-256color")));
}
