# Laravel for Rust

The crate supports Laravel for Rust 0.5, 0.6 and 0.7. The application needs a database driver among the features of
Laravel, such as `database-sqlite`. Without one, the framework no longer compiles.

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

Build the application again, with its image if it has one. Restart it and open one of its pages: its route appears in
the dashboard within seconds.

Traces that you export with the `OTEL_*` variables still reach your exporter. The crate adds a scheduled task of its
own, `veille:announce-schedule`, which tells Veille when the others must run.

If your application stays on 0.5 or 0.6, `cargo update` can bring 0.7 next to it for this crate. The build then fails
and asks for a database driver, even if you have one. Give both the same version again, here 0.5.0. The next
`cargo update` forgets this choice, so run this command after each one:

```bash
cargo update --package laravel-rust@0.7.0 --precise 0.5.0
```

## Check the connection

The crate logs nothing when it cannot reach Veille. If no route appears, check that Veille runs and that the application
finds `/run/veille/events.sock`, or the socket that you set in `VEILLE_SOCKET`, in its container if it has one.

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
debug = "limited"

[profile.release.package."*"]
debug = false
```

Do not set `strip = true`: the functions would lose their names. With `"line-tables-only"`, the async functions lose
their names, and their errors look new each time their line moves.

At its first error, the process loads what it needs to name the functions, and keeps it. A new application then goes
from about 60 to 80 MB of memory, and to about 95 MB with this profile. The lines of the dependencies would add over
250 MB. Memory grows with the application: allow for it if you set a limit.

## Settings

The crate reads the [settings common to all packages](configuration.md#packages), with two differences:

- To turn the crate off, set `VEILLE_SOCKET=none`. An empty variable counts as a missing one.
- `VEILLE_RELEASE` has no default, because Cargo does not write the commit in the program.

You can also set them in code, in the section `veille::laravel::Veille` of the configuration:

```rust
use veille::laravel::Veille;

Application::configure()
    .with_config(|config, _| config.section_mut::<Veille>().release = "1.4.2".to_owned())
```

## What is not recorded

Besides [what no package records](limits.md#what-no-package-records):

- Anything on Windows, where the application compiles but the crate records nothing.
- How long a job waited. Laravel for Rust does not tell.
- What runs in a `tokio::spawn` task. Use `laravel::task::spawn`, which keeps the link with the request.
  [The whole log](configuration.md#the-whole-log) has the lines of this task too, but without a link to their request.
- The work of a command declared `long_running`, errors included.
- An outgoing request that does not use the HTTP client of Laravel.
- A line that a dependency writes to the log, when its level is lower than an error.
- The error of a job whose payload cannot be read, and a failed query whose error the application does not report.
- The duration of a query that fails.
- A deployment command that succeeds, such as `migrate`.

On Linux, a scheduled command belongs to the trace of its task, and its failure is a single issue. The command must be
declared with `schedule.command()`: started by `shell()` or `exec()`, it has a trace of its own and counts apart from its
task. So does every scheduled command on macOS.

If several scheduled tasks have the same name but not the same schedule, each also takes its own, such as
`reports:send (0 2 * * *)`. Name those that share a schedule too with `.name()`.
