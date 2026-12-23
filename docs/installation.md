# Installation

Veille has two parts:

- **a package**, which you add to your application. It records requests, jobs, commands, scheduled tasks, queries,
  outgoing requests and errors;
- **the program**, which receives them, stores them and serves the dashboard.

Start with the package of your framework:

| Framework | Requires |
|---|---|
| [Laravel](laravel.md) | Laravel 13.16 and PHP 8.4 |
| [Laravel for Go](laravel-go.md) | Laravel for Go 0.5 |
| [Laravel for Rust](laravel-rust.md) | Laravel for Rust 0.5 |

Then choose where the program runs, on Linux (x86-64 or ARM64) or on a Mac with Apple silicon:

| Where | When |
|---|---|
| [In a Laravel application](laravel.md#install) | You want two commands and no container. PHP only |
| [In Docker](docker.md) | You already use Docker, Compose, Sail, Coolify or Dokploy |
| [In Kubernetes](kubernetes.md) | k3s, or any other cluster |

One installation monitors one application. If the application runs on several machines, each of them gets
[a relay](network.md#an-application-on-another-machine).

You can stop there: no setting is required. [Configuration](configuration.md) lists what you can change, from the
retention to the sampling rate, and [Alerts](alerts.md) explains how to be told about a problem.
