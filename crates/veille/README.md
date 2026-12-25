# Veille for Laravel for Rust

This crate sends the requests, jobs, commands and scheduled tasks of a [Laravel for
Rust](https://crates.io/crates/laravel-rust) application to [Veille](https://github.com/fouteox/veille), a self-hosted
monitoring tool. Queries, outgoing requests and errors are included, linked by trace.

```bash
cargo add veille
```

```rust,no_run
use laravel::Application;
use veille::laravel::VeilleServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(VeilleServiceProvider::new());
});
```

The crate sends from its own thread, and no request waits for it. SQL values are masked before they leave the process. A
name without quotes in an error message, or in the lines of the log before it, is not: `VEILLE_MASK_MESSAGES=true` masks
the whole message and sends no line.

You also need a running Veille: see the [installation guide](https://veille.fadogen.app/docs/laravel-rust/). The
[settings](https://veille.fadogen.app/docs/configuration/#packages) are all optional.

Veille is an independent project, not affiliated with or endorsed by Laravel. Laravel is a trademark of Laravel
Holdings, Inc.
