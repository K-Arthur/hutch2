/// How a command ended badly: what to tell the person, and the exit status to
/// leave with. Almost every failure is status 1; `serve` has one that a client
/// acts on (see `instance::OCCUPIED_EXIT`).
#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub code: i32,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { message, code: 1 }
    }
}
