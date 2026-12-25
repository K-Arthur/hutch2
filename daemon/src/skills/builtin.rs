//! Built-in Hutch creator skills embedded in the daemon.
//!
//! They are normal skill folders: embedded `SKILL.md` plus on-demand references.
//! A workspace, user or app-data folder with the same id wins during discovery.

pub struct BuiltinFile {
    pub path: &'static str,
    pub text: &'static str,
}

pub struct BuiltinSkill {
    pub id: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    pub references: &'static [BuiltinFile],
}

static EDIT_VIDEO: BuiltinSkill = BuiltinSkill {
    id: "creator-edit-video",
    title: "Edit a video",
    text: include_str!("../ready_made/skills/creator-edit-video/SKILL.md"),
    references: &[BuiltinFile {
        path: "references/edit-playbook.md",
        text: include_str!("../ready_made/skills/creator-edit-video/references/edit-playbook.md"),
    }],
};

static QC_AND_FIX: BuiltinSkill = BuiltinSkill {
    id: "creator-qc-and-fix",
    title: "Check and fix a draft",
    text: include_str!("../ready_made/skills/creator-qc-and-fix/SKILL.md"),
    references: &[BuiltinFile {
        path: "references/qc-protocol.md",
        text: include_str!("../ready_made/skills/creator-qc-and-fix/references/qc-protocol.md"),
    }],
};

static PLATFORM_SPECS: BuiltinSkill = BuiltinSkill {
    id: "creator-platform-specs",
    title: "Platform rules",
    text: include_str!("../ready_made/skills/creator-platform-specs/SKILL.md"),
    references: &[BuiltinFile {
        path: "references/platform-checklist.md",
        text: include_str!(
            "../ready_made/skills/creator-platform-specs/references/platform-checklist.md"
        ),
    }],
};

static CONTENT_PLAN: BuiltinSkill = BuiltinSkill {
    id: "creator-content-plan",
    title: "Plan the content",
    text: include_str!("../ready_made/skills/creator-content-plan/SKILL.md"),
    references: &[BuiltinFile {
        path: "references/planning-cadence.md",
        text: include_str!(
            "../ready_made/skills/creator-content-plan/references/planning-cadence.md"
        ),
    }],
};

static REPURPOSE: BuiltinSkill = BuiltinSkill {
    id: "creator-repurpose",
    title: "Repurpose a recording",
    text: include_str!("../ready_made/skills/creator-repurpose/SKILL.md"),
    references: &[BuiltinFile {
        path: "references/repurpose-patterns.md",
        text: include_str!(
            "../ready_made/skills/creator-repurpose/references/repurpose-patterns.md"
        ),
    }],
};

static SOCIAL_PUBLISH: BuiltinSkill = BuiltinSkill {
    id: "creator-social-publish",
    title: "Prepare a publish request",
    text: include_str!("../ready_made/skills/creator-social-publish/SKILL.md"),
    references: &[BuiltinFile {
        path: "references/publishing-checklist.md",
        text: include_str!(
            "../ready_made/skills/creator-social-publish/references/publishing-checklist.md"
        ),
    }],
};

static ALL: [&BuiltinSkill; 6] = [
    &EDIT_VIDEO,
    &QC_AND_FIX,
    &PLATFORM_SPECS,
    &CONTENT_PLAN,
    &REPURPOSE,
    &SOCIAL_PUBLISH,
];

pub fn all() -> &'static [&'static BuiltinSkill] {
    &ALL
}

pub fn get(id: &str) -> Option<&'static BuiltinSkill> {
    ALL.iter().copied().find(|skill| skill.id == id)
}

/// Every embedded file of a built-in skill, `SKILL.md` first.
pub fn files_for(id: &str) -> Option<Vec<(&'static str, &'static str)>> {
    let skill = get(id)?;
    let mut files = vec![("SKILL.md", skill.text)];
    for reference in skill.references {
        files.push((reference.path, reference.text));
    }
    Some(files)
}
