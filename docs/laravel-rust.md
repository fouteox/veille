# Laravel for Rust

The crate needs Laravel for Rust 0.5.

## Install

Start Veille in [Docker](docker.md), in [Kubernetes](kubernetes.md) or [on its own](installation.md#the-program-alone),
then add the crate to the application:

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
of them, as shown for [Docker](docker.md#with-compose) and [Kubernetes](kubernetes.md).

Restart the application and open one of its pages: its route appears in the dashboard within seconds. If not, check that
Veille runs and that the application finds `/run/veille/events.sock`, or the socket that you set in `VEILLE_SOCKET`, in
its container if it has one. The crate itself logs nothing.

## Count affected users

To see how many users an error affects, pass the user type of your application. Call `users` once for each type if there
are several. Veille receives a fingerprint, not the identifier:

```rust
providers.add(VeilleServiceProvider::new().users::<User>());
```

## Line numbers in stack traces

An issue shows the line of an error and the functions that led to it. To also get the line of each call in your code,
add debug information to the release profile, without that of the dependencies:

```toml
# Cargo.toml
[profile.release]
debug = "line-tables-only"

[profile.release.package."*"]
debug = false
```

The process loads this information at the first error and keeps it. In a small application, memory then goes from 28 to
44 MB. With the lines of the dependencies too, it goes from 26 to 196 MB, and the program from 48 to 185 MB. Both grow
with the application: allow for them if you set a memory limit.

## Settings

The crate reads the [settings common to all packages](configuration.md#packages) from the environment, with two
differences:

- To turn the crate off, set `VEILLE_SOCKET=none`.
- `VEILLE_RELEASE` has no default, because Cargo does not write the commit in the program.

You can also set them in code, in the section `veille::laravel::Veille` of the configuration:

```rust
use veille::laravel::Veille;

Application::configure()
    .with_config(|config, _| config.section_mut::<Veille>().release = "1.4.2".to_owned())
```

## What is not recorded

- Anything on Windows, where the application compiles but the crate records nothing.
- How long a job waited. Laravel for Rust does not tell.
- What runs in a `tokio::spawn` task without the span of its request. Add `.instrument(Span::current())` to the task.
- An outgoing request that does not use the HTTP client of Laravel.
- The error of a job whose payload cannot be read, and a failed query whose error the application does not report.
- The duration of a query that fails.
- A deployment command that succeeds, such as `migrate`.

On Linux, a scheduled command belongs to the trace of its task, and its failure is a single issue. The command must be
declared with `schedule.command()`: started by `shell()` or `exec()`, it has a trace of its own and counts apart from its
task. So does every scheduled command on macOS.
