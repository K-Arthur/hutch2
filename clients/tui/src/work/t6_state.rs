#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AllBotsFilter {
    #[default]
    All,
    Active,
    NeedsYou,
    Errors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotFieldKind {
    Name,
    Role,
    Workspace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotFieldEdit {
    pub field: BotFieldKind,
    pub value: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct T6Work {
    pub stream_inner_scroll: usize,
    pub stream_new_below: usize,
    pub private_inner_scroll: usize,
    pub themes_filter: String,
    pub themes_filtering: bool,
    pub mention_selected: usize,
    pub mention_dismissed: bool,
    pub allbots_filter: AllBotsFilter,
    pub bot_settings_id: Option<String>,
    pub bot_settings_selected: usize,
    pub bot_settings_edit: Option<BotFieldEdit>,
    pub question_selected: usize,
    pub question_custom: String,
    pub question_typing_custom: bool,
    pub question_index: usize,
    pub pending_next_run_model: Option<(String, String)>,
}

impl T6Work {
    pub fn reset_question_ui(&mut self) {
        self.question_selected = 0;
        self.question_custom.clear();
        self.question_typing_custom = false;
        self.question_index = 0;
    }
}
