# Symfony

The package needs Symfony 7.4 LTS or later, with PHP 8.4 or later. With Doctrine, it needs DoctrineBundle 3 or later.

## Install

On a server, first read [On a server](#on-a-server): the user who runs these commands matters.

In the application (skip the second command if Veille runs in [Docker](docker.md) or [Kubernetes](kubernetes.md)):

```bash
composer require fouteox/veille
php bin/console veille
```

The second command downloads Veille, starts it and prints the address of the dashboard. Open a page of your application:
its route appears within seconds. `php bin/console veille:url` prints the address again.

Symfony Flex enables the bundle. Without Flex, add `Veille\VeilleBundle::class => ['all' => true]` to
`config/bundles.php`.

To start Veille with `symfony serve`, add it to the workers of `.symfony.local.yaml`:

```yaml
workers:
  veille:
    cmd: ['symfony', 'console', 'veille']
```

The other pages of this documentation write `php artisan`, the command of Laravel. The commands of Veille have the same
names in Symfony, after `php bin/console`. Where they write `storage/veille`, read `var/share/prod/veille`, with the
name of your environment, or `var/veille` if `APP_SHARE_DIR` is not set.

If you move from `php bin/console veille` to Docker, stop it and delete this folder with the data it holds. Otherwise,
the package keeps sending there.

## On a server

Run `php bin/console veille` with the process manager that already runs your Messenger workers, such as Supervisor or
systemd. For example, with systemd:

```ini
# /etc/systemd/system/veille.service, then: systemctl enable --now veille
[Unit]
StartLimitIntervalSec=0

[Service]
User=www-data
WorkingDirectory=/var/www/application
ExecStart=/usr/bin/php bin/console veille
Restart=always
RestartSec=1

[Install]
WantedBy=multi-user.target
```

- The dashboard only listens on the server. [Open it from your computer or your
  phone](network.md#open-the-dashboard-from-another-computer), with or without a domain name.
- Run every Veille command as the user of this service, even the first time: `sudo -u www-data php bin/console veille`.
  If another user started it first, stop it and run `sudo chown -R www-data var/share`.
- After installing, run `php bin/console messenger:stop-workers` and reload PHP-FPM, for example with
  `sudo systemctl reload php8.4-fpm`, so that running processes load the package.
- End each deployment with `php bin/console veille:restart`, as the same user. It restarts Veille at the version of the
  package, or says why it cannot.
- The program and its data are in `var/share/prod/veille`, which Git ignores and `cache:clear` keeps. If each deployment
  creates a new folder, share `var/share` between deployments.
- PHP on the command line needs the `pcntl` and `posix` extensions. PHP-FPM does not.

## Check the connection

The package logs nothing and throws nothing when it cannot reach Veille. To find out why, run this command as the user
of PHP-FPM:

```bash
sudo -u www-data php bin/console veille:check
```

In a container: `docker compose exec --user www-data app php bin/console veille:check`, with the service and the user of
your application.

In Kubernetes, or with a [relay](network.md#an-application-on-another-machine), the command only checks the connection
to the relay. The log of the relay says whether it reaches Veille.

## Settings

Set them in the environment of the application, or in its `.env.local` file. The [settings common to all
packages](configuration.md#packages) apply. An empty `VEILLE_SOCKET` turns the package off, and `VEILLE_RELEASE`
defaults to the commit seen by the last `composer install`: set it empty to show none.

- Symfony has no name for an application: when [several applications](installation.md#several-applications) share
  Veille, set `VEILLE_APP_NAME` in each of them.
- `VEILLE_PASSWORD` and the other settings of [Veille](configuration.md#veille) can also be in the secrets of Symfony.
  Those of the package cannot.
- `VEILLE_FPM_PERSISTENT` and `VEILLE_BINARY` work [as in Laravel](laravel.md#settings).

## Messages and scheduled tasks

Veille shows as jobs the messages that a worker of Messenger handles, with the name of their class, and the transport as
their queue. A message belongs to the trace of the request that sent it. The time that it waited is only known for its
first attempt. A message handled at once, without a transport or with `sync://`, is not a job: what it does counts in
the request.

The messages of Scheduler are scheduled tasks. If a schedule sends one to another transport, the worker of this
transport then has a job. When the worker of the scheduler starts again, Veille reports a [task that did not
run](alerts.md) if it has a cron expression without a jitter: Veille cannot know when a period or a random delay ends.

If several tasks have the same name but not the same schedule, each also takes its own, such as
`App\Message\SendReport (0 2 * * *)`. Two messages of the same class with the same cron expression, even in two time
zones, count as one task: give each its own class.

- If a schedule is `stateful`, as `default` is in new applications, these reports wait for the first task that the
  worker runs. The missed tasks of this schedule have none: Symfony runs them itself when the worker starts again.
- A task that keeps the worker for more than five minutes delays the others, and Veille then says that the scheduler has
  stopped. Send long tasks to a transport with its own worker, with `RedispatchMessage`.
- If several workers share the schedules, Veille only sees that all of them stopped, not that one did. Prefer one worker
  for all the schedules: `messenger:consume scheduler_default scheduler_reports`.

## What Veille receives from the log

Veille receives the lines that the application writes with Monolog, whatever the level of its handlers. Those of Symfony
and Doctrine only count from a warning. Deprecations never do, nor do the exceptions that Symfony turns into a 4xx
response. The rest is the same as [everywhere](configuration.md#log-before-an-error).

## What is not recorded

Besides [what no package records](limits.md#what-no-package-records):

- A command that never ends, such as `messenger:consume`, unless an error stops it. One that waits for you, and a
  deployment command that succeeds, such as `cache:clear` or `doctrine:migrations:migrate`.
- A message or a command killed by the system.
- What a message does when `messenger:consume` has the option `--concurrency`, of Symfony 8.2: another process does the
  work. Veille then sees neither its queries nor its real duration.
- The wait and the trace of a message that its transport sends as XML, or, before Symfony 8.2, to an Amazon SQS FIFO
  queue.
- The queries of a connection that does not come from DoctrineBundle, and what uses PDO directly.
- The outgoing requests of a client other than the services of Symfony, such as `HttpClient::create()` or Guzzle.
- The user when `APP_SECRET` is empty, or when nothing in the request asked who the user is.
- What happens before the package starts, such as an error in the configuration.
- The visits that the cache of Symfony (`HttpCache`) answers alone.

A command that calls `exit()` counts as failed. On macOS, PHP needs the `sockets` extension, or an event larger than
8 KiB is lost. Homebrew includes it.
