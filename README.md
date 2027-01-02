<div align="center">

<img src="dashboard/static/favicon.svg" width="80" alt="">

# Veille

Self-hosted monitoring for Laravel and Symfony

[veille.fadogen.app](https://veille.fadogen.app)

[![CI](https://github.com/fouteox/veille/actions/workflows/ci.yml/badge.svg)](https://github.com/fouteox/veille/actions/workflows/ci.yml)
[![Packagist](https://img.shields.io/packagist/v/fouteox/veille)](https://packagist.org/packages/fouteox/veille)
[![Go Reference](https://pkg.go.dev/badge/github.com/fouteox/veille/go.svg)](https://pkg.go.dev/github.com/fouteox/veille/go)
[![crates.io](https://img.shields.io/crates/v/veille)](https://crates.io/crates/veille)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/issues-dark.png">
  <img src="docs/images/issues-light.png" alt="The issues of an application: an error that came back, a failure, a slow route, an N+1 query and a missed task">
</picture>

</div>

Veille shows the requests, jobs, commands and scheduled tasks of your applications, with their SQL queries and errors.
It supports [Laravel for PHP](https://laravel.com), [Laravel for Go](https://github.com/laravel/go-framework), [Laravel
for Rust](https://crates.io/crates/laravel-rust) and [Symfony](https://symfony.com). You add a package to each
application and run one program, which keeps its data in SQLite. It is an open source alternative to Laravel Nightwatch:
see [how they compare](https://veille.fadogen.app/docs/alternatives/).

## What it does

Errors, slow routes, N+1 queries and scheduled tasks that did not run are grouped into issues, which you resolve or
ignore. The issue of an error shows its stack trace and the last lines of the log before it. The trace of a request shows
its queries, its outgoing requests and the jobs that it started.

- One installation monitors [several applications](https://veille.fadogen.app/docs/installation/#several-applications),
  whatever their framework.
- Veille can also keep [the whole log](https://veille.fadogen.app/docs/configuration/#the-whole-log) and search it.
- Veille [alerts you](https://veille.fadogen.app/docs/alerts/) by webhook or email when a new error appears, the
  scheduler stops or requests stop arriving.
- SQL values are masked in your application, before anything is sent. So are quoted values, emails, most tokens, IP
  addresses and long numbers in error messages and in the log, but not the class, table or column that a known error
  names. An unquoted name stays visible, unless you
  [mask the whole message](https://veille.fadogen.app/docs/configuration/#packages).
- The package does not wait for Veille. When Veille is down, your application keeps working, and the lost events are
  counted.
- Your coding assistant can [read the issues, traces and slow queries](https://veille.fadogen.app/docs/assistants/), if
  you let it.
- Every setting is optional. Environment variables change the [retention, sampling, masking and
  more](https://veille.fadogen.app/docs/configuration/).
- The dashboard works on phones, in English or French, with a light and a dark theme. You can open it from your computer
  or your phone [without a domain name](https://veille.fadogen.app/docs/network/#open-the-dashboard-from-another-computer).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/trace-dark.png">
  <img src="docs/images/trace-light.png" alt="The timeline of a trace: a request, its queries, its job and its error">
</picture>

## Installation

### 1. Add the package for your framework

**Laravel for PHP** 13.17 or later, or **Symfony** 7.4 or later, with PHP 8.4 or later:

```bash
composer require fouteox/veille
```

**Laravel for Go** 0.5 or later:

```bash
go get github.com/fouteox/veille/go
```

```go
// main.go
import veille "github.com/fouteox/veille/go"

func main() {
	laravel.Run(veille.Monitor(bootstrap.Options()))
}
```

**Laravel for Rust** 0.5, 0.6 or 0.7:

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

### 2. Start Veille

With Docker, on the Linux machine that runs the application:

```bash
docker run --detach --name veille --restart unless-stopped --publish 127.0.0.1:8345:8345 \
  --volume veille:/var/lib/veille --volume /run/veille:/run/veille ghcr.io/fouteox/veille
docker exec veille veille url
```

Without Docker, on Linux or a Mac with Apple silicon, run `php artisan veille` in a Laravel application or
`php bin/console veille` in a Symfony one, or download [the
program](https://veille.fadogen.app/docs/installation/#the-program-alone) for Go and Rust.

Veille prints the address of the dashboard. Restart your application and visit one of its pages: its route appears
within seconds.

If the application itself runs in containers, follow the guide for [Docker
Compose](https://veille.fadogen.app/docs/docker/) or [Kubernetes](https://veille.fadogen.app/docs/kubernetes/).

## Documentation

The full documentation is on [veille.fadogen.app](https://veille.fadogen.app/docs/installation/), in English and
[French](https://veille.fadogen.app/fr/docs/installation/):

- [Laravel for PHP](https://veille.fadogen.app/docs/laravel/), [Laravel for
  Go](https://veille.fadogen.app/docs/laravel-go/), [Laravel for Rust](https://veille.fadogen.app/docs/laravel-rust/)
  and [Symfony](https://veille.fadogen.app/docs/symfony/): settings, and what is not recorded
- [Configuration](https://veille.fadogen.app/docs/configuration/), [alerts](https://veille.fadogen.app/docs/alerts/) and
  [coding assistants](https://veille.fadogen.app/docs/assistants/)
- [Remote access and relays](https://veille.fadogen.app/docs/network/): an SSH tunnel, Tailscale, a domain name, an
  application on another machine
- [Update, back up, uninstall](https://veille.fadogen.app/docs/maintenance/) and
  [known limits](https://veille.fadogen.app/docs/limits/)
- [Personal data](https://veille.fadogen.app/docs/personal-data/): what Veille keeps, and how to erase it
- [Architecture](https://veille.fadogen.app/docs/architecture/), [protocol](https://veille.fadogen.app/docs/protocol/)
  and [benchmarking](https://veille.fadogen.app/docs/benchmarking/)

The site describes the latest release. The pages for the next one are in [docs/](docs/).

## How Veille is made

Veille is coded by an AI agent, supervised by a human.

It is an independent project, not affiliated with or endorsed by Laravel or Symfony. Laravel is a trademark of Laravel
Holdings, Inc. Symfony is a trademark of Symfony SAS.

## Contributing

For a question, a bug or an idea, [open an issue](https://github.com/fouteox/veille/issues/new/choose). To change the
code, see [CONTRIBUTING.md](CONTRIBUTING.md). To report a vulnerability, follow [SECURITY.md](SECURITY.md). Each
[release](https://github.com/fouteox/veille/releases) lists its changes.

## License

Veille is open source under the [MIT license](LICENSE). The Linux program contains the GNU C Library, under the
LGPL-2.1.
