//! The extension sources Hutch knows about, and which are on by default
//! (ADR decision 2). Only Hutch's own catalog is on by default, and only once
//! it is published and signed by a key the person trusts; outside sources are
//! offered, off, and marked `unverified`. A client shows these as choices; a
//! catalog call still takes the source the person picked.

use crate::json::Json;

pub struct Source {
    pub id: &'static str,
    pub kind: &'static str,
    pub name: &'static str,
    /// A git repository for skills, a `registry.json` URL for plugins.
    pub location: Option<&'static str>,
    pub default_on: bool,
    pub trust: &'static str,
    pub status: &'static str,
}

pub const SOURCES: [Source; 4] = [
    Source {
        id: "hutch",
        kind: "skills_and_plugins",
        name: "Hutch catalog",
        location: None,
        default_on: true,
        trust: "signed",
        status: "not_published",
    },
    Source {
        id: "zeroclaw-skills",
        kind: "skills",
        name: "ZeroClaw skills",
        location: Some("https://github.com/zeroclaw-labs/zeroclaw-skills"),
        default_on: false,
        trust: "unverified",
        status: "available",
    },
    Source {
        id: "zeroclaw-plugins",
        kind: "plugins",
        name: "ZeroClaw plugin registry",
        location: Some(
            "https://raw.githubusercontent.com/zeroclaw-labs/zeroclaw-plugins/main/registry.json",
        ),
        default_on: false,
        trust: "unverified",
        status: "available",
    },
    Source {
        id: "clawhub",
        kind: "skills",
        name: "ClawHub",
        location: None,
        default_on: false,
        trust: "unverified",
        status: "not_supported",
    },
];

pub fn to_json() -> Json {
    Json::array(
        SOURCES
            .iter()
            .map(|source| {
                Json::object(vec![
                    ("id", Json::string(source.id)),
                    ("kind", Json::string(source.kind)),
                    ("name", Json::string(source.name)),
                    ("location", Json::from(source.location)),
                    ("default_on", Json::Bool(source.default_on)),
                    ("trust", Json::string(source.trust)),
                    ("status", Json::string(source.status)),
                ])
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_signed_hutch_catalog_is_on_by_default() {
        for source in SOURCES {
            assert_eq!(source.default_on, source.id == "hutch", "{}", source.id);
            if source.default_on {
                assert_eq!(source.trust, "signed");
            }
            if let Some(location) = source.location {
                assert!(location.starts_with("https://"));
            }
        }
    }
}
