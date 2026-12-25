use hutch_daemon::mcp::local;

pub fn run(_args: &[String]) -> Result<(), String> {
    local::serve_stdio()
}
