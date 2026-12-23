# Configuration

Nothing is required. A setting is an environment variable:

- in the `.env` file of the application with `php artisan veille`,
- with `--env` or `environment` with Docker,
- in `settings` or `envFrom` with [Helm](kubernetes.md#values).

The settings of the package always stay in the `.env` file of the application. An empty setting of Veille counts as absent.

## Apply a change

Veille reads its settings when it starts:

- **Without Docker**, `php artisan reload` when a process manager runs Veille, after `php artisan config:cache` if the
  configuration is cached. Otherwise, stop `php artisan veille` and start it again.
- **With Compose**, `docker compose up --detach`. With `docker run`, `docker rm --force veille`, then the same command
  with the new settings: the data is in the volume.
- **With Kubernetes**, `helm upgrade`. When only a secret changes,
  `kubectl rollout restart --namespace veille deployment/veille`.

## Veille

`veille --help` lists them too.

| Setting | Default | What it does |
|---|---|---|
| `VEILLE_PASSWORD` | random | Password of the dashboard, 16 characters or more |
| `VEILLE_RETENTION_DAYS` | `7` | Days of events to keep, from 1 to 90. The totals by hour stay 90 days |
| `VEILLE_LISTEN` | `127.0.0.1:8345` | Address of the dashboard. By default, the first free port from 8345 |
| `VEILLE_RELAY_LISTEN` | none | Address that receives the [relays](installation.md#an-application-on-another-machine). The image opens the port 8443 |
| `VEILLE_KEY` | random | Key of the relays, 64 hexadecimal characters |
| `VEILLE_CA_KEY` | random | Private key of the certificate authority that the relays trust, in PEM or [on one line](kubernetes.md#keys-chosen-in-advance) |
| `VEILLE_ALERT_WEBHOOK`, `VEILLE_ALERT_EMAIL`, `VEILLE_ALERT_FROM`, `VEILLE_ALERT_SMTP` | none | See [Alerts](alerts.md) |
| `VEILLE_DATA` | `/var/lib/veille` | Folder of the data, for one Veille at a time. Veille refuses a folder that already holds something else |
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket of the applications, in a folder that nothing else uses |

`php artisan veille` chooses the data folder and the socket itself, in `storage/veille`. The Helm chart sets one more,
`VEILLE_RELAY_SECRET`, the Kubernetes secret where the relays find their key.

## Relay

`veille relay-env` prints these three settings.

| Setting | What it is |
|---|---|
| `VEILLE_SERVER` | Address of Veille, with its port unless it is 8443. With it, the program is a relay |
| `VEILLE_KEY` | Key of the relays |
| `VEILLE_CA` | Certificate authority of Veille, in PEM or on one line |

When the relay cannot deliver, its log names the server that it tries to reach, and `VEILLE_KEY` when the server refuses it.

## Package

`php artisan vendor:publish --tag=veille-config` copies them to `config/veille.php`.

| Setting | Default | What it does |
|---|---|---|
| `VEILLE_SOCKET` | found | Socket of Veille: the one of `php artisan veille` if it was started here, or else `/run/veille/events.sock`. Empty, the package stops. With `APP_ENV=testing`, nothing is recorded unless this setting is there |
| `VEILLE_SAMPLE_PERCENT` | `100` | Share of the traces that keep their queries and outgoing requests. Every entry is counted, and errors and requests of more than one second are always kept |
| `VEILLE_MASK_MESSAGES` | `false` | Masks the whole message of the errors. By default, only quoted values, emails, tokens, passwords, addresses and long numbers are masked: a name without quotes stays visible |
| `VEILLE_RELEASE` | Git commit | Version shown with each entry. By default, the commit seen by the last `composer install`. Empty, there is none |
| `VEILLE_SERVER_NAME` | host name | Name shown for this server |
| `VEILLE_FPM_PERSISTENT` | `false` | Keeps the connection to Veille between two requests of PHP-FPM |
| `VEILLE_BINARY` | downloaded | Path of a program that you compiled, for `php artisan veille` |

## Laravel for Go

The Go package reads `VEILLE_SOCKET`, `VEILLE_SAMPLE_PERCENT`, `VEILLE_MASK_MESSAGES`, `VEILLE_RELEASE` and
`VEILLE_SERVER_NAME` as above, with two differences:

- `VEILLE_SOCKET=none` stops the package, because Laravel for Go does not tell an empty setting from a missing one. By
  default, the socket is `/run/veille/events.sock`.
- `VEILLE_RELEASE` is the commit that `go build` writes in the program. In an image built without the `.git` folder, there is
  none: set it.

## Laravel for Rust

The crate reads the same settings as the Go package, `VEILLE_SOCKET=none` included. `VEILLE_RELEASE` has no default: Cargo
does not write the commit in a program. The application can also set them in its code, in the `Veille` section of its
configuration.
