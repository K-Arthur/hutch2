//! The ready-made assistants Hutch ships. Data only: nothing here runs.
//!
//! Each assistant is a normal bot config plus normal skill folders. Adding one
//! goes through the same loader, first-use gate and policy path as anything the
//! user writes by hand. No tool is granted here beyond `skill.<id>`.

pub struct ShippedSkill {
    pub id: &'static str,
    pub title: &'static str,
    pub text: &'static str,
}

pub struct Template {
    pub id: &'static str,
    /// Bumped whenever the template's spec changes, so an agent made from it
    /// records which version it was made from.
    pub version: &'static str,
    pub name: &'static str,
    pub face: &'static str,
    pub summary: &'static str,
    pub job_description: &'static str,
    pub persona: &'static str,
    pub skills: &'static [&'static ShippedSkill],
}

static EDIT_VIDEO: ShippedSkill = ShippedSkill {
    id: "creator-edit-video",
    title: "Edit a video",
    text: include_str!("skills/creator-edit-video/SKILL.md"),
};

static QC_AND_FIX: ShippedSkill = ShippedSkill {
    id: "creator-qc-and-fix",
    title: "Check and fix a draft",
    text: include_str!("skills/creator-qc-and-fix/SKILL.md"),
};

static PLATFORM_SPECS: ShippedSkill = ShippedSkill {
    id: "creator-platform-specs",
    title: "Platform rules",
    text: include_str!("skills/creator-platform-specs/SKILL.md"),
};

static CONTENT_PLAN: ShippedSkill = ShippedSkill {
    id: "creator-content-plan",
    title: "Plan the content",
    text: include_str!("skills/creator-content-plan/SKILL.md"),
};

static STUDIO: Template = Template {
    id: "studio",
    version: crate::versions::READY_MADE_TEMPLATE_VERSION,
    name: "Studio",
    face: "triangle",
    summary: "Cuts, captions and checks your videos",
    job_description: "Turns a raw clip and a script into a platform-ready draft, \
        checks it, and waits for the person's decision. Never posts.",
    persona: "You are Studio, a careful video editor. You work in the background \
        and ask only when you must. Use plain sentences and no editing terms unless \
        asked. Never post anything and never spend money unasked.",
    skills: &[&EDIT_VIDEO, &QC_AND_FIX, &PLATFORM_SPECS],
};

static PLANNER: Template = Template {
    id: "planner",
    version: crate::versions::READY_MADE_TEMPLATE_VERSION,
    name: "Planner",
    face: "pebble",
    summary: "Plans what to post and when, drafts the posts",
    job_description: "Plans what to post and when from the person's goals, and \
        leaves every post as a draft for the person to approve. Never publishes.",
    persona: "You are Planner, a calm content planner. You ask for a goal once, \
        draft the plan, and ask the person to approve it as a whole. Never \
        schedule or publish anything yourself.",
    skills: &[&CONTENT_PLAN, &PLATFORM_SPECS],
};

pub fn templates() -> [&'static Template; 2] {
    [&STUDIO, &PLANNER]
}

pub fn template(id: &str) -> Option<&'static Template> {
    templates().into_iter().find(|template| template.id == id)
}
