//! Where an agent came from: made by the user, added from a template, cloned
//! from another agent, or installed from a bot package.
//!
//! Origin is provenance only. It never grants anything: a cloned agent starts
//! with empty memory and no memory grants whatever its source had.

use crate::json::Json;

use super::config::reject_unknown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginKind {
    User,
    Template,
    Clone,
    Package,
}

impl OriginKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Template => "template",
            Self::Clone => "clone",
            Self::Package => "package",
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "user" => Ok(Self::User),
            "template" => Ok(Self::Template),
            "clone" => Ok(Self::Clone),
            "package" => Ok(Self::Package),
            other => Err(format!(
                "origin.kind must be user, template, clone or package, got {other}"
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub kind: OriginKind,
    /// The template id, source agent id or package id; none for user agents.
    pub source: Option<String>,
    /// The template or package version the agent was made from.
    pub version: Option<String>,
}

impl Default for Origin {
    fn default() -> Self {
        Self::user()
    }
}

impl Origin {
    pub fn user() -> Self {
        Self {
            kind: OriginKind::User,
            source: None,
            version: None,
        }
    }

    pub fn clone_of(source: &str) -> Self {
        Self {
            kind: OriginKind::Clone,
            source: Some(source.to_string()),
            version: None,
        }
    }

    pub fn package(id: &str, version: &str) -> Self {
        Self {
            kind: OriginKind::Package,
            source: Some(id.to_string()),
            version: Some(version.to_string()),
        }
    }

    pub fn template(id: &str, version: &str) -> Self {
        Self {
            kind: OriginKind::Template,
            source: Some(id.to_string()),
            version: Some(version.to_string()),
        }
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("kind", Json::string(self.kind.as_str())),
            ("source", Json::from(self.source.clone())),
            ("version", Json::from(self.version.clone())),
        ])
    }

    /// A missing origin (config files written before 1.1.0) is a user agent.
    pub fn parse(value: Option<&Json>) -> Result<Self, String> {
        let Some(value) = value else {
            return Ok(Self::user());
        };
        let object = value
            .as_object()
            .ok_or_else(|| "bot config: origin must be an object".to_string())?;
        reject_unknown(object, &["kind", "source", "version"])?;
        let kind = value
            .get("kind")
            .and_then(Json::as_str)
            .ok_or_else(|| "bot config: origin.kind must be a string".to_string())
            .and_then(OriginKind::parse)?;
        let optional = |key: &str| -> Result<Option<String>, String> {
            match value.get(key) {
                None | Some(Json::Null) => Ok(None),
                Some(Json::String(text)) if !text.trim().is_empty() => Ok(Some(text.clone())),
                Some(_) => Err(format!(
                    "bot config: origin.{key} must be a non-empty string or null"
                )),
            }
        };
        let origin = Self {
            kind,
            source: optional("source")?,
            version: optional("version")?,
        };
        if origin.kind != OriginKind::User && origin.source.is_none() {
            return Err(format!(
                "bot config: a {} origin needs its source",
                origin.kind.as_str()
            ));
        }
        Ok(origin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_round_trips_and_defaults_to_user() {
        assert_eq!(Origin::parse(None).expect("default"), Origin::user());
        for origin in [
            Origin::user(),
            Origin::clone_of("mail"),
            Origin::template("studio", "1"),
        ] {
            let json = origin.to_json();
            assert_eq!(Origin::parse(Some(&json)).expect("parse"), origin);
        }
    }

    #[test]
    fn a_clone_origin_without_a_source_is_refused() {
        let json = crate::json::parse(r#"{"kind":"clone","source":null}"#).expect("json");
        assert!(Origin::parse(Some(&json)).is_err());
    }
}
