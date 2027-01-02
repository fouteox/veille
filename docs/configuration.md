# Configuration

Every setting is an optional environment variable. The [packages](#packages) read theirs from the environment of the
application. Set those of [Veille](#veille):

- with `php artisan veille`, or `php bin/console veille` [in Symfony](symfony.md), in the `.env` file of the
  application;
- with [the program alone](installation.md#the-program-alone), in its environment, or in `/etc/veille.env` with systemd;
- with Docker, in `--env` or `environment`;
- with Helm, in [`settings` or `envFrom`](kubernetes.md#values). Those whose name ends in `_KEY` only go in `envFrom`.

## Apply a change

Settings are read at startup. If Laravel for PHP keeps its configuration in a cache, first run
`php artisan config:cache`. If Symfony reads its `.env` files from `.env.local.php`, first run
`composer dump-env prod`. For the settings of a package, restart the application. For those of Veille:

- **With `php artisan veille`**, run `php artisan reload` if a process manager runs Veille. Otherwise, restart
  `php artisan veille` or `php artisan dev` yourself. In Symfony, `php bin/console veille:restart` takes the place of
  `php artisan reload`.
- **With the program alone**, restart it.
- **With Compose**, `docker compose up --detach`. With `docker run`, `docker stop veille && docker rm veille`, then the
  first command with the new settings. The data is in the volume.
- **With Kubernetes**, [`helm upgrade`](kubernetes.md#values) with `--reset-then-reuse-values`, which keeps your other
  values. When only a secret changes, `kubectl rollout restart --namespace veille deployment/veille`.

## Veille

`veille --help` lists them too.

| Setting | Default | What it does |
|---|---|---|
| `VEILLE_PASSWORD` | random | Password of the user `veille` of the dashboard, 16 characters or more |
| `VEILLE_RETENTION_DAYS` | `7` | Days of events to keep besides the current one, from 1 to 90. The days are in UTC. The hourly totals stay for 90 days, and an issue for 90 days after its last occurrence, with its last message and stack trace |
| `VEILLE_LISTEN` | `127.0.0.1:8345` | Address of the dashboard. By default, the first free port from 8345. In the image, `0.0.0.0:8345`: change the published port instead |
| `VEILLE_RELAY_LISTEN` | none | Address that receives the [relays](network.md#an-application-on-another-machine). In the image, `0.0.0.0:8443` |
| `VEILLE_KEY` | random | Key of the relays, 64 hexadecimal characters |
| `VEILLE_CA_KEY` | random | Private key of the certificate authority that the relays trust, in PEM or [on one line](kubernetes.md#keys-chosen-in-advance) |
| `VEILLE_ASSISTANT_KEY` | none | Token of the [coding assistants](assistants.md), 64 hexadecimal characters. Without it, they have no access until `veille mcp` creates one |
| `VEILLE_ALERT_WEBHOOK`, `VEILLE_ALERT_EMAIL`, `VEILLE_ALERT_FROM`, `VEILLE_ALERT_SMTP` | none | See [Alerts](alerts.md) |
| `VEILLE_PUBLIC_URL` | none | Address where you open the dashboard, such as `https://veille.example.com`. [Alerts](alerts.md) then link to it |
| `VEILLE_REPOSITORY` | none | Address of the code on GitHub, GitLab or Bitbucket. See [Links to your code](#links-to-your-code) |
| `VEILLE_HEARTBEAT_URL` | none | Address of a monitoring service, called every minute as long as Veille works. See [When Veille itself stops](alerts.md#when-veille-itself-stops) |
| `VEILLE_DATA` | `/var/lib/veille` | Data folder. Two Veilles cannot share it, and it must hold nothing else. Let Veille create it: it keeps the password and the keys that it finds there |
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket of the applications, in a folder that nothing else uses |

Two thresholds are fixed: a request is slow after one second, and an N+1 query is one that runs at least five times in
the same request, job, command or scheduled task. [Alerts](alerts.md#what-sends-no-alert) says when they become issues.

`php artisan veille` chooses the data folder and the socket itself, in `storage/veille`. The Helm chart sets one more,
`VEILLE_RELAY_SECRET`, the Kubernetes secret where the relays find their key.

## Links to your code

Tell Veille where the code of the application is, on GitHub, GitLab or Bitbucket. The page of an issue, and the stack of
an error in a trace, then link each line of your code to its file there. On GitHub and GitLab, the "Create a GitHub
issue" or "Create a GitLab issue" button of an issue also opens a form that is already filled in. Bitbucket [no longer
has issues](https://community.atlassian.com/forums/discussion/3193882/announcing-sunset-of-bitbucket-issues-and-wikis):
copy the text of the issue with its "Copy" button instead. Veille needs no access to these services, and no token.

```bash
VEILLE_REPOSITORY=https://github.com/acme/shop
# The application is in a folder of the repository: add it, without the branch.
VEILLE_REPOSITORY=https://github.com/acme/shop/apps/api
# Several applications, by the name that Veille shows. In a .env file, a name with a space needs quotes around the value.
VEILLE_REPOSITORY=Shop=https://github.com/acme/shop,Blog=https://gitlab.com/acme/blog
```

An address without a name is that of the first application only, the one that the dashboard opens by default. The form of
the address depends on the service:

| Service | Address, then the folder of the application if it has one |
|---|---|
| GitHub, or a GitHub Enterprise server | `https://github.com/acme/shop/apps/api` |
| GitLab, or a server with `gitlab` in its name | `https://gitlab.com/acme/web/shop/-/apps/api`. The `/-/` ends the name of the project, which can be in several groups |
| GitLab on a server with another name | `https://git.example.com/acme/shop/-/`. Keep the `/-/`, even without a folder: it tells Veille that this is a GitLab |
| Bitbucket Cloud | `https://bitbucket.org/acme/shop/src/main/apps/api`, as the browser shows it. Keep `src/main`, or another branch: Veille leaves it out, and `src/api` alone would be a branch named `api` |
| Bitbucket Data Center | `https://git.example.com/projects/ACME/repos/shop/browse/apps/api` |

- The links open the version of the last occurrence, or that of the trace, so `VEILLE_RELEASE` must be a commit, a tag
  or a branch that the service knows. Without a version, they open the default branch, where the line may have moved. In
  Rust, set `VEILLE_RELEASE` when you deploy. Bitbucket Cloud cannot open a tag or a branch with a `/` in its name: give
  the commit, or Veille shows no link.
- The form holds the error, its route or job, its stack or its SQL query, masked like everything in Veille, how many
  times it happened, how many users it affects, its first and last dates with their versions, and the address of the
  issue. It leaves out the log, the servers and the latest occurrences, which the text of the "Copy" button holds. The
  service receives this text when you open the form, and publishes it when you submit it: in a public repository, read
  it again first.

## Relay

`veille relay-env` prints these three settings.

| Setting | What it is |
|---|---|
| `VEILLE_SERVER` | Host of Veille, with its port unless it is 8443. With this setting, the program is a relay |
| `VEILLE_KEY` | Key of the relays |
| `VEILLE_CA` | Certificate authority of Veille, in PEM or on one line |

When a delivery fails, the log of the relay names the server, and `VEILLE_KEY` or `VEILLE_CA` if this setting is wrong.

## Packages

The packages of every framework read these settings from the environment of the application or from its `.env` file:

| Setting | Default | What it does |
|---|---|---|
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket of Veille. In PHP, the package first tries the one from `php artisan veille` |
| `VEILLE_SAMPLE_PERCENT` | `100` | Percentage of the traces that keep their queries and outgoing requests. The others are still counted, and a request, job, command or task that fails or takes over a second always keeps its own |
| `VEILLE_MASK_MESSAGES` | `false` | `true` masks the whole message of errors, and sends no line of the log. See [Masking of messages](#masking-of-messages) |
| `VEILLE_LOGS` | `false` | `true` sends every line of the log. See [The whole log](#the-whole-log) |
| `VEILLE_APP_NAME` | `APP_NAME`, none in Symfony | Name of the application in Veille, when [several applications](installation.md#several-applications) share it |
| `VEILLE_RELEASE` | Git commit, none in Rust | Version of the application, shown with each request, job and issue |
| `VEILLE_SERVER_NAME` | host name | Name shown for this server |

With `APP_ENV=testing`, or `test` in Symfony, nothing is recorded unless `VEILLE_SOCKET` is set.

Some settings differ between frameworks: see [Laravel for PHP](laravel.md#settings), [Laravel for
Go](laravel-go.md#settings), [Laravel for Rust](laravel-rust.md#settings) and [Symfony](symfony.md#settings).

### Masking of messages

SQL values are always masked. In the message of an error, the package masks by default:

- quoted values, emails, IP addresses, numbers of five digits or more and most tokens of 16 characters or more;
- the word after `=`, or after `password:`, `token:` and the like;
- passwords in an address, and what follows the host in a URL.

The rest stays visible, such as a name without quotes, or the end of `password: two words`.

So do the quoted names of your code, in the usual errors only: a class, an interface or a trait that is not found, an
undefined constant, a property read on null, a field that serde misses in Rust, and the table or the column in the errors
of MySQL, MariaDB and PostgreSQL, such as `Unknown column 'colour' in 'field list'`. The database or the schema before a
table stays masked. In SQL written by hand, a value without quotes that the database takes for a column can thus appear.

With `VEILLE_MASK_MESSAGES=true`, nothing of the message is sent, nor any line of the log. Write `true` or `false`, not
`on` or `off`.

To count the users that an issue affects, the package also sends a fingerprint of the signed-in user, never their
identifier or their name. In Rust, it does so [if you ask for it](laravel-rust.md#count-affected-users). [Personal
data](personal-data.md) says what else Veille can hold about a person, and how to erase it.

### Log before an error

When a request, job, command or scheduled task fails, or meets an error, the package also sends the last 20 lines that
the application wrote to its log before this error. The issue and the trace show them. Without an error, no line is
sent, unless you ask for [the whole log](#the-whole-log).

- Only what your log keeps is sent: with `LOG_LEVEL=error`, a warning is not. In Symfony, [the level of your handlers
  does not count](symfony.md#what-veille-receives-from-the-log).
- Never sent: in PHP, the deprecations; in Go and Rust, the lines of Laravel itself below a warning; in Rust, those of
  the other dependencies below an error.
- A line has its time, its level and its text, masked like the message of an error and cut at 1 KB. The data that comes
  with the text stays in the application, except the error that a line of Go holds, or the field `error` of a line of
  Rust, which ends its text. In Symfony, short numbers, dates, references and enum values also fill its
  `{placeholders}`.

### The whole log

With `VEILLE_LOGS=true`, Veille keeps every line that your application writes to its log. The Log screen searches them,
and each line leads to its trace, which shows the lines of the same request, job or command. Update Veille and its
relays to 0.6 or later before you turn this on: an older one refuses the lines, and can refuse the errors sent with
them.

- The same lines as [before an error](#log-before-an-error) are sent, but all of them and with their data. That of
  `Context` in Laravel for PHP, of `extra` in Symfony, of Laravel's `log.With` in Go, and of the spans and
  `laravel::context` in Rust stays in the application. In Go, that of `slog.With` is sent.
- The page of an issue shows the lines before its last error with their data. The "Copy" button and the [coding
  assistants](assistants.md) leave this data out.
- Numbers up to eight digits, dates and references such as `ORD-290255` stay visible: they lead to an order or a user.
  The rest is [masked](#masking-of-messages) like the message of an error. In the data, any other text becomes `?`, but
  the names of its keys stay. In PHP, so does the value of an enum, and in Laravel, the number of a model. In Rust, a
  list that is written with `?`, such as `ids = ?ids`, becomes `?` too.
- A phone, card or one-time code is recognized by the word before it, as in `phone: 91234567` or `otp=482913`.
  `Code 482913 sent` stays visible, as do a name without quotes and a password written in a sentence: put such values in
  the data. Name a code `otp` there, for example: under the name `code`, it stays visible.
- In PHP, the lines leave after the response. A request or a job that lasts sends them about every second, or every
  500 lines, when it writes a new one. If it is killed, those that it wrote since it last sent some are lost. In Go and
  Rust, they leave within a fraction of a second.
- A million short lines, of about 100 characters, take from 10 to 40 MB. Long ones, with a lot of data, can take 200 MB.
  They are deleted with their day, after `VEILLE_RETENTION_DAYS`. New lines are refused [well before the volume is
  full](limits.md#lost-events).
