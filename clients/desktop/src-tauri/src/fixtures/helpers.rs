use super::{FileItem, FileView};

pub(super) fn file_view(file: &FileItem) -> FileView {
    FileView {
        file: file.clone(),
        href: format!("#/files/{}", file.id),
        from_chat_href: if file.from_chat_id.is_empty() {
            String::new()
        } else {
            format!("#/chat/{}", file.from_chat_id)
        },
        run_href: if file.run_id.is_empty() {
            String::new()
        } else {
            format!("#/runs/{}", file.run_id)
        },
    }
}

pub(super) fn group_rank(group: &str) -> u8 {
    match group {
        "pinned" => 0,
        "today" => 1,
        "yesterday" => 2,
        _ => 3,
    }
}

pub(super) fn is_big_ask(text: &str) -> bool {
    const VERBS: [&str; 11] = [
        "find",
        "compare",
        "research",
        "draft",
        "build",
        "fix",
        "run",
        "prepare",
        "summarise",
        "summarize",
        "check",
    ];
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| {
            word.trim_matches(|character: char| !character.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    words.len() >= 12 || words.iter().any(|word| VERBS.contains(&word.as_str()))
}

pub(super) fn classify(text: &str) -> String {
    let text = text.to_lowercase();
    if text.contains("email") || text.contains("inbox") || text.contains("reply") {
        "mail".to_string()
    } else if text.contains("code")
        || text.contains("test")
        || text.contains("build")
        || text.contains("npm")
    {
        "code".to_string()
    } else if text.contains("invoice") || text.contains("receipt") || text.contains("bill") {
        "money".to_string()
    } else if text.contains("find")
        || text.contains("compare")
        || text.contains("research")
        || text.contains("warrant")
    {
        "research".to_string()
    } else {
        "hutch".to_string()
    }
}

pub(super) fn trim_title(text: &str, limit: usize) -> String {
    let characters: Vec<char> = text.chars().collect();
    if characters.len() <= limit {
        return text.to_string();
    }
    let mut title: String = characters
        .into_iter()
        .take(limit.saturating_sub(1))
        .collect();
    title.push('…');
    title
}
