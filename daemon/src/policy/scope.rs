//! The assistant scope a policy decision runs under: its workspace, its tool
//! list and the browser sites in its capability grant.

use std::path::Path;

use hutch_policy::DomainGrant;

use super::PolicyGate;
use super::config::PolicyFiles;

pub(super) struct BotScope {
    pub workspace: String,
    pub tools: Option<Vec<String>>,
    pub domains: Option<Vec<DomainGrant>>,
}

impl PolicyGate {
    pub(super) fn bot_scope(&self, bot_id: &str, files: &PolicyFiles) -> Result<BotScope, String> {
        let bot = crate::bots::config::load_optional(&self.app_data, bot_id)
            .map_err(|error| format!("bot config: {error}"))?;
        Ok(match bot {
            Some(bot) => BotScope {
                workspace: resolve_workspace(&self.app_data, &bot.workspace),
                domains: Some(bot_grants(&bot)),
                tools: Some(bot.tools),
            },
            None if bot_id == crate::bots::config::MAIN_BOT_ID => BotScope {
                workspace: files.workspace.to_string_lossy().to_string(),
                tools: None,
                domains: None,
            },
            // Any other missing config fails closed: a deleted or unknown
            // agent must not inherit every tool.
            None => BotScope {
                workspace: files.workspace.to_string_lossy().to_string(),
                tools: Some(Vec::new()),
                domains: None,
            },
        })
    }

    pub(super) fn bot_scope_strict(
        &self,
        bot_id: &str,
        files: &PolicyFiles,
    ) -> Result<BotScope, String> {
        let bot = crate::bots::config::load_optional(&self.app_data, bot_id)
            .map_err(|error| format!("bot config: {error}"))?;
        Ok(match bot {
            Some(bot) => BotScope {
                workspace: resolve_workspace(&self.app_data, &bot.workspace),
                domains: Some(bot_grants(&bot)),
                tools: Some(bot.tools),
            },
            None => BotScope {
                workspace: files.workspace.to_string_lossy().to_string(),
                tools: Some(Vec::new()),
                domains: None,
            },
        })
    }
}

fn resolve_workspace(app_data: &Path, workspace: &str) -> String {
    let path = Path::new(workspace);
    if path.is_absolute() {
        workspace.to_string()
    } else {
        app_data.join(path).to_string_lossy().to_string()
    }
}

fn bot_grants(bot: &crate::bots::config::BotConfig) -> Vec<DomainGrant> {
    bot.allowed_domains
        .iter()
        .map(|domain| DomainGrant {
            value: domain.value.clone(),
            include_subdomains: domain.include_subdomains,
        })
        .collect()
}
