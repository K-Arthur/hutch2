use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathCheck {
    Inside,
    Outside,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellCheck {
    Inside,
    Outside { path: Option<String> },
}

pub fn check_path(workspace: &Path, raw: &str) -> PathCheck {
    let Some(candidate) = lexical_path(workspace, raw) else {
        return PathCheck::Outside;
    };
    let Some(canonical) = canonical_lenient(&candidate) else {
        return PathCheck::Outside;
    };
    if canonical.starts_with(workspace) {
        PathCheck::Inside
    } else {
        PathCheck::Outside
    }
}

pub fn lexical_path(workspace: &Path, raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    let text = trimmed.strip_prefix("file://").unwrap_or(trimmed);
    if text.is_empty() || text.starts_with('~') {
        return None;
    }
    let raw_path = Path::new(text);
    let joined = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        workspace.join(raw_path)
    };
    normalize(&joined)
}

fn canonical_lenient(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return std::fs::canonicalize(path).ok();
    }
    let mut ancestor = path.to_path_buf();
    let mut tail = Vec::new();
    while !ancestor.exists() {
        let name = ancestor.file_name()?.to_os_string();
        tail.push(name);
        if !ancestor.pop() {
            return None;
        }
    }
    let mut canonical = std::fs::canonicalize(&ancestor).ok()?;
    for part in tail.into_iter().rev() {
        canonical.push(part);
    }
    Some(canonical)
}

fn normalize(path: &Path) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    Some(normalized)
}

pub fn check_command(workspace: &Path, command: &str) -> ShellCheck {
    if command.contains('`') || command.contains("$(") || command.contains('\n') {
        return ShellCheck::Outside { path: None };
    }
    let tokens = tokenize(command);
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        if is_fd_dup(token) || is_safe_device(token) {
            index += 1;
            continue;
        }
        if let Some(target) = redirection_target(token) {
            if !target.is_empty() && check_path(workspace, &target) == PathCheck::Outside {
                return ShellCheck::Outside { path: Some(target) };
            }
            if target.is_empty()
                && let Some(next) = tokens.get(index + 1)
            {
                if check_path(workspace, next) == PathCheck::Outside {
                    return ShellCheck::Outside {
                        path: Some(next.clone()),
                    };
                }
                index += 1;
            }
            index += 1;
            continue;
        }
        if looks_like_path(token) && check_path(workspace, token) == PathCheck::Outside {
            return ShellCheck::Outside {
                path: Some(token.clone()),
            };
        }
        index += 1;
    }
    ShellCheck::Inside
}

fn looks_like_path(token: &str) -> bool {
    if token.starts_with('-') || token.contains('=') && !token.starts_with('/') {
        return false;
    }
    let text = token.trim_matches(['"', '\'']);
    text.starts_with('/')
        || text.starts_with("~/")
        || text.contains('/')
        || text.split('/').any(|part| part == "..")
}

fn redirection_target(token: &str) -> Option<String> {
    if token == ">" || token == ">>" || token == "<" || token == "2>" || token == "1>" {
        return Some(String::new());
    }
    let stripped = token.trim_start_matches(|character: char| character.is_ascii_digit());
    let target = stripped
        .strip_prefix(">>")
        .or_else(|| stripped.strip_prefix('>'))?;
    if target.starts_with('&') {
        return None;
    }
    Some(target.trim_matches(['"', '\'']).to_string())
}

fn is_fd_dup(token: &str) -> bool {
    let lower = token.trim_matches(['"', '\'']);
    if let Some((left, right)) = lower.split_once(">&") {
        return !left.is_empty()
            && left.chars().all(|c| c.is_ascii_digit())
            && right.chars().all(|c| c.is_ascii_digit());
    }
    false
}

fn is_safe_device(token: &str) -> bool {
    matches!(token, "/dev/null" | "/dev/stdout" | "/dev/stderr")
}

pub fn tokenize(command: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for character in command.chars() {
        match quote {
            Some(active) if character == active => quote = None,
            Some(_) => current.push(character),
            None if character == '"' || character == '\'' => quote = Some(character),
            None if character.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None if matches!(character, ';' | '|' | '&') => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(character),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}
