//! The real program, started in a folder of its own and used from the outside: command line, sockets and HTTP.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a failed step fails the test"
)]
mod agent;
mod applications;
mod assistants;
mod cli;
mod dashboard;
mod installation;
mod relays;
mod replay;
