use super::*;

#[test]
fn every_shipped_skill_is_a_valid_draft_named_after_its_folder() {
    for template in templates() {
        for skill in template.skills {
            let files = vec![("SKILL.md".to_string(), skill.text.to_string())];
            skills::validate_draft(skill.id, &files)
                .unwrap_or_else(|error| panic!("{} is invalid: {error}", skill.id));
            let named = skill
                .text
                .lines()
                .find_map(|line| line.strip_prefix("name: "))
                .unwrap_or_else(|| panic!("{} has no name", skill.id));
            assert_eq!(named.trim(), skill.id);
        }
    }
}

#[test]
fn templates_grant_skills_and_declared_hutch_tools_and_never_repeat_one() {
    for template in templates() {
        let grants = bridge_grants(template).expect("grants");
        let body = bot_body(template, Path::new("/work"), &grants);
        let tools: Vec<String> = body
            .get("tools")
            .and_then(Json::as_array)
            .expect("tools")
            .iter()
            .filter_map(|tool| tool.as_str().map(str::to_string))
            .collect();
        assert!(
            tools
                .iter()
                .all(|tool| tool.starts_with("skill.") || tool.starts_with("hutch.")),
            "{tools:?}"
        );
        for person_only in crate::agent_bridge::PERSON_ONLY {
            assert!(
                !tools.contains(&format!("hutch.{person_only}")),
                "{} is granted {person_only}",
                template.id
            );
        }
        let mut sorted = tools.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), tools.len(), "{} repeats a tool", template.id);
    }
}

#[test]
fn no_shipped_skill_tells_the_model_to_post_or_publish() {
    for template in templates() {
        for skill in template.skills {
            let frontmatter_tools = skill
                .text
                .lines()
                .find_map(|line| line.strip_prefix("allowed-tools:"))
                .unwrap_or("");
            for forbidden in [
                "studio_item_publish",
                "studio_item_submit",
                "studio_item_schedule",
                "studio_item_approve",
            ] {
                assert!(
                    !frontmatter_tools.contains(forbidden),
                    "{} declares {forbidden}",
                    skill.id
                );
            }
        }
    }
}
