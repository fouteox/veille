//! The log, on the standard error. It never holds a secret, received data or the text of an HTTP answer.
use tracing::Level;
use tracing_subscriber::{filter::Targets, fmt, prelude::*};

pub fn start() {
    let lines = fmt::layer()
        .with_writer(std::io::stderr)
        .with_target(false)
        // It would report a closed standard error on the standard error, and panic.
        .log_internal_errors(false);
    // A library could log an address or a header.
    let ours = Targets::new().with_target(env!("CARGO_CRATE_NAME"), Level::INFO);
    tracing_subscriber::registry().with(lines).with(ours).init();
}
