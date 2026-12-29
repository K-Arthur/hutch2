use super::*;

#[test]
fn search_query_composes_filters_without_breaking_label_quotes() {
    let query = super::super::super::types::SearchQuery {
        query: "from:dana".to_string(),
        folder: None,
        label: Some("Client work".to_string()),
        unread: true,
        important: true,
        limit: 10,
        page_token: None,
    };
    let text = search_query_text(&query).expect("query");
    assert!(text.contains("from:dana"));
    assert!(text.contains("is:unread"));
    assert!(text.contains("is:important"));
    assert!(text.contains("label:\"Client work\""));
    let bad = super::super::super::types::SearchQuery {
        label: Some("bad\"label".to_string()),
        ..query
    };
    assert!(search_query_text(&bad).is_err());
}
