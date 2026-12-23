# Update, back up, uninstall

## Update

The package and the program share the same version number. Update both. The data and the keys are kept.

- **Without Docker**: `composer require fouteox/veille`, then `php artisan reload`. The new program is downloaded before the
  old one stops. If the download fails, the old one keeps running, and `php artisan veille:restart` says why.
- **With Compose**: update the package, then `docker compose pull && docker compose up --detach`.
- **With Kubernetes**: update the package, then `helm upgrade` with the same values.

`composer update` alone stays in the same minor version. After the restart, the dashboard may report lost events: the
application sent them while Veille was stopped.

## Back up

Everything is in one folder, keys included: `/var/lib/veille` in the container, `storage/veille/data` without Docker. Stop
Veille, copy the folder, start Veille again. The application keeps running in the meantime:

```bash
docker stop veille
docker cp veille:/var/lib/veille "veille-$(date +%F)"
docker start veille
```

To restore a backup, start from a new volume, stop Veille, copy the folder back with
`docker cp veille-2026-12-22/. veille:/var/lib/veille`, and start it. Without Docker, copy it back as the user who runs
Veille.

## Uninstall

First remove the package from the application:

- **Laravel**: remove the line of [Guzzle](laravel.md#packages-that-use-guzzle) if you added it, or the application will not
  start. Then run `composer remove fouteox/veille`, and delete `config/veille.php` if it exists.
- **Laravel for Go**: remove `veille.Monitor` from `main.go`, then run `go mod tidy`.
- **Laravel for Rust**: remove `VeilleServiceProvider`, then run `cargo remove veille`.

Delete the `VEILLE_` settings if there are any. Then remove Veille **and its data**:

- **Without Docker**: stop `php artisan veille` and remove its service, then delete `storage/veille`.
- **With Docker**: `docker rm --force veille && docker volume rm veille`.
- **With Kubernetes**: `kubectl delete namespace veille`.
