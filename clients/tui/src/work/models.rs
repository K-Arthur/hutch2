use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::model::BotModel;

#[derive(Clone, Debug, PartialEq)]
pub struct ModelChoice {
    pub provider: String,
    pub provider_label: String,
    pub local: bool,
    pub id: String,
    pub display_name: String,
    pub tier: String,
    pub context_length: Option<u64>,
    pub input_per_million: Option<f64>,
    pub output_per_million: Option<f64>,
    pub persistent: bool,
    pub current: bool,
}

impl ModelChoice {
    pub fn label(&self) -> String {
        if self.display_name.trim().is_empty() || self.display_name == self.id {
            self.id.clone()
        } else {
            format!("{} ({})", self.display_name, self.id)
        }
    }

    pub fn price_label(&self) -> String {
        if self.local && self.input_per_million.unwrap_or(0.0) == 0.0 {
            return "no charge · local".to_string();
        }
        match (self.input_per_million, self.output_per_million) {
            (Some(input), Some(output)) => {
                format!("${input:.2}/1M in · ${output:.2}/1M out")
            }
            (Some(input), None) => format!("${input:.2}/1M in"),
            _ => "price unknown".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouterRule {
    pub id: String,
    pub difficulty: String,
    pub tier: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelsView {
    pub bot_id: String,
    pub choices: Vec<ModelChoice>,
    pub rules: Vec<RouterRule>,
    pub provider_order: Vec<String>,
    pub current_provider: Option<String>,
    pub current_model: Option<String>,
    pub current_display: Option<String>,
    pub current_persistent: bool,
    pub error: Option<String>,
}

impl ModelsView {
    pub fn groups(&self) -> Vec<(String, Vec<&ModelChoice>)> {
        let mut groups: Vec<(String, Vec<&ModelChoice>)> = Vec::new();
        for choice in &self.choices {
            if let Some(group) = groups
                .iter_mut()
                .find(|(label, _)| label == &choice.provider_label)
            {
                group.1.push(choice);
            } else {
                groups.push((choice.provider_label.clone(), vec![choice]));
            }
        }
        groups
    }

    pub fn selected(&self, index: usize) -> Option<&ModelChoice> {
        self.choices
            .get(index.min(self.choices.len().saturating_sub(1)))
    }

    pub fn current_label(&self) -> String {
        self.current_display
            .clone()
            .or_else(|| self.current_model.clone())
            .unwrap_or_else(|| "not set".to_string())
    }
}

pub fn load_models(app_data: &Path, bot_id: &str, fallback: Option<&BotModel>) -> ModelsView {
    let mut view = ModelsView {
        bot_id: bot_id.to_string(),
        current_provider: fallback.and_then(|model| model.provider.clone()),
        current_model: fallback.and_then(|model| model.model.clone()),
        current_persistent: fallback.is_some_and(|model| model.persistent),
        ..ModelsView::default()
    };
    let mut errors = Vec::new();
    read_providers(app_data, &mut view.choices, &mut errors);
    read_router(app_data, bot_id, &mut view, &mut errors);
    if view.choices.is_empty() && errors.is_empty() {
        errors.push(format!(
            "no provider metadata in {}; the client keeps no hand-set model list",
            app_data.join("providers").display()
        ));
    }
    if !errors.is_empty() {
        view.error = Some(errors.join("; "));
    }
    apply_current(&mut view);
    view
}

fn read_providers(app_data: &Path, choices: &mut Vec<ModelChoice>, errors: &mut Vec<String>) {
    let directory = app_data.join("providers");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            errors.push(format!("cannot read {}: {error}", directory.display()));
            return;
        }
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .collect();
    paths.sort();
    for path in paths {
        match read_provider_choices(&path) {
            Ok(mut found) => choices.append(&mut found),
            Err(error) => errors.push(error),
        }
    }
    choices.sort_by(|left, right| {
        left.provider_label
            .cmp(&right.provider_label)
            .then_with(|| left.label().cmp(&right.label()))
    });
}

fn read_provider_choices(path: &Path) -> Result<Vec<ModelChoice>, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let provider = value
        .get("provider")
        .ok_or_else(|| format!("{} has no provider block", path.display()))?;
    let provider_id = text_field(provider, "id");
    let provider_label =
        nonempty(text_field(provider, "display_name")).unwrap_or_else(|| provider_id.clone());
    let kind = text_field(provider, "kind");
    let local = matches!(kind.as_str(), "ollama" | "lmstudio" | "local");
    let models = value
        .get("models")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    Ok(models
        .iter()
        .filter_map(|model| {
            let id = nonempty(text_field(model, "id"))?;
            let display_name =
                nonempty(text_field(model, "display_name")).unwrap_or_else(|| id.clone());
            let pricing = model.get("pricing");
            let input = pricing
                .and_then(|pricing| pricing.get("prompt_per_token"))
                .and_then(Value::as_f64)
                .map(|per_token| per_token * 1_000_000.0);
            let output = pricing
                .and_then(|pricing| pricing.get("completion_per_token"))
                .and_then(Value::as_f64)
                .map(|per_token| per_token * 1_000_000.0);
            let persistent = !local && model_persistent_supported(model);
            Some(ModelChoice {
                provider: provider_id.clone(),
                provider_label: provider_label.clone(),
                local,
                id,
                display_name,
                tier: text_field(model, "tier"),
                context_length: model.get("context_length").and_then(Value::as_u64),
                input_per_million: input,
                output_per_million: output,
                persistent,
                current: false,
            })
        })
        .collect())
}

fn read_router(app_data: &Path, bot_id: &str, view: &mut ModelsView, errors: &mut Vec<String>) {
    let path = app_data.join("router.json");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            errors.push(format!("cannot read {}: {error}", path.display()));
            return;
        }
    };
    let value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            errors.push(format!("invalid JSON in {}: {error}", path.display()));
            return;
        }
    };
    view.provider_order = string_list(value.get("provider_order"));
    if let Some(rule) = value.get("bots").and_then(|bots| bots.get(bot_id)) {
        if let Some(provider) = nonempty(text_field(rule, "provider")) {
            view.current_provider = Some(provider);
        }
        if let Some(model) = nonempty(text_field(rule, "model")) {
            view.current_model = Some(model);
        }
        view.current_persistent = rule
            .get("persistent")
            .and_then(Value::as_bool)
            .unwrap_or(view.current_persistent);
    }
    if let Some(rules) = value.get("difficulty_rules").and_then(Value::as_array) {
        for rule in rules {
            view.rules.push(RouterRule {
                id: text_field(rule, "id"),
                difficulty: text_field(rule, "difficulty"),
                tier: text_field(rule, "tier"),
                provider: nonempty(text_field(rule, "provider")),
                model: nonempty(text_field(rule, "model")),
                reason: text_field(rule, "reason"),
            });
        }
    }
}

