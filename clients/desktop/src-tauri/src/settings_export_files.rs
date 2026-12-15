use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::settings_export::{read_optional, write_file};
use crate::settings_memory;

pub(crate) fn export_memory(
    app_data: &Path,
    root: &Path,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let view = settings_memory::view(app_data)?;
    let about_source = app_data.join("memory").join("about-you.md");
    if let Some(text) = read_optional(&about_source)? {
        write_file(root, "memory/about-you.md", &text, files)?;
    }
    let bots_dir = app_data.join("memory").join("bots");
    if let Ok(entries) = fs::read_dir(&bots_dir) {
        let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            if !path.is_file() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("file");
            let text = read_optional(&path)?.unwrap_or_default();
            write_file(root, &format!("memory/bots/{name}"), &text, files)?;
        }
    }
    write_file(root, "memory/README.txt", &memory_readme(&view), files)
}

fn memory_readme(view: &Value) -> String {
    let about = &view["about_you"];
    let mut out = String::from("MEMORY AS IT STOOD AT EXPORT\n============================\n\n");
    out.push_str(&format!(
        "About You (shared by every assistant): {} ({}).\n\nAssistants and their memory:\n",
        about["relative"].as_str().unwrap_or("memory/about-you.md"),
        if about["exists"].as_bool() == Some(true) {
            "present"
        } else {
            "absent"
        }
    ));
    if let Some(bots) = view["bots"].as_array() {
        for bot in bots {
            out.push_str(&bot_memory_line(bot));
        }
    }
    if let Some(rule) = view.pointer("/private_chat/rule").and_then(Value::as_str) {
        out.push_str(&format!("\nPrivate chats: {rule} "));
    }
    if let Some(availability) = view
        .pointer("/private_chat/availability")
        .and_then(Value::as_str)
    {
        out.push_str(availability);
    }
    out.push('\n');
    out
}

fn bot_memory_line(bot: &Value) -> String {
    let id = bot["bot_id"].as_str().unwrap_or("unknown");
    let name = bot["bot_name"].as_str().unwrap_or(id);
    let shared: Vec<&str> = bot["shared_with"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let readers: Vec<&str> = bot["readers"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let grants = if shared.is_empty() {
        "(none — default: only itself)".to_string()
    } else {
        shared.join(", ")
    };
    format!(
        "- {id} ({name}): {} ({})\n  shared_with: {grants}\n  readers: {}\n",
        bot["relative"].as_str().unwrap_or(""),
        if bot["exists"].as_bool() == Some(true) {
            "present"
        } else {
            "absent"
        },
        readers.join(", ")
    )
}

pub(crate) fn export_settings(
    app_data: &Path,
    root: &Path,
    files: &mut Vec<String>,
) -> Result<(), String> {
    copy_glob(&app_data.join("bots"), root, "settings/bots", files)?;
    copy_glob(
        &app_data.join("providers"),
        root,
        "settings/providers",
        files,
    )?;
    copy_glob(&app_data.join("desktop"), root, "settings/desktop", files)?;
    copy_file_if_exists(
        &app_data.join("router.json"),
        root,
        "settings/router.json",
        files,
    )?;
    copy_file_if_exists(
        &app_data.join("policy").join("policy.json"),
        root,
        "settings/policy.json",
        files,
    )?;
    copy_tree_if_exists(
        &app_data.join("policy").join("profiles"),
        root,
        "settings/policy/profiles",
        files,
    )
}

fn copy_glob(
    source: &Path,
    root: &Path,
    prefix: &str,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(source) else {
        return Ok(());
    };
    let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("file");
        let text = read_optional(&path)?.unwrap_or_default();
        write_file(root, &format!("{prefix}/{name}"), &text, files)?;
    }
    Ok(())
}

fn copy_file_if_exists(
    source: &Path,
    root: &Path,
    relative: &str,
    files: &mut Vec<String>,
) -> Result<(), String> {
    if let Some(text) = read_optional(source)? {
        write_file(root, relative, &text, files)?;
    }
    Ok(())
}

fn copy_tree_if_exists(
    source: &Path,
    root: &Path,
    prefix: &str,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(source) else {
        return Ok(());
    };
    let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("file");
        let relative = format!("{prefix}/{name}");
        if path.is_dir() {
            copy_tree_if_exists(&path, root, &relative, files)?;
        } else if let Some(text) = read_optional(&path)? {
            write_file(root, &relative, &text, files)?;
        }
    }
    Ok(())
}
