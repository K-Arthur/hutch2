//! Delivery check, NLE export, verified drafts and the hard-no commands. Each
//! is one key or one slash command; none posts anything.

use crate::app::App;
use crate::events::WorkerCommand;
use crate::work::creator::CreatorPane;
use crate::work::creator_flow::HardNoEdit;
use crate::work::creator_style::HARD_NO_CATALOG;

/// `resolve`/`premiere`/`otio`/`all` are the names people use; the daemon's
/// formats are `fcpxml`, `xmeml` and `otio`. An empty list means all three.
fn nle_formats(word: Option<&str>) -> Result<Vec<String>, String> {
    let one = |id: &str| Ok(vec![id.to_string()]);
    match word.unwrap_or("all") {
        "all" => Ok(Vec::new()),
        "resolve" | "davinci" | "fcpxml" => one("fcpxml"),
        "premiere" | "xml" | "xmeml" => one("xmeml"),
        "otio" => one("otio"),
        other => Err(format!(
            "unknown NLE format {other}: use resolve, premiere, otio or all"
        )),
    }
}

/// A rule name as typed: exact, without `no_`, or any unique part of it.
fn catalog_rule(word: &str) -> Result<&'static str, String> {
    let exact = HARD_NO_CATALOG
        .iter()
        .find(|(rule, _, _)| *rule == word || rule.trim_start_matches("no_") == word);
    if let Some((rule, _, _)) = exact {
        return Ok(rule);
    }
    let partial: Vec<&str> = HARD_NO_CATALOG
        .iter()
        .map(|(rule, _, _)| *rule)
        .filter(|rule| rule.contains(word))
        .collect();
    match partial.as_slice() {
        [one] if !word.is_empty() => Ok(one),
        [] => Err(format!("{word} is not a hard-no rule Studio knows")),
        many => Err(format!(
            "{word} matches {} rules: type more of the name",
            many.len()
        )),
    }
}

impl App {
    /// The path a check runs on when none is given: the one being looked at,
    /// else the first finished render in the list.
    fn check_target(&self) -> Option<(String, String)> {
        let creator = &self.work.creator;
        if let Some(qc) = &creator.plan.qc {
            return Some((qc.path.clone(), String::new()));
        }
        creator
            .jobs
            .iter()
            .find(|job| job.state == "completed" && !job.output.is_empty())
            .map(|job| (job.output.clone(), job.job_id.clone()))
    }

    pub fn dispatch_delivery_check(&mut self, path: Option<String>) {
        let target = path
            .map(|p| (p, String::new()))
            .or_else(|| self.check_target());
        let Some((path, job_id)) = target else {
            self.set_notice("no finished render to check yet: approve a plan first");
            return;
        };
        let notice = format!("checking {path} for delivery");
        self.send_plan_command(
            WorkerCommand::CreatorDeliveryCheck { path, job_id },
            &notice,
        );
    }

    /// `i`, `m`, `u` on a finding: dismiss as intentional, confirm a defect,
    /// or put it back to pending.
    pub fn resolve_selected_finding(&mut self, resolution: &str) {
        let view = &self.work.creator.plan;
        let Some(qc) = &view.qc else {
            self.set_notice("run the delivery check first");
            return;
        };
        let Some(finding) = qc.findings.get(view.finding_selected) else {
            self.set_notice("nothing to decide: the check found no problems");
            return;
        };
        let command = WorkerCommand::CreatorQcResolve {
            qc_id: qc.qc_id.clone(),
            finding_id: finding.id.clone(),
            resolution: resolution.to_string(),
            synthetic: qc.synthetic,
        };
        self.send_plan_command(command, "saving your decision");
    }

