# Veille, Nightwatch and other tools

Veille is an open source alternative to [Laravel Nightwatch](https://laravel.com/nightwatch) that you run on your own
server. It is an independent project, not affiliated with Laravel. This page describes the other tools as they were in
December 2026: check their own sites before you choose.

| Tool | Where it runs and keeps its data | Price and license |
|---|---|---|
| Veille | On your server, in SQLite | Free, MIT |
| Nightwatch | On Laravel's servers, in the region that you choose | A free plan, then paid ones |
| Pulse | In your application, with MySQL, MariaDB or PostgreSQL | Free, MIT |
| Telescope | In your application, with its database or another one | Free, MIT |
| Sentry, self-hosted | On your server, with the databases that it starts | Free, [Fair Source](https://github.com/getsentry/self-hosted/blob/master/LICENSE.md) |

## Nightwatch

Nightwatch and Veille answer the same questions: which requests, jobs, commands and scheduled tasks fail or are slow,
and which queries, outgoing requests and lines of the log go with them. Both group errors and slow routes into issues,
which a coding assistant can read.

Choose Nightwatch if:

- you do not want to host the dashboard and its data. Nightwatch is
  [fully managed](https://laravel.com/nightwatch/pricing) by the team behind Laravel: you only run its agent;
- you also want to follow your mail, your notifications and your cache, which Veille does not record;
- you want an issue for each slow job too, or your own thresholds. Veille has neither;
- your team needs one account for each person, or wants to assign issues. Veille has a single password;
- you want to see which users met an error. Veille only counts them;
- your application uses a version of Laravel older than 13.17, or of PHP older than 8.4.

Choose Veille if:

- what your application does must stay on your server;
- you want neither a subscription nor a quota of events;
- you also have applications in [Laravel for Go](laravel-go.md), [Laravel for Rust](laravel-rust.md) or
  [Symfony](symfony.md): one Veille monitors them all.

## Pulse

[Pulse](https://laravel.com/docs/pulse) adds a dashboard to your application, with its slow routes, slow jobs and most
active users. It shows totals, not what happened in one request.

Choose Pulse if these totals are enough, or to follow your cache and the processor, memory and disk of your servers.
Choose Veille to go from an error or a slow route to the request behind it, and to be [alerted](alerts.md) of new
errors.

## Telescope

[Telescope](https://laravel.com/docs/telescope) shows each request in detail while you develop, with its mail, dumps,
models and cache. It is made for local development more than for production.

The two do not compete: use Telescope where you write the code, and Veille where your users are.

## Sentry

[Sentry](https://sentry.io) follows errors and performance in many languages, in browsers and in mobile applications. It
is a hosted service, with a free plan. You can also host it yourself: it then starts many services with Docker Compose,
and [asks for a larger server](https://develop.sentry.dev/self-hosted/).

Choose Sentry if you also want the errors of your JavaScript, or if you monitor more than Laravel and Symfony. Choose
Veille if these two are enough and you want a single program to host.

## Before you choose Veille

Veille is young: its first version came out in December 2026. Read its [known limits](limits.md), then try the
[online demo](https://veille.fadogen.app/demo/), which has made-up data and nothing to install.
