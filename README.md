<div align="center">

<img src="dashboard/static/favicon.svg" width="80" alt="">

# Veille

**Self-hosted monitoring for Laravel. One command, one program, no database to install.**

[![CI](https://github.com/fouteox/veille/actions/workflows/ci.yml/badge.svg)](https://github.com/fouteox/veille/actions/workflows/ci.yml)
[![Packagist](https://img.shields.io/packagist/v/fouteox/veille)](https://packagist.org/packages/fouteox/veille)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/issues-dark.png">
  <img src="docs/images/issues-light.png" alt="The issues of an application, the most recent first">
</picture>

</div>

## Why Veille

- **Everything in one place.** Requests, jobs, commands, scheduled tasks, SQL queries, outgoing requests and errors, linked
  by trace.
- **It tells you what to fix.** Errors, slow routes, N+1 queries and tasks that did not run become issues, and
  [alerts](docs/alerts.md) without any threshold to set.
- **Your data stays with you.** Values, emails, tokens and addresses are masked inside your application, before they leave
  it.
- **It stays out of the way.** The package never waits for Veille, and an outage of Veille never reaches your application.
- **Nothing to run beside it.** A single program of about 12 MB, with SQLite inside.
- **In English and in French**, light or dark, on a computer or a phone.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/trace-dark.png">
  <img src="docs/images/trace-light.png" alt="The timeline of a trace: a request, its queries, its job and its error">
</picture>

## Installation

In a Laravel 13 application, with PHP 8.4 or later:

```bash
composer require fouteox/veille
php artisan veille
```

The second command downloads Veille, starts it and prints the address of the dashboard. Visit a page of your application:
its route appears within seconds.

[Laravel for Go](docs/laravel-go.md) and [Laravel for Rust](docs/laravel-rust.md) have their
own packages.

Veille also runs [with Docker](docs/docker.md) and [in Kubernetes](docs/kubernetes.md), on Linux and on Macs
with Apple silicon.

## Documentation

| | |
|---|---|
| [Installation](docs/installation.md) | [Laravel](docs/laravel.md), [Laravel for Go](docs/laravel-go.md), [Laravel for Rust](docs/laravel-rust.md), [Docker](docs/docker.md) and [Kubernetes](docs/kubernetes.md) |
| [Domains and other machines](docs/network.md) | A domain name, a relay on another machine |
| [Update, back up, uninstall](docs/maintenance.md) | |
| [Configuration](docs/configuration.md) | Every setting. None is required |
| [Alerts](docs/alerts.md) | What Veille tells you, by webhook or email |
| [Architecture](docs/architecture.md) | How it works, what was chosen and why |
| [Protocol](docs/protocol.md) | What the package sends to Veille |
| [Benchmarking](docs/benchmarking.md) | What Veille costs to a request |

## How Veille is made

Veille is coded by an AI agent, supervised by a human.

It is an independent project, neither affiliated with Laravel nor approved by it. Laravel is a trademark of Laravel
Holdings, Inc.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first, and [SECURITY.md](SECURITY.md) for a vulnerability. Changes are listed in the
[releases](https://github.com/fouteox/veille/releases).

## License

Veille is open source under the [MIT license](LICENSE).
