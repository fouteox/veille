# Installation

Veille has two parts:

- **a package**, which you add to your application. It records requests, jobs, commands, scheduled tasks, queries,
  outgoing requests and errors;
- **Veille itself**, a program that receives them, stores them and serves the dashboard.

The package sends **events** to Veille through a **socket**, a file that both can open. The events of a request and of
the jobs that it starts form a **trace**. Errors, slow routes, queries repeated in a loop (N+1) and scheduled tasks that
did not run are grouped into **issues**.

First, find the package for your framework:

| Framework | Requires |
|---|---|
| [Laravel for PHP](laravel.md) | Laravel 13.17 and PHP 8.4, or later |
| [Laravel for Go](laravel-go.md) | Laravel for Go 0.5 or later |
| [Laravel for Rust](laravel-rust.md) | Laravel for Rust 0.5, 0.6 or 0.7 |
| [Symfony](symfony.md) | Symfony 7.4 LTS and PHP 8.4, or later |

Then choose where Veille runs, on Linux (x86-64 or ARM64) or on a Mac with Apple silicon:

| Where | When |
|---|---|
| In a PHP application, with [Laravel](laravel.md#install) or [Symfony](symfony.md#install) | You use PHP and want no container |
| [In Docker](docker.md) | You already use Docker, Compose, Sail, Coolify or Dokploy |
| [In Kubernetes](kubernetes.md) | You use k3s or any other cluster |
| [The program alone](#the-program-alone) | You use Go or Rust and want no container |

Elsewhere, such as on Windows or an Intel Mac, run both the application and Veille [in Docker](docker.md).

One installation can monitor [several applications](#several-applications). If they run on several machines, install
Veille on one of them, and on each of the others [a relay](network.md#an-application-on-another-machine), which sends it
their events.

The dashboard has one user, `veille`. Its password is random, and Veille prints both in the address of the dashboard.

Every setting is optional. You can change the password, retention, sampling and masking in
[Configuration](configuration.md), and set up [Alerts](alerts.md).

## Several applications

Add the package to each application and let them all reach the same Veille. There is nothing to declare: an application
appears when its first events arrive, and the dashboard then shows a menu to choose between them. Each one has its own
issues, requests and alerts, whatever its framework.

- With [Docker](docker.md#several-applications) or [Kubernetes](kubernetes.md#several-applications), mount the folder of
  the socket in each application.
- With `php artisan veille` or [the program alone](#the-program-alone), give the others the full path of its socket,
  such as `VEILLE_SOCKET=/var/www/shop/storage/veille/events.sock`. In Symfony, the socket is in
  [another folder](symfony.md#install). Commands such as `php artisan veille:url` only work in the application that runs
  Veille.

Veille tells them apart by their `APP_NAME`, or by `VEILLE_APP_NAME`, which Symfony needs. Two applications with the
same name are shown as one, even on two machines: to separate them, or production from staging, set `VEILLE_APP_NAME` in
one of them. An application that changes its name starts again without its history, unless `VEILLE_APP_NAME` keeps the
old one.

Everyone who has the password sees every application, and so does a [coding assistant](assistants.md) that has a
token. To separate them completely, run one Veille for each.

If containers that run as root share the folder of the socket, mount it read-only in each application, with `:ro` in
Docker or `readOnly: true` in Kubernetes. Otherwise, one of them could receive the events of the others. The events lost
while Veille is stopped are then no longer counted.

## The program alone

Download the program from the [latest release](https://github.com/fouteox/veille/releases/latest), here for a Mac. For
Linux, take `veille-linux-x86_64` or `veille-linux-arm64`. To try it, run these commands under your own account, not as
root:

```bash
curl -Lo veille https://github.com/fouteox/veille/releases/latest/download/veille-macos-arm64
chmod +x veille
export VEILLE_DATA="$HOME/.veille/data" VEILLE_SOCKET="$HOME/.veille/events.sock"
./veille
```

It prints the address of the dashboard. In another terminal, `./veille url` prints it again, with the same two
variables. Set the same `VEILLE_SOCKET` in the environment of the application, as a full path.

You can [check who built it](../SECURITY.md#check-what-you-install). On a Linux server, copy the program with
`sudo install veille /usr/local/bin/` and let systemd start it as root:

```ini
# /etc/systemd/system/veille.service, then: systemctl enable --now veille
[Unit]
Wants=network-online.target
After=network-online.target
StartLimitIntervalSec=0

[Service]
ExecStart=/usr/local/bin/veille
EnvironmentFile=-/etc/veille.env
Restart=always
RestartSec=1

[Install]
WantedBy=multi-user.target
```

It opens `/run/veille` and `/var/lib/veille`, then switches to an unprivileged user. Neither Veille nor the application
needs a setting. `sudo veille url` prints the address of the dashboard.

To change a [setting](configuration.md#veille), create a file that only root can read, then write the setting in it,
with its value between single quotes:

```bash
sudo touch /etc/veille.env && sudo chmod 600 /etc/veille.env
```

Restart the service. Give the same file to the commands of Veille, which do not know the settings of the service.
Without it, `veille url` can print a password that the dashboard refuses:

```bash
sudo sh -c 'set -a; . /etc/veille.env; veille url'
```
