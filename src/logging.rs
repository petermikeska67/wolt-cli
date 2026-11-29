use tracing_subscriber::EnvFilter;

/// Initialize stderr logging so stdout remains pure for CLI tables and `--json`.
/// Never log bearer tokens, refresh tokens, cookies, or Authorization headers.
pub fn init_logging(verbose: bool, quiet: bool) {
    let level = if quiet {
        "error"
    } else if verbose {
        "woltctl=debug,warn"
    } else {
        "woltctl=warn"
    };

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(level));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .without_time()
        .try_init();
}

pub fn redact_secret(raw: &str) -> String {
    if raw.is_empty() {
        return "<empty>".into();
    }
    if raw.len() <= 8 {
        return "[REDACTED]".into();
    }
    format!("{}...[REDACTED]", &raw[..4])
}
