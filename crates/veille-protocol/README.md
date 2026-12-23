# The protocol of Veille

What a monitored application sends to [Veille](https://github.com/fouteox/veille): its events, their limits and their
encoding. Veille reads them with this crate, and its [client for Rust](https://crates.io/crates/veille) writes them.

An application needs the client, not this crate, whose API changes with the protocol.