fn apply_current(view: &mut ModelsView) {
    let provider = view.current_provider.clone();
    let model = view.current_model.clone();
    let mut display = None;
    for choice in &mut view.choices {
        choice.current = provider.as_deref() == Some(choice.provider.as_str())
            && model.as_deref() == Some(choice.id.as_str());
        if choice.current {
            display = Some(choice.label());
        }
    }
    view.current_display = display.or(model);
}

fn model_persistent_supported(model: &Value) -> bool {
    let modes = model
        .get("execution_modes")
        .and_then(Value::as_array)
        .map(|items| items.iter().any(|item| item.as_str() == Some("persistent")))
        .unwrap_or(false);
    if !modes {
        return false;
    }
    let Some(api) = model.get("responses_api").filter(|value| value.is_object()) else {
        return false;
    };
    let flag = |key: &str| api.get(key).and_then(Value::as_bool) == Some(true);
    let chained = api.get("state_chaining").and_then(Value::as_str) == Some("previous_response_id")
        && flag("store_allowed");
    let looped = flag("continuation_loop")
        || api.get("state_chaining").and_then(Value::as_str) == Some("continuation_loop");
    flag("supported")
        && flag("streaming")
        && flag("tools")
        && (chained || looped)
        && api
            .get("verified_at")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty())
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn text_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn nonempty(value: String) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn test_dir(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("hutch-tui-models-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("providers")).expect("dir");
        path
    }

    #[test]
    fn reads_live_provider_metadata_and_router_selection() {
        let dir = test_dir("live");
        fs::write(
            dir.join("providers/openrouter.json"),
            r#"{"provider":{"id":"openrouter","display_name":"OpenRouter","kind":"openrouter"},"models":[{"id":"deepseek-v4-flash","display_name":"deepseek-v4-flash","tier":"cheap","context_length":1048576,"pricing":{"prompt_per_token":0.00000009,"completion_per_token":0.00000036}}]}"#,
        )
        .expect("provider");
        fs::write(
            dir.join("router.json"),
            r#"{"provider_order":["openrouter"],"difficulty_rules":[{"id":"r1","difficulty":"trivial","tier":"cheap","provider":"openrouter","model":"deepseek-v4-flash","reason":"routine"}],"bots":{"default":{"sticky":false,"provider":"openrouter","model":"deepseek-v4-flash","variant":null,"zdr":null}}}"#,
        )
        .expect("router");
        let view = load_models(&dir, "default", None);
        assert_eq!(view.choices.len(), 1);
        assert!(view.choices[0].current);
        assert_eq!(view.current_label(), "deepseek-v4-flash");
        assert_eq!(view.rules.len(), 1);
        assert_eq!(view.choices[0].price_label(), "$0.09/1M in · $0.36/1M out");
        assert!(!view.choices[0].persistent);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_persistent_capability_and_router_toggle() {
        let dir = test_dir("persistent");
        fs::write(
            dir.join("providers/openai.json"),
            r#"{"provider":{"id":"openai","display_name":"OpenAI","kind":"openai"},"models":[{"id":"gpt-5.1","display_name":"GPT-5.1","tier":"frontier","context_length":400000,"pricing":{"prompt_per_token":0.0000025,"completion_per_token":0.00001},"execution_modes":["standard","persistent"],"responses_api":{"protocol":"responses","supported":true,"state_chaining":"previous_response_id","continuation_loop":true,"store_allowed":true,"streaming":true,"tools":true,"verified_at":"2026-12-23T00:00:00Z"}}]}"#,
        )
        .expect("provider");
        fs::write(
            dir.join("router.json"),
            r#"{"provider_order":["openai"],"difficulty_rules":[],"bots":{"default":{"sticky":true,"provider":"openai","model":"gpt-5.1","persistent":true}}}"#,
        )
        .expect("router");
        let view = load_models(&dir, "default", None);
        assert!(view.choices[0].persistent);
        assert!(view.current_persistent);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_metadata_is_an_error_not_a_hand_set_list() {
        let dir = test_dir("empty");
        let view = load_models(&dir, "default", None);
        assert!(view.choices.is_empty());
        assert!(
            view.error
                .as_deref()
                .unwrap_or("")
                .contains("no provider metadata")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
