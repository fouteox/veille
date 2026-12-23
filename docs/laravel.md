# Laravel

The package needs Laravel 13.16 and PHP 8.4, or later.

## Install

In the application:

```bash
composer require fouteox/veille
php artisan veille
```

The second command downloads the program, starts it and prints the address of the dashboard. Open a page of your
application: its route appears within seconds. `php artisan veille:url` prints the address again.

From then on, `composer dev` also starts Veille.

If Veille runs in [Docker](docker.md) or [Kubernetes](kubernetes.md), only run the first command. The package finds
Veille in `/run/veille`. If you tried `php artisan veille` before, delete `storage/veille`, or the application keeps
sending there.

## On a server

Let the tool that runs your queue workers also run `php artisan veille`: a background process in Forge or Ploi,
Supervisor, or systemd:

```ini
# /etc/systemd/system/veille.service, then: systemctl enable --now veille
[Service]
User=www-data
WorkingDirectory=/var/www/application
ExecStart=/usr/bin/php artisan veille
Restart=always

[Install]
WantedBy=multi-user.target
```

- Run every Veille command as the user of this service, even the first time: `sudo -u www-data php artisan veille`. If
  another user started it first, stop it and run `sudo chown -R www-data storage/veille`.
- End each deployment with `php artisan reload`, as the same user. It restarts Veille in the version of the package.
- The program and its data are in `storage/veille`, which Git ignores. If each deployment creates a new folder, share
  `storage` between them, as Forge and Deployer do.
- The command needs the `pcntl` and `posix` extensions, in the PHP of the command line only.
- Several applications on the same machine each run their own Veille, on ports 8345, 8346 and so on.

## Check the connection

When the package cannot reach Veille, it stays silent rather than disturb the application. This command says what is
wrong. Run it as the user of PHP:

```bash
sudo -u www-data php artisan veille:check
```

An application that was already running has to load the package: run `php artisan reload`, then reload PHP-FPM, for
example with `sudo systemctl reload php8.4-fpm`.

With a [relay](network.md#an-application-on-another-machine) configured in this `.env` file, the command only checks the
relay. The log of the relay says whether it reaches Veille.

## Settings

Set them in the `.env` file of the application. `php artisan vendor:publish --tag=veille-config` copies them to
`config/veille.php`. The [settings common to all packages](configuration.md#packages) apply, and Laravel has two more:

| Setting | Default | What it does |
|---|---|---|
| `VEILLE_FPM_PERSISTENT` | `false` | Keeps the connection to Veille open between two PHP-FPM requests |
| `VEILLE_BINARY` | downloaded | Path of a program that you compiled, for `php artisan veille` |

## Packages that use Guzzle

Requests sent with Laravel's `Http` client are recorded without any setting. For those of packages that use Guzzle
directly, add this line to `boot()` in `app/Providers/AppServiceProvider.php`:

```php
\GuzzleHttp\Utils::setDefaultHandlerFactory(\Veille\GuzzleHandler::create(...));
```

It needs Guzzle 8.5 or later. Packages that choose their own handler, or that call cURL themselves, are not recorded.
