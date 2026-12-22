use std::hash::{DefaultHasher, Hash, Hasher};

use crate::app::App;
use crate::work::chats::{Chat, build_chats};

fn hash_text(hasher: &mut DefaultHasher, text: &str) {
    text.hash(hasher);
    0xffu8.hash(hasher);
}

#[derive(Default)]
pub(crate) struct ChatCache {
    key: Option<u64>,
    chats: Vec<Chat>,
}

pub(crate) fn signature(app: &App) -> u64 {
    let mut hasher = DefaultHasher::new();
    app.runs.len().hash(&mut hasher);
    app.runs.as_ptr().hash(&mut hasher);
    app.work.details.len().hash(&mut hasher);
    app.details_rev.hash(&mut hasher);
    app.bots.len().hash(&mut hasher);
    app.bots.as_ptr().hash(&mut hasher);
    for bot in &app.bots {
        hash_text(&mut hasher, &bot.id);
        hash_text(&mut hasher, &bot.name);
        hash_text(&mut hasher, &bot.face);
        bot.configured.hash(&mut hasher);
    }
    if let Some(bot) = &app.main_bot {
        hash_text(&mut hasher, &bot.id);
    }
    hasher.finish()
}

pub(crate) fn cached_chats(app: &App) -> Vec<Chat> {
    let sig = signature(app);
    if let Ok(cache) = app.chat_cache.try_borrow()
        && cache.key == Some(sig)
    {
        return cache.chats.clone();
    }
    let chats = build_chats(&app.runs, &app.work.details, &app.bots, &app.main_bot_id());
    if let Ok(mut cache) = app.chat_cache.try_borrow_mut() {
        cache.key = Some(sig);
        cache.chats = chats.clone();
    }
    chats
}
