use crate::json::Json;

#[derive(Clone, Debug)]
pub(crate) struct Problem {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    pub details: Option<Json>,
}

impl Problem {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable: false,
            details: None,
        }
    }

    pub fn retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }

    pub fn with_details(mut self, details: Json) -> Self {
        self.details = Some(details);
        self
    }

    pub fn to_json(&self) -> Json {
        let mut entries = vec![
            ("code", Json::string(&self.code)),
            ("message", Json::string(&self.message)),
            ("retryable", Json::from(self.retryable)),
        ];
        if let Some(details) = &self.details {
            entries.push(("details", details.clone()));
        }
        Json::object(entries)
    }
}
