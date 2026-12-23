# Docker

## Start Veille

```bash
docker run --detach --name veille --restart unless-stopped --publish 127.0.0.1:8345:8345 \
  --volume veille:/var/lib/veille --volume /run/veille:/run/veille ghcr.io/fouteox/veille
docker exec veille veille url
```

The second command prints the address of the dashboard. Then add the package of your framework:
[Laravel](laravel.md), [Laravel for Go](laravel-go.md) or [Laravel for Rust](laravel-rust.md). It sends its events
through a socket in `/run/veille`.

## An application in a container

The application must see the same `/run/veille` folder as Veille. With Compose, Sail, Coolify or Dokploy, share it with
a volume:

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

With Coolify or Dokploy, remove `ports` and give the `veille` service a domain on port 8345.

[compose.yaml](../compose.yaml) shows how to run the container with a read-only file system and only the capabilities it
needs.
