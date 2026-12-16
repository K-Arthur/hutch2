use std::fmt;

#[derive(Clone, Debug)]
pub struct ProposalError {
    pub code: &'static str,
    pub message: String,
}

impl ProposalError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn status(&self) -> u16 {
        match self.code {
            "private_proposal_refused" => 403,
            "run_not_found" | "unknown_skill" | "unknown_proposal" => 404,
            "run_not_completed" | "skill_exists" | "proposal_stale" | "proposal_requires_once" => {
                409
            }
            "invalid_proposal" | "invalid_draft" => 400,
            _ => 502,
        }
    }
}

impl fmt::Display for ProposalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ProposalError {}
