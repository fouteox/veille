# Update, back up, uninstall

## Update

The package and Veille share the same version number, so update both. The data and the keys are kept. Before a new minor
version, such as 0.8, read its [release notes](https://github.com/fouteox/veille/releases).

- **With `php artisan veille`**: `composer require fouteox/veille`, then `php artisan reload`, or
  `php bin/console veille:restart` in Symfony. The new program is downloaded before the old one stops. If the download
  fails, the old one keeps running, and `php artisan veille:restart` says why. Without a process manager, start
  `php artisan veille` again yourself.
- **With [the program alone](installation.md#the-program-alone)**: update the package, stop Veille, download the program
  again, then start it.
- **With Compose**: update the package and the version of the image if you pinned one, then
  `docker compose pull && docker compose up --detach`.
- **With `docker run`**: update the package, then
  `docker pull ghcr.io/fouteox/veille && docker stop veille && docker rm veille`, and the first command again. If you
  pinned a version, change it in both commands. The data is in the volume.
- **With Kubernetes**: update the package, then
  `helm upgrade veille oci://ghcr.io/fouteox/charts/veille --namespace veille --reset-then-reuse-values`. If you put [a
  relay in each pod](kubernetes.md#a-relay-in-each-pod), change the version of its image too.

Update the [relays](network.md#an-application-on-another-machine) of other machines the same way.

If you cannot update everything at once, start with Veille, then its relays, then the packages. An older package or
relay works with a newer Veille, but an older Veille may refuse what a newer relay sends.

For a new minor version, use `composer require`: `composer update` skips it. After the restart, the dashboard may report
lost events: the application sent them while Veille was stopped.

You can go back to an older Veille, down to 0.5, with the same data.

### From 0.4 or earlier

The history is kept. Once updated, the data cannot be opened by an older Veille: [back it up](#back-up) if you may want
to go back.

If you come from 0.2 or earlier, the history goes to the first application that says its name. To [monitor a second
one](installation.md#several-applications), first update the package of the one that Veille already monitors.

## Back up

Everything is in one folder, keys included: `/var/lib/veille` in the container or under systemd, `storage/veille/data`
with `php artisan veille`, or the folder of `VEILLE_DATA`. Stop Veille, copy the folder and start Veille again: a copy
made while it runs can be damaged, and nothing says so. The application keeps running, but the events it sends in the
meantime are lost.

```bash
docker stop veille
docker cp veille:/var/lib/veille "veille-$(date +%F-%H%M)"
docker start veille
```

With Compose, the same three commands start with `docker compose`. Without Docker, copy the folder as the user who runs
Veille, or as root with `cp -a`, which keeps the owner of the files.

In Kubernetes, if Argo CD or Flux manages Veille, first suspend its automatic synchronization, which would start Veille
again during your copy. Then run `kubectl scale --namespace veille deployment/veille --replicas 0`, take a snapshot of
the volume, then scale back to 1. The relays keep the events in the meantime, for five minutes. The default volume of
k3s has no snapshots. It is a folder of the node, which you copy as root with `cp -a`. This command prints it:

```bash
kubectl get persistentvolume --output jsonpath='{.spec.hostPath.path}{.spec.local.path}' \
  "$(kubectl get persistentvolumeclaim veille --namespace veille --output jsonpath='{.spec.volumeName}')"
```

To restore a backup, create the container with a new volume and stop it. Copy the folder with
`docker cp veille-2026-12-22-1030/. veille:/var/lib/veille`, then start it. Without Docker, stop Veille, empty its data
folder, copy the backup into it in the same way, then start Veille.

Never copy a backup over the files of another Veille: if it was killed, those that it leaves damage the backup.

In Kubernetes, do the same after a new installation, then restart the relays, which have the key of this installation:
`kubectl rollout restart --namespace veille daemonset/veille-relay`.

## Uninstall

First remove the package from the application:

- **Laravel for PHP**: remove the line of [Guzzle](laravel.md#packages-that-use-guzzle) if you added it, or the
  application will not start. Then run `composer remove fouteox/veille`, and delete `config/veille.php` if it exists.
- **Laravel for Go**: remove `veille.Monitor` and its import from `main.go`, then run `go mod tidy`.
- **Laravel for Rust**: remove `VeilleServiceProvider`, then run `cargo remove veille`.
- **Symfony**: run `composer remove fouteox/veille`. Without Flex, first remove its line from `config/bundles.php`.

Delete the `VEILLE_` settings if there are any. If Veille monitors other applications, stop here. The data expires after
90 days, except the [`.damaged` files](limits.md#lost-events), which you delete yourself. The removed application leaves
the dashboard at the next start of Veille. Only the first application that Veille monitored stays in the list, empty.

To remove it at once, with its history, stop Veille, delete the folder `applications/<number>` in its data folder, then
start Veille. The number is the value of `app` in the address of the dashboard when it shows this application. The first
application has no number there, and cannot be removed this way.

With Docker, delete this folder with another image, because that of Veille has no command for it. Here for the number 2.
With Compose, `docker compose ps` gives the name of the container:

```bash
docker stop veille
docker run --rm --volumes-from veille busybox rm -r /var/lib/veille/applications/2
docker start veille
```

If Veille monitors nothing else, remove it **and its data**:

- **With `php artisan veille`**: stop it and remove its service, then delete `storage/veille`.
- **With the program alone**: stop it and remove its service, then delete the program and its data folder.
- **With Compose**: remove from the file the `veille` service, its two volumes and the `veille-socket` line of your
  application. Run `docker compose up --detach --remove-orphans`, then `docker volume rm` with the names that
  `docker volume ls` shows. `docker compose down --volumes` would also delete the volumes of your other services.
- **With `docker run`**: `docker rm --force veille && docker volume rm veille`.
- **With Kubernetes**: `kubectl delete namespace veille`.
