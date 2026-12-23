# Veille for Laravel for Rust

Shows in [Veille](https://github.com/fouteox/veille) what a [Laravel for Rust](https://crates.io/crates/laravel-rust) application
does: its requests, jobs, commands and scheduled tasks, with their queries, outgoing requests and errors, linked by trace.

```bash
cargo add veille --git https://github.com/fouteox/veille
```

```rust,no_run
use laravel::Application;
use veille::laravel::VeilleServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(VeilleServiceProvider::new());
});
```

It never blocks the application nor fails it, and masks every value before it leaves the process.

[Installation](https://github.com/fouteox/veille/blob/main/docs/installation.md#laravel-for-rust) starts Veille itself, and
[Configuration](https://github.com/fouteox/veille/blob/main/docs/configuration.md#laravel-for-rust) lists the settings.
None is required.

Veille is an independent project, neither affiliated with Laravel nor approved by it. Laravel is a trademark of Laravel
Holdings, Inc.
