<div align="center">

<img src="dashboard/static/favicon.svg" width="80" alt="">

# Veille

Self-hosted monitoring for Laravel

[veille.fadogen.app](https://veille.fadogen.app)

[![CI](https://github.com/fouteox/veille/actions/workflows/ci.yml/badge.svg)](https://github.com/fouteox/veille/actions/workflows/ci.yml)
[![Packagist](https://img.shields.io/packagist/v/fouteox/veille)](https://packagist.org/packages/fouteox/veille)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/issues-dark.png">
  <img src="docs/images/issues-light.png" alt="The issues of an application">
</picture>

</div>

Veille shows the requests, jobs, commands and scheduled tasks of your Laravel application, with their SQL queries and
errors. You add a package to the application and run one program, which keeps its data in SQLite.

## What it does

Errors, slow routes, N+1 queries and scheduled tasks that did not run are grouped into issues, which you resolve or
ignore. The trace of a request shows its queries, its outgoing requests and the jobs that it started.

- Veille [alerts you](docs/alerts.md) by webhook or email when a new error appears, the scheduler stops or requests dry
  up.
- SQL values are masked in your application, before anything is sent. So are quoted values, emails, tokens, IP addresses
  and long numbers in error messages. An unquoted name stays visible, unless you [mask the whole
  message](docs/configuration.md#packages).
- The package does not wait for Veille. When Veille is down, your application keeps working, and the lost events are
  counted.
- Your coding assistant can [read the issues, traces and slow queries](docs/assistants.md), if you let it.
- Every setting is optional. Environment variables change the [retention, sampling, masking and
  more](docs/configuration.md).
- The dashboard works on phones, in English or French, with a light and a dark theme.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/trace-dark.png">
  <img src="docs/images/trace-light.png" alt="The timeline of a trace: a request, its queries, its job and its error">
</picture>

## Installation

In an application with Laravel 13.17 and PHP 8.4, or later:

```bash
composer require fouteox/veille
php artisan veille
```

The second command downloads Veille, starts it and prints the address of the dashboard. Visit a page of your
application: its route appears within seconds.

There are also packages for [Laravel for Go](docs/laravel-go.md) and [Laravel for Rust](docs/laravel-rust.md).

Veille runs [with Docker](docs/docker.md), [in Kubernetes](docs/kubernetes.md) or, for a PHP application, with the
Artisan command above. It supports Linux, and Macs with Apple silicon.

## Documentation

[veille.fadogen.app](https://veille.fadogen.app/docs/installation/) describes the latest release. The pages below follow
this branch:

- [Installation](docs/installation.md): [Laravel](docs/laravel.md), [Laravel for Go](docs/laravel-go.md), [Laravel for
  Rust](docs/laravel-rust.md), [Docker](docs/docker.md), [Kubernetes](docs/kubernetes.md)
- [Remote access and relays](docs/network.md): an SSH tunnel, a domain name, an application on another machine
- [Update, back up, uninstall](docs/maintenance.md)
- [Known limits](docs/limits.md)
- [Configuration](docs/configuration.md), [alerts](docs/alerts.md) and [coding assistants](docs/assistants.md)
- [Architecture](docs/architecture.md), [protocol](docs/protocol.md) and [benchmarking](docs/benchmarking.md)

## How Veille is made

Veille is coded by an AI agent, supervised by a human.

It is an independent project, not affiliated with or endorsed by Laravel. Laravel is a trademark of Laravel Holdings,
Inc.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). To report a vulnerability, follow [SECURITY.md](SECURITY.md). Each
[release](https://github.com/fouteox/veille/releases) lists its changes.

## License

Veille is open source under the [MIT license](LICENSE).
