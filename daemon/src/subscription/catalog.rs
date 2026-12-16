//! Which plan subscriptions Hutch can connect, how, and which it will not.
//! Each route is classified before it ships (HUTCH-REBOOT-PLAN): ChatGPT
//! through OpenAI's documented "Sign in with ChatGPT"; OpenCode Go and
//! Command Code through the plan key their docs give other clients; Claude
//! is prohibited, because Anthropic does not let third-party apps sign in
//! to Claude.ai accounts or use their plan credentials.

use crate::json::Json;

use super::plan_key;

pub const CLAUDE_REASON: &str = "Anthropic does not allow third-party apps to sign in with a Claude.ai account or use Free, Pro, Max or Ultra plan credentials. Connect Anthropic with an API key instead.";

pub const CHATGPT_PLANS: &str = "ChatGPT plans that OpenAI makes eligible for use in other apps; OpenAI checks eligibility at sign-in";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    OAuth,
    PlanKey,
    Prohibited,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OAuth => "oauth",
            Self::PlanKey => "plan_key",
            Self::Prohibited => "prohibited",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub method: Method,
    pub plans: &'static str,
    pub reason: Option<&'static str>,
}

pub fn entries() -> Vec<Entry> {
    let mut list = vec![Entry {
        id: super::config::PROVIDER_ID,
        display_name: "ChatGPT",
        method: Method::OAuth,
        plans: CHATGPT_PLANS,
        reason: None,
    }];
    list.extend(plan_key::PROVIDERS.iter().map(|provider| Entry {
        id: provider.id,
        display_name: provider.display_name,
        method: Method::PlanKey,
        plans: provider.plans,
        reason: None,
    }));
    list.push(Entry {
        id: "claude",
        display_name: "Claude",
        method: Method::Prohibited,
        plans: "Claude Pro, Max and Ultra",
        reason: Some(CLAUDE_REASON),
    });
    list
}

pub fn find(id: &str) -> Option<Entry> {
    entries().into_iter().find(|entry| entry.id == id)
}

impl Entry {
    pub fn to_json(&self, status: Option<Json>) -> Json {
        Json::object(vec![
            ("id", Json::string(self.id)),
            ("display_name", Json::string(self.display_name)),
            ("method", Json::string(self.method.as_str())),
            ("available", Json::Bool(self.method != Method::Prohibited)),
            ("plans", Json::string(self.plans)),
            ("reason", Json::from(self.reason)),
            ("status", status.unwrap_or(Json::Null)),
        ])
    }
}
