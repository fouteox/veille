#![doc = include_str!("../README.md")]
mod config;
mod entry;
mod journal;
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
