# Remote access and relays

## Open the dashboard from another computer

By default, the dashboard only listens on its own machine. An SSH tunnel is the quickest way in:

```bash
ssh -N -L 8345:127.0.0.1:8345 user@server
```

The command prints nothing. Leave it running, and open the address that Veille printed on the server. If your computer
already uses port 8345, write `-L 8346:127.0.0.1:8345` and open port 8346.

For a domain name, put a reverse proxy with HTTPS in front of the dashboard. With Caddy:

```
veille.example.com {
    reverse_proxy 127.0.0.1:8345
}
```

With nginx, in the `server` block of your domain:

```nginx
location / {
    proxy_pass http://127.0.0.1:8345;
    proxy_set_header Host $http_host; # Without it, Veille may refuse actions such as "Resolve".
    proxy_buffering off; # For the "Live activity" screen.
}
```

The browser asks for a user, `veille`, and a password. Both are in the address that Veille prints:
`http://veille:<password>@127.0.0.1:8345/`. To choose the password, set [`VEILLE_PASSWORD`](configuration.md#veille).
For the links of the alerts, set `VEILLE_PUBLIC_URL` to the new address.

Never expose port 8345 to the Internet without a proxy: the password, and the token of the [coding
assistants](assistants.md), would travel in clear text.

## An application on another machine

Run a relay on the machine of the application. It is the same program with other settings: it receives the events
through the local socket and sends them to Veille over HTTPS. If Veille does not answer, the relay keeps them for five
minutes, up to 32 MiB.

First, open the relay port on the private IP address of the machine that runs Veille, here `10.0.0.5`. This port does
not serve the dashboard.

- With Docker, publish it: `--publish 10.0.0.5:8443:8443`, or `ports: ["10.0.0.5:8443:8443"]` with Compose.
- With `php artisan veille`, add `VEILLE_RELAY_LISTEN=10.0.0.5:8443` to the `.env` file. With the program alone, add it
  to its environment.
- With Kubernetes, create a service for this port only. `service.type` would also open the dashboard, without HTTPS.
  `kubectl get service --namespace veille veille-relays` then gives its address. At a cloud provider, it is often
  public: only let your other machines in.

  ```bash
  kubectl expose deployment veille --namespace veille --name veille-relays --type LoadBalancer \
    --port 8443 --target-port relay
  ```

Then print the settings of the relay, with the port if it is not 8443:

```bash
# With Docker. Otherwise, replace "docker exec veille veille relay-env" with "php artisan veille:relay-env",
# or with "kubectl exec --namespace veille deploy/veille -- veille relay-env".
(umask 077 && docker exec veille veille relay-env 10.0.0.5 > relay.env)
```

They contain a key that can send events but not read them, so only your account can read this file. On the other
machine, start the relay with it:

```bash
docker run --detach --name veille --restart unless-stopped --env-file relay.env \
  --volume /run/veille:/run/veille ghcr.io/fouteox/veille
```

`docker logs veille` shows the deliveries that fail, and why. To replace the key, give Veille a new
[`VEILLE_KEY`](configuration.md#veille), restart it, print the settings again and start each relay with them. One relay
serves [all the applications](installation.md#several-applications) of its machine.

Without Docker, give these settings to [the program alone](installation.md#the-program-alone) or, for a Laravel for PHP
application, copy them to its `.env` file and run `php artisan veille`. Do the same on a platform that erases its disk,
such as Laravel Cloud, with Veille on a server that the platform can reach.
