# Installation

| Your case | |
|---|---|
| A Laravel application, on a computer or a server | [Without Docker](#without-docker) |
| Docker, Compose, Sail, Coolify, Dokploy | [Docker](#docker) |
| k3s or another Kubernetes | [Kubernetes](kubernetes.md) |
| A Laravel for Go application | [Laravel for Go](#laravel-for-go) |
| A Laravel for Rust application | [Laravel for Rust](#laravel-for-rust) |

Veille needs Laravel 13.16 and PHP 8.4, or later. It runs on Linux, x86-64 or ARM64, and on Macs with Apple silicon.
One installation follows one application.

## Without Docker

In the application:

```bash
composer require fouteox/veille
php artisan veille
```

- **On your computer**, `composer dev` then starts Veille with the rest, unless the one of Docker already listens in
  `/run/veille`.
- **On a server**, give it to what already runs your queue workers: a background process of Forge or Ploi, Supervisor, or
  systemd as below. End each deployment with `php artisan reload`, under the account that runs Veille: it starts again in
  its new version.
- `php artisan veille:url` prints the address of the dashboard again.
- Several applications on one machine each have their own Veille, on the ports 8345, 8346 and so on.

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

The data and the program are in `storage/veille`, which Git ignores. If each deployment creates a new folder, `storage` must
be shared between them, as Forge and Deployer do. Only the command line of PHP needs the `pcntl` and
`posix` extensions.

On a server, run every command of Veille under the account of its service, the first one included:
`sudo -u www-data php artisan veille`. If another account started it first, stop it and give the folder back with
`sudo chown -R www-data storage/veille`.

## Docker

```bash
docker run --detach --name veille --restart unless-stopped --publish 127.0.0.1:8345:8345 \
  --volume veille:/var/lib/veille --volume /run/veille:/run/veille ghcr.io/fouteox/veille
docker exec veille veille url
```

The second command prints the address of the dashboard. Then add the package to the application with
`composer require fouteox/veille`: it finds Veille in `/run/veille`. If you tried `php artisan veille` before, delete
`storage/veille`: the application would still send there.

If PHP runs in a container, it must see the same folder. With Compose, Sail, Coolify or Dokploy, a volume shares it:

```yaml
services:
  veille:
    image: ghcr.io/fouteox/veille
    restart: unless-stopped
    ports: ["127.0.0.1:8345:8345"]
    volumes: ["veille:/var/lib/veille", "veille-socket:/run/veille"]
  app: # The service that runs PHP, "laravel.test" with Sail. Keep the rest of it.
    volumes: ["veille-socket:/run/veille"]
volumes:
  veille:
  veille-socket:
```

With Coolify or Dokploy, remove `ports` and give the `veille` service a domain on its port 8345.
[compose.yaml](../compose.yaml) shows how to take away the rights that the container does not need.

## Laravel for Go

Start Veille with [Docker](#docker), without its last step, or in [Kubernetes](kubernetes.md). Then add the package to the
application, which needs Laravel for Go 0.5 or later:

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

The web server, the queue workers and the scheduler are then all followed. If they run in containers, they must see the
folder `/run/veille` as above. The traces still reach the exporter of the `OTEL_*` variables, if you have one.

## Laravel for Rust

Start Veille with [Docker](#docker), without its last step, or in [Kubernetes](kubernetes.md). Then add the crate to the
application, which needs Laravel for Rust 0.5 or later:

```bash
cargo add veille --git https://github.com/fouteox/veille
```

```rust
// src/app.rs
use veille::laravel::VeilleServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(VeilleServiceProvider::new());
})
```

The web server, the queue workers and the scheduler are then all followed. If they run in containers, they must see the
folder `/run/veille` as above.

Two things are optional:

- `VeilleServiceProvider::new().users::<User>()` counts how many users meet an error, with the type that your application
  signs in.
- An issue names the line of an error, and the functions that led to it. For the line of each call, add the debug information
  to the program:

  ```toml
  # Cargo.toml
  [profile.release]
  debug = "line-tables-only"
  ```

  The first error then loads this information, and the process keeps it: about 100 MB of memory in a small application,
  against 30 MB without it. Leave room for it under a memory limit.

## Check the connection

The package stays silent when it cannot send anything, so that it never disturbs the application. In PHP, this
command says what is wrong. Run it under the account of PHP:

```bash
sudo -u www-data php artisan veille:check
```

With a relay whose settings are in this `.env` file, the command only checks the relay, whose log says whether it reaches
Veille.

An application that was already running must load the package: `php artisan reload`, then PHP-FPM, for example with
`sudo systemctl reload php8.4-fpm`.

## Open the dashboard from elsewhere

Veille only listens to its own machine. From another computer, a tunnel is the shortest way:

```bash
ssh -N -L 8345:localhost:8345 user@server
```

For a domain name, a proxy adds HTTPS, as for any application. With Caddy:

```
veille.example.com {
    reverse_proxy 127.0.0.1:8345
}
```

With nginx, add `proxy_buffering off;` for the live screen and `proxy_set_header Host $http_host;`: without the Host header of
the browser, Veille may refuse a change such as "Resolve". Never open this port to the Internet without a proxy: the password
would travel in clear.

## An application on another machine

A relay, which is the same program, stands beside PHP and sends its measures to Veille over HTTPS. If Veille does not
answer, it keeps them for five minutes.

First open the port of the relays on the private address of Veille, here `10.0.0.5`: add
`--publish 10.0.0.5:8443:8443` to `docker run`, or `VEILLE_RELAY_LISTEN=10.0.0.5:8443` to the `.env` file of
`php artisan veille`. This port does not show the dashboard. Then ask for the settings of a relay:

```bash
docker exec veille veille relay-env 10.0.0.5 > relay.env   # or: php artisan veille:relay-env 10.0.0.5
```

They hold a key that can send measures, but not read them. On the other machine, they turn the program into a relay, which
the application finds as it would find Veille:

```bash
docker run --detach --name veille --restart unless-stopped --env-file relay.env \
  --volume /run/veille:/run/veille ghcr.io/fouteox/veille
```

Without Docker, copy them to the `.env` file of the application, then run `php artisan veille`. This is also the way to
follow an application on a platform that erases its disk, such as Laravel Cloud.

## Outgoing requests of packages

The requests sent with the `Http` client of Laravel are followed without any setting. To also see those of the packages that
use Guzzle themselves, add this line to `boot()` in `app/Providers/AppServiceProvider.php`:

```php
\GuzzleHttp\Utils::setDefaultHandlerFactory(\Veille\GuzzleHandler::create(...));
```

It needs Guzzle 8.5 or later. A package that chooses its own handler, or that calls cURL itself, stays invisible.

## Update

The package and the program have the same version. The data and the keys are kept.

- **Without Docker**: `composer require fouteox/veille`, then `php artisan reload`. The new program is downloaded before the
  old one stops. If this fails, the old one still runs, and `php artisan veille:restart` says why.
- **With Compose**: `composer require fouteox/veille`, then `docker compose pull && docker compose up --detach`.
- **With Kubernetes**: `helm upgrade`, with the same values.

`composer update` alone stays in the same minor version. The dashboard says that events were lost during the restart: these
are the ones that the application sent while nothing listened.

## Back up

Everything is in one folder, keys included: `/var/lib/veille` in the container, `storage/veille/data` without Docker. Stop
Veille, copy it, then start again. The application does not notice:

```bash
docker stop veille
docker cp veille:/var/lib/veille "veille-$(date +%F)"
docker start veille
```

To restore it, start from a new volume, stop Veille, copy the folder back with
`docker cp veille-2026-12-22/. veille:/var/lib/veille`, then start it. Without Docker, copy it back under the account that runs
Veille.

## Uninstall

First remove the line of [Guzzle](#outgoing-requests-of-packages) if you added it: without the package, the application would
no longer start. `composer remove fouteox/veille` then removes the package. Delete `config/veille.php` and the `VEILLE_`
settings, if there are any. Then remove Veille, **with its data**:

- **Without Docker**: stop `php artisan veille` and remove its service, then delete `storage/veille`.
- **With Docker**: `docker rm --force veille && docker volume rm veille`.
- **With Kubernetes**: `kubectl delete namespace veille`.
