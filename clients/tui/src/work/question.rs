use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionOption {
    pub label: String,
    pub detail: String,
    pub recommended: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionCard {
    pub id: String,
    pub bot: String,
    pub prompt: String,
    pub required: bool,
    pub options: Vec<QuestionOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnsweredQuestion {
    pub id: String,
    pub bot: String,
    pub prompt: String,
    pub answer: String,
}

pub fn parse_question(record: &Value) -> Option<QuestionCard> {
    let kind = record.get("type").and_then(Value::as_str)?;
    if kind != "run.question" && kind != "question.asked" {
        return None;
    }
    let payload = record.get("payload")?;
    let id = payload
        .get("question_id")
        .or_else(|| payload.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("q-1")
        .to_string();
    let prompt = payload
        .get("prompt")
        .or_else(|| payload.get("question"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    if prompt.is_empty() {
        return None;
    }
    let bot = payload
        .get("bot_name")
        .or_else(|| payload.get("bot_id"))
        .and_then(Value::as_str)
        .unwrap_or("Hutch")
        .to_string();
    let required = payload
        .get("required")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let options = parse_question_options(payload);
    Some(QuestionCard {
        id,
        bot,
        prompt,
        required,
        options,
    })
}

fn parse_question_options(payload: &Value) -> Vec<QuestionOption> {
    let Some(arr) = payload.get("options").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|opt| {
            let label = opt.get("label").and_then(Value::as_str)?.trim().to_string();
            let detail = opt
                .get("detail")
                .or_else(|| opt.get("description"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let recommended = opt
                .get("recommended")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(QuestionOption {
                label,
                detail,
                recommended,
            })
        })
        .collect()
}

pub fn parse_answered(record: &Value) -> Option<AnsweredQuestion> {
    if record.get("type").and_then(Value::as_str) != Some("question.answered") {
        return None;
    }
    let payload = record.get("payload")?;
    let id = payload
        .get("question_id")
        .or_else(|| payload.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("q-1")
        .to_string();
    let prompt = payload
        .get("prompt")
        .or_else(|| payload.get("question"))
        .and_then(Value::as_str)
        .unwrap_or("Question")
        .to_string();
    let answer = payload
        .get("answer")
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    let bot = payload
        .get("bot_name")
        .or_else(|| payload.get("bot_id"))
        .and_then(Value::as_str)
        .unwrap_or("Hutch")
        .to_string();
    Some(AnsweredQuestion {
        id,
        bot,
        prompt,
        answer,
    })
}

pub fn pending_questions(records: &[Value]) -> Vec<QuestionCard> {
    let mut answered = Vec::new();
    let mut asked = Vec::new();
    for rec in records {
        if let Some(ans) = parse_answered(rec) {
            answered.push(ans.id);
        } else if let Some(q) = parse_question(rec) {
            asked.push(q);
        }
    }
    asked
        .into_iter()
        .filter(|q| !answered.contains(&q.id))
        .collect()
}
