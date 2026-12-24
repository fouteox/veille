# Docker

## With Compose

Add Veille beside your application, with a volume for the socket they share. The same works with Sail, Coolify and
Dokploy:

```yaml
services:
  veille:
    image: ghcr.io/fouteox/veille
    restart: unless-stopped
    ports: ["127.0.0.1:8345:8345"]
    volumes: ["veille:/var/lib/veille", "veille-socket:/run/veille"]
  app: # Your application, "laravel.test" with Sail. Keep the rest of the service.
    volumes: ["veille-socket:/run/veille"]
volumes:
  veille:
  veille-socket:
```

```bash
docker compose up --detach
docker compose exec veille veille url
```

The second command prints the address of the dashboard. This address contains the user, `veille`, and the password: the
browser asks for them if you use a domain name.

On a server, [open the dashboard through an SSH tunnel or a domain
name](network.md#open-the-dashboard-from-another-computer). With Coolify or Dokploy, remove `ports` and give the
`veille` service a domain on port 8345.

Then add the package for your framework: [Laravel for PHP](laravel.md), [Laravel for Go](laravel-go.md) or [Laravel for
Rust](laravel-rust.md).

Elsewhere in this documentation, replace `docker exec veille` with `docker compose exec veille`.

## With docker run

For an application that runs directly on a Linux machine:

```bash
docker run --detach --name veille --restart unless-stopped --publish 127.0.0.1:8345:8345 \
  --volume veille:/var/lib/veille --volume /run/veille:/run/veille ghcr.io/fouteox/veille
docker exec veille veille url
```

The package then finds Veille in `/run/veille`, without any setting.

If Veille does not start, `docker logs veille` says why. If port 8345 is already used, run `docker rm veille`, then
publish another one, such as `127.0.0.1:8346:8345`. `veille url` still prints port 8345: open 8346 instead.

## In production

Pin the image to the version of your package, `ghcr.io/fouteox/veille:<version>`, and update both together. Without a
version, Docker takes the latest one.

[compose.yaml](../compose.yaml) also makes the file system read-only and removes the capabilities that Veille does not
need.

## Several applications

They can [share one Veille](installation.md#several-applications). With `docker run`, there is nothing to change. With
Compose, mount `veille-socket` in each application. If they are in several Compose projects, declare this volume as
`external: true` in the others, with the name that `docker volume ls` shows.

To separate them completely, start one Veille for each, with its own name, port, volume and folder:

```bash
docker run --detach --name veille-shop --restart unless-stopped --publish 127.0.0.1:8346:8345 \
  --volume veille-shop:/var/lib/veille --volume /run/veille-shop:/run/veille ghcr.io/fouteox/veille
```

Then set `VEILLE_SOCKET=/run/veille-shop/events.sock` in the application. `veille url` and `veille mcp` still print port
8345: use 8346 instead.