    pub fn dispatch_nle_export(&mut self, word: Option<&str>) {
        let formats = match nle_formats(word) {
            Ok(formats) => formats,
            Err(message) => {
                self.set_notice(message);
                return;
            }
        };
        if !self.work.creator.plan.loaded {
            self.ensure_creator_plan_data();
            self.set_notice("reading your plans: run the export again in a moment");
            return;
        }
        let view = &self.work.creator.plan;
        let Some(plan) = view.current() else {
            self.set_notice("no edit plan to export: ask Studio to plan a video first");
            return;
        };
        let command = WorkerCommand::CreatorNleExport {
            project_id: plan.project_id.clone(),
            plan_id: plan.plan_id.clone(),
            qc_id: view
                .qc
                .as_ref()
                .map(|qc| qc.qc_id.clone())
                .unwrap_or_default(),
            formats,
        };
        self.send_plan_command(command, "exporting the timeline");
    }

    /// Drafts are queued only for a file that passed the delivery check, and
    /// they wait in the calendar for the person's own approval.
    pub fn queue_verified_drafts(&mut self) {
        let Some(qc) = &self.work.creator.plan.qc else {
            self.set_notice(
                "run the delivery check first: drafts are queued only for a checked render",
            );
            return;
        };
        if !qc.ready {
            self.set_notice("not ready for delivery: decide the open findings first");
            return;
        }
        let path = qc.path.clone();
        self.send_plan_command(
            WorkerCommand::CreatorQueueDrafts { path },
            "queueing drafts",
        );
    }

    pub fn toggle_selected_rule_severity(&mut self) {
        let view = &self.work.creator.plan;
        let Some(rule) = view
            .style
            .as_ref()
            .and_then(|s| s.rules.get(view.rule_selected))
        else {
            return;
        };
        let severity = if rule.severity == "warn" {
            "block"
        } else {
            "warn"
        };
        let edit = HardNoEdit::Severity {
            rule: rule.rule.clone(),
            severity: severity.to_string(),
        };
        self.dispatch_hard_no(edit);
    }

    pub fn remove_selected_rule(&mut self) {
        let view = &self.work.creator.plan;
        let Some(rule) = view
            .style
            .as_ref()
            .and_then(|s| s.rules.get(view.rule_selected))
        else {
            return;
        };
        let edit = HardNoEdit::Remove {
            rule: rule.rule.clone(),
        };
        self.dispatch_hard_no(edit);
    }

    /// `/plan`, `/check [path]`, `/nle [format]` and `/hardno ...`. Returns
    /// false for anything else so the caller can keep looking.
    pub fn execute_creator_plan_slash(&mut self, cmd: &str) -> bool {
        let words: Vec<&str> = cmd.split_whitespace().collect();
        match words.as_slice() {
            ["/plan"] => self.open_creator(Some(CreatorPane::Plan)),
            ["/check"] => {
                self.open_creator(Some(CreatorPane::Check));
                self.dispatch_delivery_check(None);
            }
            ["/check", path] => {
                self.open_creator(Some(CreatorPane::Check));
                self.dispatch_delivery_check(Some((*path).to_string()));
            }
            ["/nle"] => self.dispatch_nle_export(None),
            ["/nle", format] => self.dispatch_nle_export(Some(format)),
            ["/hardno"] => self.open_creator(Some(CreatorPane::Style)),
            ["/hardno", verb, rule, rest @ ..] => self.hard_no_slash(verb, rule, rest),
            ["/hardno", ..] => self.set_notice("use /hardno add|remove|warn|block <rule>"),
            _ => return false,
        }
        true
    }

    fn hard_no_slash(&mut self, verb: &str, word: &str, rest: &[&str]) {
        let rule = match catalog_rule(word) {
            Ok(rule) => rule.to_string(),
            Err(message) => {
                self.set_notice(message);
                return;
            }
        };
        let severity = |name: &str| name.to_string();
        let edit = match (verb, rest) {
            ("add", []) => HardNoEdit::Add {
                rule,
                severity: severity("block"),
            },
            ("add", [level]) => HardNoEdit::Add {
                rule,
                severity: severity(level),
            },
            ("remove", []) => HardNoEdit::Remove { rule },
            ("warn" | "block", []) => HardNoEdit::Severity {
                rule,
                severity: severity(verb),
            },
            _ => {
                self.set_notice("use /hardno add|remove|warn|block <rule>");
                return;
            }
        };
        self.open_creator(Some(CreatorPane::Style));
        self.dispatch_hard_no(edit);
    }
}
