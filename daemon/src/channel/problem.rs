use crate::json::Json;

#[derive(Clone, Debug)]
pub(crate) struct Problem {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl Problem {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable: false,
        }
    }

    pub fn retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("code", Json::string(&self.code)),
            ("message", Json::string(&self.message)),
            ("retryable", Json::from(self.retryable)),
        ])
    }
}
