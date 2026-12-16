use crate::cell::{Line, Style, push_span};
use crate::theme::Role;
use crate::work::presence::Presence;

#[derive(Clone, Copy)]
struct FaceSpec {
    key: &'static str,
    color: Role,
    top: &'static str,
    bottom: &'static str,
}

const FACES: [FaceSpec; 8] = [
    FaceSpec {
        key: "ghostbell",
        color: Role::Primary,
        top: "╭───────╮",
        bottom: "╰───────╯",
    },
    FaceSpec {
        key: "gabblehutch",
        color: Role::Error,
        top: "┌╲─────╱┐",
        bottom: "└───────┘",
    },
    FaceSpec {
        key: "hopperhare",
        color: Role::Warning,
        top: "╱╲─────╱╲",
        bottom: "╰───────╯",
    },
    FaceSpec {
        key: "lanterndove",
        color: Role::Focus,
        top: "◇───────◇",
        bottom: "◇───────◇",
    },
    FaceSpec {
        key: "transceiverpod",
        color: Role::Success,
        top: "╭─◉─────╮",
        bottom: "╰─────◉─╯",
    },
    FaceSpec {
        key: "bastionkeep",
        color: Role::Secondary,
        top: "┏━━━━━━━┓",
        bottom: "┗━━━━━━━┛",
    },
    FaceSpec {
        key: "beaconsprite",
        color: Role::Warning,
        top: "✦───────✦",
        bottom: "✦───────✦",
    },
    FaceSpec {
        key: "mochachassis",
        color: Role::Primary,
        top: "▄───────▄",
        bottom: "▀──┬─┬──▀",
    },
];

const GENERIC: FaceSpec = FaceSpec {
    key: "generic",
    color: Role::Primary,
    top: "┌───────┐",
    bottom: "└───────┘",
};

pub fn face_lines(face: &str, presence: Presence, unicode: bool) -> Vec<Line> {
    let spec = face_for(face);
    let outline = Style::new().fg(spec.color);
    let eyes_style = Style::new()
        .fg(super::status::presence_role(presence))
        .bold();
    let mut top = Line::new();
    push_span(&mut top, ascii_or_unicode(spec.top, unicode), outline);
    let mut mid = Line::new();
    push_span(&mut mid, "│  ", outline);
    push_span(&mut mid, eyes(presence, unicode), eyes_style);
    push_span(&mut mid, "  │", outline);
    let mut bottom = Line::new();
    push_span(&mut bottom, ascii_or_unicode(spec.bottom, unicode), outline);
    vec![top, mid, bottom]
}

pub fn face_color(face: &str) -> Role {
    face_for(face).color
}

pub fn inline_badge(face: &str, presence: Presence, name: &str, unicode: bool) -> Line {
    inline_badge_with_motion(face, presence, name, unicode, false)
}

pub fn inline_badge_with_motion(
    face: &str,
    presence: Presence,
    name: &str,
    unicode: bool,
    stilled: bool,
) -> Line {
    let spec = face_for(face);
    let eye_role = super::status::presence_role(presence);
    let mut line = Line::new();
    let effective = if stilled && presence == Presence::Working {
        Presence::Idle
    } else {
        presence
    };
    let badge = if unicode {
        format!("[{}]", eyes(effective, true))
    } else {
        format!("[{}]", eyes(effective, false))
    };
    push_span(
        &mut line,
        badge,
        Style::new().fg(eye_role).bg(Role::Raised).bold(),
    );
    push_span(
        &mut line,
        format!(" {name}"),
        Style::new().fg(spec.color).bg(Role::Raised).bold(),
    );
    line
}

fn face_for(face: &str) -> FaceSpec {
    let normalized = normalize(face);
    if normalized.contains("hutch") || normalized.contains("main") {
        return FACES[1];
    }
    for spec in FACES {
        if normalized.contains(spec.key) {
            return spec;
        }
        if spec.key == "ghostbell" && normalized.contains("ghost") {
            return spec;
        }
        if spec.key == "hopperhare" && normalized.contains("hopper") {
            return spec;
        }
        if spec.key == "lanterndove" && normalized.contains("lantern") {
            return spec;
        }
        if spec.key == "transceiverpod" && normalized.contains("transceiver") {
            return spec;
        }
        if spec.key == "bastionkeep" && normalized.contains("bastion") {
            return spec;
        }
        if spec.key == "beaconsprite" && normalized.contains("beacon") {
            return spec;
        }
        if spec.key == "mochachassis" && normalized.contains("mocha") {
            return spec;
        }
    }
    GENERIC
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

fn eyes(presence: Presence, unicode: bool) -> &'static str {
    match (presence, unicode) {
        (Presence::Idle, true) => "● ●",
        (Presence::Working, true) => "◐ ◐",
        (Presence::Waiting, true) => "◉ ◉",
        (Presence::Done, true) => "– –",
        (Presence::Failed, true) => "× ×",
        (Presence::Idle, false) => "o o",
        (Presence::Working, false) => "~ ~",
        (Presence::Waiting, false) => "O O",
        (Presence::Done, false) => "- -",
        (Presence::Failed, false) => "x x",
    }
}

fn ascii_or_unicode(text: &'static str, unicode: bool) -> &'static str {
    if unicode { text } else { "+-------+" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn residents_are_distinct_and_config_selects_identity() {
        let mut tops = std::collections::BTreeSet::new();
        for face in [
            "ghost bell",
            "gabble hutch",
            "hopper hare",
            "lantern dove",
            "transceiver pod",
            "bastion keep",
            "beacon sprite",
            "mocha chassis",
        ] {
            let spec = face_for(face);
            assert!(tops.insert(spec.top), "duplicate top for {face}");
        }
        assert_eq!(face_for("resident-worker").key, "generic");
        assert_eq!(face_for("ghost_bell").key, "ghostbell");
        assert_eq!(face_for("hutch").key, "gabblehutch");
    }
}
