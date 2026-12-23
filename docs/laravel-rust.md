# Laravel for Rust

The crate needs Laravel for Rust 0.5 or later.

## Install

Start Veille in [Docker](docker.md) or [Kubernetes](kubernetes.md), then add the crate to the application:

```bash
cargo add veille
```

```rust
// src/app.rs
use veille::laravel::VeilleServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(VeilleServiceProvider::new());
})
```

This covers the web server, the queue workers and the scheduler. If they run in containers, mount `/run/veille` in each
of them, as shown for [Docker](docker.md#an-application-in-a-container) and [Kubernetes](kubernetes.md).

## Count the users behind an error

Give the type that your application signs in:

```rust
providers.add(VeilleServiceProvider::new().users::<User>());
```

## Line numbers in stacks

An issue always names the line of the error and the functions that led to it. To also get the line of each call, add
debug information to the release profile:

```toml
# Cargo.toml
[profile.release]
debug = "line-tables-only"
```

The process loads this information at the first error and keeps it. In a small application, memory went from 30 MB to
about 100 MB: plan for it if you set a memory limit.

## Settings

The crate reads the [settings common to all packages](configuration.md#packages) from the environment, with two
differences:

- To stop the crate, set `VEILLE_SOCKET=none`.
- `VEILLE_RELEASE` has no default, because Cargo does not write the commit in the program.

The application can also set them in its code, in the `Veille` section of its configuration.
