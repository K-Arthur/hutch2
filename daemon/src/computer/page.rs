//! What Hutch knows about the page an assistant's browser shows: its address
//! and the elements of the last snapshot, by ref. Classification reads this;
//! it is never taken from the model's arguments.

use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub role: String,
    pub name: String,
    /// A link's destination, when the snapshot listed one.
    pub url: Option<String>,
    /// The page marked this field as a password, card or one-time code.
    pub protected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub url: Option<String>,
    pub refs: BTreeMap<String, Element>,
    /// Hutch could ask the page which fields are secret. When it could not,
    /// no field on the page is typed into.
    pub fields_checked: bool,
    /// The person had control since this snapshot, so its refs no longer
    /// describe what the browser shows.
    pub taken_over: bool,
}

/// An http or https address, split enough to judge it. Anything else (a
/// `javascript:`, `file:` or `data:` address, or one with a user name in
/// it) is refused before it reaches the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebUrl {
    pub url: String,
    pub host: String,
}

pub fn web_url(text: &str) -> Result<WebUrl, String> {
    let text = text.trim();
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .ok_or_else(|| format!("{text:?} is not an http or https address"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err("an address with a user name in it is refused".to_string());
    }
    let host = if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or("").to_string()
    } else {
        authority.split(':').next().unwrap_or("").to_string()
    };
    if host.is_empty()
        || text
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\')
    {
        return Err(format!("{text:?} has no host"));
    }
    Ok(WebUrl {
        url: text.to_string(),
        host: host.to_ascii_lowercase(),
    })
}

/// Refs, roles and names from a snapshot's structured `refs`, and link
/// destinations from its text lines (`[ref=e2, url=https://…]`).
pub fn read_snapshot(refs: &crate::json::Json, text: &str, protected: Option<&[String]>) -> Page {
    let mut page = Page {
        fields_checked: protected.is_some(),
        ..Page::default()
    };
    let protected = protected.unwrap_or(&[]);
    let mut matched = vec![false; protected.len()];
    if let Some(entries) = refs.as_object() {
        for (key, entry) in entries {
            let field = |name: &str| {
                entry
                    .get(name)
                    .and_then(crate::json::Json::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            let name = field("name");
            let mut is_protected = false;
            for (index, label) in protected.iter().enumerate() {
                if same_label(label, &name) {
                    matched[index] = true;
                    is_protected = true;
                }
            }
            page.refs.insert(
                key.clone(),
                Element {
                    role: field("role"),
                    name,
                    url: None,
                    protected: is_protected,
                },
            );
        }
    }
    // A protected field whose label could not be matched to a snapshot ref
    // (an unlabeled password input, say) means every field on this page stays
    // untyped, because Hutch cannot tell which ref it is.
    let unmatched = protected
        .iter()
        .enumerate()
        .any(|(index, label)| label.trim().is_empty() || !matched[index]);
    if unmatched {
        for element in page.refs.values_mut() {
            element.protected = true;
        }
    }
    for line in text.lines() {
        if let Some((reference, url)) = link_of(line)
            && let Some(element) = page.refs.get_mut(&reference)
        {
            element.url = Some(url);
        }
    }
    page
}

fn same_label(a: &str, b: &str) -> bool {
    let a = a.trim().to_lowercase();
    !a.is_empty() && a == b.trim().to_lowercase()
}

fn link_of(line: &str) -> Option<(String, String)> {
    let start = line.rfind("[ref=")?;
    let inner = line[start + 1..].split(']').next()?;
    let mut reference = None;
    let mut url = None;
    for part in inner.split(", ") {
        if let Some(value) = part.strip_prefix("ref=") {
            reference = Some(value.to_string());
        } else if let Some(value) = part.strip_prefix("url=") {
            url = Some(value.to_string());
        }
    }
    Some((reference?, url?))
}
