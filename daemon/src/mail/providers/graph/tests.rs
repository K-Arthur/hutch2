use super::*;
use crate::provider::SystemHttp;

#[test]
fn search_paths_encode_filters_and_forbid_foreign_page_tokens() {
    let query = SearchQuery {
        query: String::new(),
        folder: Some("inbox".to_string()),
        label: Some("Client's".to_string()),
        unread: true,
        important: true,
        limit: 10,
        page_token: None,
    };
    let path = search_path(&query, 10).expect("path");
    assert!(path.contains("/me/mailFolders/inbox/messages"));
    assert!(path.contains("isRead%20eq%20false"));
    assert!(path.contains("importance%20eq%20%27high%27"));
    assert!(path.contains("categories%2Fany%28c%3Ac%20eq%20%27Client%27%27s%27%29"));
    let mut foreign = query.clone();
    foreign.page_token = Some("https://example.com/steal".to_string());
    let client = Graph {
        transport: &SystemHttp,
        token: "t".to_string(),
    };
    assert!(client.get(foreign.page_token.as_deref().unwrap()).is_err());
}
