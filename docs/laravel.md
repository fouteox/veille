# Laravel for PHP

The package needs Laravel 13.17 and PHP 8.4, or later.

## Install

On a server, first read [On a server](#on-a-server): the user who runs these commands matters.

In the application (skip the second command if Veille runs in [Docker](docker.md) or [Kubernetes](kubernetes.md)):

```bash
composer require fouteox/veille
php artisan veille
```

The second command downloads Veille, starts it and prints the address of the dashboard. Open a page of your application:
its route appears within seconds. `php artisan veille:url` prints the address again.

Set `APP_NAME` before you start Veille. An application that changes its name later [starts again without its
history](installation.md#several-applications), and the dashboard still opens on the former name, which cannot be
removed.

`php artisan dev` now starts Veille too, and so does `composer dev` if it runs this command. To leave Veille out, call
`\Illuminate\Foundation\DevCommands::except('veille')` in the `boot()` method of a service provider.

If you move from `php artisan veille` to Docker, stop it and delete `storage/veille` with the data it holds. Otherwise,
the package keeps sending there.

## On a server

Run `php artisan veille` with the process manager that already runs your queue workers, such as Supervisor, systemd, or
a background process in Forge or a daemon in Ploi. For example, with systemd:

```ini
# /etc/systemd/system/veille.service, then: systemctl enable --now veille
[Unit]
StartLimitIntervalSec=0

[Service]
User=www-data
WorkingDirectory=/var/www/application
ExecStart=/usr/bin/php artisan veille
Restart=always
RestartSec=1

[Install]
WantedBy=multi-user.target
```

- The dashboard only listens on the server. [Open it from your computer or your
  phone](network.md#open-the-dashboard-from-another-computer), with or without a domain name.
- Run every Veille command as the user of this service, even the first time: `sudo -u www-data php artisan veille`. If
  another user started it first, stop it and run `sudo chown -R www-data storage/veille`.
- After installing, run `php artisan reload` and reload PHP-FPM, for example with `sudo systemctl reload php8.4-fpm`, so
  that running processes load the package.
- End each deployment with `php artisan reload`, as the same user. It restarts Veille at the version of the package. It
  says "DONE" even if Veille did not restart: `php artisan veille:restart` then gives the reason, or says that Veille is
  not running. In that case, read the log of the service, for example with `journalctl -u veille`.
- The program and its data are in `storage/veille`, which Git ignores. If each deployment creates a new folder, share
  `storage` between deployments. Deployer does it by itself. In Forge, check that `storage` is among the shared paths.
- PHP on the command line needs the `pcntl` and `posix` extensions. PHP-FPM does not.
- Several applications on the same machine can [share one Veille](installation.md#several-applications). Otherwise, each
  one runs its own, on ports 8345, 8346 and so on. `VEILLE_LISTEN` sets another address.

## Check the connection

The package logs nothing and throws nothing when it cannot reach Veille. To find out why, run this command as the user
of PHP-FPM:

```bash
sudo -u www-data php artisan veille:check
```

In a container: `docker compose exec --user www-data app php artisan veille:check`, with the service and the user of
your application.

In Kubernetes, or with a [relay](network.md#an-application-on-another-machine), the command only checks the connection
to the relay. The log of the relay says whether it reaches Veille.

## Settings

Set them in the `.env` file of the application, or publish `config/veille.php` with
`php artisan vendor:publish --tag=veille-config`. The [settings common to all packages](configuration.md#packages)
apply. An empty `VEILLE_SOCKET` turns the package off, and `VEILLE_RELEASE` defaults to the commit seen by the last
`composer install`: set it empty to show none. Laravel for PHP has two more settings:

| Setting | Default | What it does |
|---|---|---|
| `VEILLE_FPM_PERSISTENT` | `false` | Keeps the connection to Veille open between two PHP-FPM requests. Each process then holds one |
| `VEILLE_BINARY` | downloaded | Path of a program that you compiled, for `php artisan veille` |

## Packages that use Guzzle

Requests sent with Laravel's `Http` client are recorded automatically. To also record those that packages send with
Guzzle directly, add this line to `boot()` in `app/Providers/AppServiceProvider.php`:

```php
\GuzzleHttp\Utils::setDefaultHandlerFactory(\Veille\GuzzleHandler::create(...));
```

This needs Guzzle 8.5 or later. Requests from packages that set their own Guzzle handler, or that call cURL directly,
are not recorded.

## What is not recorded

Besides [what no package records](limits.md#what-no-package-records):

- A command that never ends, such as `queue:work` or `mcp:start`, one that waits for you, such as `tinker`, and a
  deployment command that succeeds, such as `migrate`.
- A job attempt or a command killed by the system.
- With Octane on Swoole, a request stopped by `max_execution_time`, and what `Octane::concurrently()` runs, except its
  errors.
- How long a job waited after its first attempt, or if it belongs to a batch or was dispatched inside a transaction.
- The user of a guard that is not the default one, on a route without `auth:<guard>` middleware.
- What a queue worker reports between two jobs, and the visits that receive the page of `php artisan down`.
- An exception with its own `report()` method, or a `->stop()` on its reporting, unless it makes a request, job or
  scheduled task fail.
- A failed query whose error the application does not report, the duration of a query that fails, and what uses PDO
  directly.
- What happens before the package starts: an error in the configuration or in the `register()` method of a provider, and
  a command when the application cannot start.
- The line of an error in a Blade view. The issue only names the view.
- A task between 2 and 3 in the morning that Laravel skips when summer time begins, if `app.schedule_timezone` is set.
- Which page of Laravel Folio was visited: all of them share one route.
- A line written with `Log::getLogger()`, which goes around the events of Laravel.

A scheduled task has the name of its command, without the options. If several tasks have the same name but not the same
schedule, each also takes its own, such as `artisan reports:send (0 2 * * *)`. Name those that share a schedule too, or
run a closure, with `->description()`.

The closures of `Concurrency::run()` appear as commands in the trace, but not in the list of commands, and their errors
appear twice. A command that calls `exit()` counts as failed. On macOS, PHP needs the `sockets` extension, or an event
larger than 8 KiB is lost. Homebrew and Herd include it.
