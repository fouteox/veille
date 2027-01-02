# Veille, Nightwatch and other tools

Veille is an open source alternative to [Laravel Nightwatch](https://laravel.com/nightwatch) that you run on your own
server. It is an independent project, not affiliated with Laravel. This page describes the other tools as they were in
January 2027: check their own sites before you choose.

| Tool | Where it runs and keeps its data | Price and license |
|---|---|---|
| Veille | On your server, in SQLite | Free, MIT |
| Nightwatch | On Laravel's servers, in the region that you choose | A free plan, then paid ones |
| LaraOwl, self-hosted | On your server, with PostgreSQL, MySQL or MariaDB | Free, Apache 2.0 |
| NightOwl | The data in your PostgreSQL, the dashboard on NightOwl's servers | Paid plans, and an MIT agent |
| Pulse | In your application, with MySQL, MariaDB or PostgreSQL | Free, MIT |
| Telescope | In your application, with its database or another one | Free, MIT |
| Messenger Monitor | In your Symfony application, with its database | Free, MIT |
| Sentry, self-hosted | On your server, with the databases that it starts | Free, [Fair Source](https://github.com/getsentry/self-hosted/blob/master/LICENSE.md) |

## Nightwatch

Nightwatch and Veille answer the same questions: which requests, jobs, commands and scheduled tasks fail or are slow,
and which queries, outgoing requests and lines of the log go with them. Both group errors and slow routes into issues,
which a coding assistant can read.

Choose Nightwatch if:

- you do not want to host the dashboard and its data. Nightwatch is
  [fully managed](https://laravel.com/nightwatch/pricing) by the team behind Laravel: you only run its agent;
- you also want to follow your mail, your notifications and your cache, which Veille does not record;
- you also want an issue for each slow job, command or scheduled task, or your own thresholds. Veille has neither;
- your team needs one account for each person, or wants to assign issues. Veille has a single password;
- you want to see which users met an error. Veille only counts them;
- your application uses a version of Laravel older than 13.17, or of PHP older than 8.4.

Choose Veille if:

- what your application does must stay on your server;
- you want neither a subscription nor a quota of events;
- you also have applications in [Laravel for Go](laravel-go.md), [Laravel for Rust](laravel-rust.md) or
  [Symfony](symfony.md): one Veille monitors them all. Nightwatch only supports Laravel, but a [bundle by a third
  party](https://packagist.org/packages/ondrejmirtes/nightwatch-bundle) sends it the data of your Symfony applications.

## LaraOwl

[LaraOwl](https://github.com/laraowl/laraowl) is the closest to Veille: it is open source, you host it yourself, and it
monitors applications in Laravel for PHP, Laravel for Go and Laravel for Rust. It is a Laravel application, which you
run with its database, a queue worker, a WebSocket server and a scheduler. It also exists as a paid hosted service.

Choose LaraOwl if:

- your team needs one account for each person, with roles;
- you also want to follow your mail, your notifications and your cache, to check that your site answers, or to hear of
  vulnerable packages;
- you want your own thresholds, or to see which users met an error;
- your application uses a version of Laravel older than 13.17, or of PHP older than 8.4.

Choose Veille if:

- you want a single program to host, without a database server;
- you also have applications in [Symfony](symfony.md).

## NightOwl

[NightOwl](https://usenightowl.com) monitors your Laravel application with the package of Nightwatch, and keeps the data
in a PostgreSQL database that you provide. Its dashboard is a hosted service, which connects to this database with the
credentials that you give it: the database must be reachable from the internet. Its price does not depend on the number
of events.

Its [agent](https://packagist.org/packages/nightowl/agent) is open source and also works without this service. It then
fills the database and sends alerts, but has no dashboard.

Choose NightOwl if:

- you want to keep the data without hosting the dashboard;
- your team needs one account for each person, or wants to assign issues;
- you also want to follow your mail, your notifications and your cache, or to set your own thresholds;
- your application uses a version of Laravel older than 13.17, or of PHP older than 8.4.

Choose Veille if:

- the dashboard must also stay on your server, or your database must not be open to the internet;
- you do not want a subscription;
- you also have applications in Laravel for Go, Laravel for Rust or Symfony.

## Pulse

[Pulse](https://laravel.com/docs/pulse) adds a dashboard to your application, with its slow routes, slow jobs, slow
queries, errors, queues and most active users. It shows totals, not what happened in one request.

Choose Pulse if these totals are enough, or to follow your cache and the processor, memory and disk of your servers.
Choose Veille to go from an error or a slow route to the request behind it, and to be [alerted](alerts.md) of new
errors.

## Telescope

[Telescope](https://laravel.com/docs/telescope) shows each request in detail while you develop, with its mail, dumps,
models and cache. It is made for local development more than for production.

The two do not compete: use Telescope where you write the code, and Veille where your users are.

## Messenger Monitor

[Messenger Monitor](https://github.com/zenstruck/messenger-monitor-bundle) adds to a Symfony application a page with the
workers, transports, schedules and messages of Messenger. It can send a failed message again, which Veille cannot.

Choose it if you only want to follow Messenger. Choose Veille to also see the requests, their queries and their errors,
and to be alerted. The two work well together.

## Sentry

[Sentry](https://sentry.io) follows errors and performance in many languages, in browsers and in mobile applications. It
is a hosted service, with a free plan. You can also host it yourself: it then starts many services with Docker Compose,
and [asks for a larger server](https://develop.sentry.dev/self-hosted/).

Choose Sentry if you also want the errors of your JavaScript, or if you monitor more than Laravel and Symfony. Choose
Veille if these two are enough and you want a single program to host.

## Before you choose Veille

Veille is young: its first version came out in December 2026. Read its [known limits](limits.md), then try the
[online demo](https://veille.fadogen.app/demo/), which has made-up data and nothing to install.
