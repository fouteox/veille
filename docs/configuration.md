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
| `VEILLE_RELAY_LISTEN` | none | Address that receives the [relays](network.md#an-application-on-another-machine). The image opens the port 8443 |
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

## Packages

The packages of every framework read these settings, from the environment of the application:

| Setting | Default | What it does |
|---|---|---|
| `VEILLE_SOCKET` | found | Socket of Veille. By default `/run/veille/events.sock`, or that of `php artisan veille` if it was started here |
| `VEILLE_SAMPLE_PERCENT` | `100` | Share of the traces that keep their queries and outgoing requests. Every entry is counted, and errors and requests of more than one second are always kept |
| `VEILLE_MASK_MESSAGES` | `false` | Masks the whole message of the errors. By default, only quoted values, emails, tokens, passwords, addresses and long numbers are masked: a name without quotes stays visible |
| `VEILLE_RELEASE` | Git commit | Version shown with each entry |
| `VEILLE_SERVER_NAME` | host name | Name shown for this server |

In Laravel, an empty `VEILLE_SOCKET` stops the package, and nothing is recorded with `APP_ENV=testing` unless
`VEILLE_SOCKET` is set. An empty `VEILLE_RELEASE` shows no version. By default, it is the commit seen by the last
`composer install`.

Each page of a framework lists what is specific to it: [Laravel](laravel.md#settings), [Laravel for Go](laravel-go.md#settings) and
[Laravel for Rust](laravel-rust.md#settings).
