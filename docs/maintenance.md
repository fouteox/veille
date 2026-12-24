# Update, back up, uninstall

## Update

The package and Veille share the same version number, so update both. The data and the keys are kept.

- **With `php artisan veille`**: `composer require fouteox/veille`, then `php artisan reload`. The new program is
  downloaded before the old one stops. If the download fails, the old one keeps running, and
  `php artisan veille:restart` says why.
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

If you cannot update everything at once, start with Veille, then its relays, then the packages. An older package or relay
works with a newer Veille, but an older Veille refuses what a newer relay sends.

For a new minor version, use `composer require`: `composer update` skips it. After the restart, the dashboard may report
lost events: the application sent them while Veille was stopped.

### From 0.2 or earlier

The history is kept, and goes to the first application that says its name. To [monitor a second
one](installation.md#several-applications), first update the package of the one that Veille already monitors. Once
updated, the data cannot be opened by an older Veille: [back it up](#back-up) if you may want to go back.

## Back up

Everything is in one folder, keys included: `/var/lib/veille` in the container or under systemd, `storage/veille/data`
with `php artisan veille`, or the folder of `VEILLE_DATA`. Stop Veille, copy the folder and start Veille again. The
application keeps running, but the events it sends in the meantime are lost.

```bash
docker stop veille
docker cp veille:/var/lib/veille "veille-$(date +%F)"
docker start veille
```

With Compose, the same three commands start with `docker compose`. In Kubernetes, run
`kubectl scale --namespace veille deployment/veille --replicas 0`, take a snapshot of the volume, then scale back to 1.

To restore a backup, create the container with a new volume and stop it. Copy the folder with
`docker cp veille-2026-12-22/. veille:/var/lib/veille`, then start it. Without Docker, copy it back as the user who runs
Veille.

## Uninstall

First remove the package from the application:

- **Laravel for PHP**: remove the line of [Guzzle](laravel.md#packages-that-use-guzzle) if you added it, or the
  application will not start. Then run `composer remove fouteox/veille`, and delete `config/veille.php` if it exists.
- **Laravel for Go**: remove `veille.Monitor` from `main.go`, then run `go mod tidy`.
- **Laravel for Rust**: remove `VeilleServiceProvider`, then run `cargo remove veille`.

Delete the `VEILLE_` settings if there are any. If Veille monitors other applications, stop here: the removed one leaves
the dashboard once its data has expired, after 90 days. Then remove Veille **and its data**:

- **With `php artisan veille`**: stop it and remove its service, then delete `storage/veille`.
- **With the program alone**: stop it and remove its service, then delete the program and its data folder.
- **With Compose**: remove from the file the `veille` service, its two volumes and the `veille-socket` line of your
  application. Run `docker compose up --detach --remove-orphans`, then `docker volume rm` with the names that
  `docker volume ls` shows. `docker compose down --volumes` would also delete the volumes of your other services.
- **With `docker run`**: `docker rm --force veille && docker volume rm veille`.
- **With Kubernetes**: `kubectl delete namespace veille`.
