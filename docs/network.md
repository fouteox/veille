# Remote access and relays

## Open the dashboard from another computer

By default, the dashboard only listens on its own machine. There are three ways to open it from elsewhere, and the first
two need no domain name:

| From | With | You need |
|---|---|---|
| Your computer, when you want to look | [An SSH tunnel](#from-your-computer-with-ssh) | Your SSH access |
| Your phone and your computers, at any time | [Tailscale](#from-your-phone-with-tailscale) | An account, and its application on each device |
| Any browser | [A domain name](#with-a-domain-name) | A domain and a reverse proxy |

The browser asks for a user, `veille`, and a password. Both are in the address of the dashboard,
`http://veille:<password>@127.0.0.1:8345/`, which the server prints with one of these commands:

- with Docker, `docker exec veille veille url`;
- with `php artisan veille`, `php artisan veille:url`, as the user who runs it;
- with [the program alone](installation.md#the-program-alone), `sudo veille url`.

The random password is long. If you have to type it on a phone, choose your own with
[`VEILLE_PASSWORD`](configuration.md#veille). If your Veille uses another port, such as 8346, replace 8345 with it
everywhere below.

### From your computer, with SSH

```bash
ssh -N -L 8345:127.0.0.1:8345 user@server
```

The command prints nothing. Leave it running, and open the address of the dashboard on your computer. Ctrl+C closes the
tunnel. If your computer already uses port 8345, write `-L 8346:127.0.0.1:8345` and open port 8346.

To open it often, add this to `~/.ssh/config` on your computer:

```
Host veille
    HostName server.example.com
    User user
    LocalForward 8345 127.0.0.1:8345
```

The command is then `ssh -N veille`.

### From your phone, with Tailscale

[Tailscale](https://tailscale.com) puts your devices in a private network. The server gets an HTTPS address that only
the devices of this network can open. It is [free for non-commercial use](https://tailscale.com/pricing), up to six
users. A company needs a paid plan.

Run these commands on the server, even if Veille runs in Docker.

1. If the server does not use Tailscale yet, install it. The second command prints a link: open it to sign in and add
   the server.

   ```bash
   curl -fsSL https://tailscale.com/install.sh | sh
   sudo tailscale up --accept-dns=false # Keeps the DNS settings of the server.
   ```

2. The name of the server will be public, in the [register of
   certificates](https://tailscale.com/docs/how-to/set-up-https-certificates). If it says too much, change it now in
   [the list of your machines](https://console.tailscale.com/admin/machines).
3. Open the dashboard to your devices with the command below. The first time, it prints a link: open it, **untick
   "Tailscale Funnel"**, which can open a server to the whole Internet, and enable HTTPS. It then prints the address of
   the dashboard, such as `https://server.tail1234.ts.net:8345`.

   ```bash
   sudo tailscale serve --bg --https=8345 8345
   ```

4. Install [Tailscale](https://tailscale.com/download) on your phone or your computer, sign in with the same account,
   and open this address. The first time, it can take a minute to answer.

Before you leave it running:

- Keep `--https=8345`. Without it, Tailscale takes port 443, and the web server of your application can fail at its next
  restart.
- By default, the devices of the network can reach every port of each other, even those that the firewall of the server
  blocks. If other people use this network, limit this in its [access
  rules](https://tailscale.com/docs/features/access-control/acls).
- The server must sign in again after 180 days. To avoid it, choose "Disable key expiry" in the menu of the server, in
  the list of your machines.

To close this address, run `sudo tailscale serve --https=8345 off`. To take the server out of the network, run
`sudo tailscale logout`.

### With a domain name

Put a reverse proxy with HTTPS in front of the dashboard. With Caddy:

```
veille.example.com {
    reverse_proxy 127.0.0.1:8345
}
```

With nginx, in the `server` block of a domain that only serves Veille:

```nginx
location / {
    proxy_pass http://127.0.0.1:8345;
    proxy_set_header Host $http_host; # Without it, Veille may refuse actions such as "Resolve".
    proxy_buffering off; # For the "Live activity" screen.
}
```

Never expose port 8345 to the Internet without a proxy: the password, and the token of the [coding
assistants](assistants.md), would travel in clear text.

With Tailscale or a domain name, set `VEILLE_PUBLIC_URL` to the new address: the [alerts](alerts.md) then link to it.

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

Without Docker, give these settings to [the program alone](installation.md#the-program-alone) or, for an application in
PHP, copy them to its `.env` file and run `php artisan veille`, or `php bin/console veille` in Symfony. Do the same on a
platform that erases its disk, such as Laravel Cloud, with Veille on a server that the platform can reach.
