//! Sends what a Laravel for Rust application does to [Veille](https://github.com/fouteox/veille), a lightweight and
//! self-hosted monitoring: its requests, jobs, commands and scheduled tasks, with their queries, outgoing requests
//! and errors.
//!
//! Its service provider is all there is to add. It never blocks the application nor fails it, and masks every value
//! before it leaves the process.
mod config;
mod entry;
mod masking;
mod provider;
mod recorder;
mod trace;
mod transport;
mod worker;

/// For an application of Laravel for Rust.
pub mod laravel {
    pub use crate::{config::Veille, provider::VeilleServiceProvider};
}
