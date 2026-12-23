# Domains and other machines

## Open the dashboard from another computer

By default, the dashboard only listens on its own machine. The quickest way in is an SSH tunnel:

```bash
ssh -N -L 8345:localhost:8345 user@server
```

To give it a domain name, put a reverse proxy with HTTPS in front of it. With Caddy:

```
veille.example.com {
    reverse_proxy 127.0.0.1:8345
}
```

With nginx, add `proxy_buffering off;` for the live screen and `proxy_set_header Host $http_host;`. Without the original
`Host` header, Veille may refuse actions such as "Resolve".

Never expose port 8345 to the Internet without a proxy: the password would travel in clear text.

## An application on another machine

On the machine of the application, run a relay. It is the same program, started with other settings: it receives the
events through the local socket and sends them to Veille over HTTPS. If Veille does not answer, the relay keeps them for
five minutes.

First, open the relay port on the private address of the machine that runs Veille, here `10.0.0.5`. This port does not
serve the dashboard.

- With Docker, add `--publish 10.0.0.5:8443:8443` to `docker run`.
- With `php artisan veille`, add `VEILLE_RELAY_LISTEN=10.0.0.5:8443` to the `.env` file.

Then print the settings of the relay:

```bash
docker exec veille veille relay-env 10.0.0.5 > relay.env   # or: php artisan veille:relay-env 10.0.0.5
```

They contain a key that can send events but not read them. On the other machine, start the relay with this file:

```bash
docker run --detach --name veille --restart unless-stopped --env-file relay.env \
  --volume /run/veille:/run/veille ghcr.io/fouteox/veille
```

The application finds the relay in `/run/veille`, as it would find Veille.

Without Docker, copy the settings to the `.env` file of the Laravel application, then run `php artisan veille`. Do the
same on a platform that erases its disk, such as Laravel Cloud.
