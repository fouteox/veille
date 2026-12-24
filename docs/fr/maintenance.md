<!-- Translated from docs/maintenance.md, git blob 228c253d22b7c45c18770a4a3f49a2ca0eac59aa -->

# Mettre à jour, sauvegarder, désinstaller

## Mettre à jour

Le paquet et Veille portent le même numéro de version : mettez les deux à jour. Les données et les clés sont conservées.

- **Avec `php artisan veille`** : `composer require fouteox/veille`, puis `php artisan reload`. Le nouveau programme est
  téléchargé avant l'arrêt de l'ancien. Si le téléchargement échoue, l'ancien continue de tourner, et
  `php artisan veille:restart` dit pourquoi.
- **Avec [le programme seul](installation.md#le-programme-seul)** : mettez le paquet à jour, arrêtez Veille, téléchargez
  à nouveau le programme, puis démarrez-le.
- **Avec Compose** : mettez à jour le paquet, et la version de l'image si vous en avez fixé une, puis
  `docker compose pull && docker compose up --detach`.
- **Avec `docker run`** : mettez le paquet à jour, puis
  `docker pull ghcr.io/fouteox/veille && docker stop veille && docker rm veille`, et relancez la première commande. Si
  vous avez fixé une version, changez-la dans les deux commandes. Les données sont dans le volume.
- **Avec Kubernetes** : mettez le paquet à jour, puis
  `helm upgrade veille oci://ghcr.io/fouteox/charts/veille --namespace veille --reset-then-reuse-values`. Si vous avez
  mis [un relais dans chaque pod](kubernetes.md#un-relais-dans-chaque-pod), changez aussi la version de son image.

Mettez à jour de la même façon les [relais](network.md#une-application-sur-une-autre-machine) des autres machines.

Si vous ne pouvez pas tout mettre à jour d'un coup, commencez par Veille, puis ses relais, puis les paquets. Un paquet ou
un relais plus ancien fonctionne avec une Veille plus récente, mais une Veille plus ancienne refuse ce qu'envoie un
relais plus récent.

Pour une nouvelle version mineure, utilisez `composer require` : `composer update` l'ignore. Après le redémarrage, le
tableau de bord peut signaler des événements perdus : l'application les a envoyés pendant que Veille était arrêtée.

### Depuis la 0.2 ou avant

L'historique est conservé, et revient à la première application qui donne son nom. Pour [en surveiller une
deuxième](installation.md#plusieurs-applications), mettez d'abord à jour le paquet de celle que Veille surveille déjà.
Une fois mises à jour, les données ne s'ouvrent plus avec une Veille plus ancienne : [sauvegardez-les](#sauvegarder) si
vous pensez revenir en arrière.

## Sauvegarder

Tout est dans un seul dossier, clés comprises : `/var/lib/veille` dans le conteneur ou sous systemd,
`storage/veille/data` avec `php artisan veille`, ou le dossier de `VEILLE_DATA`. Arrêtez Veille, copiez le dossier et
redémarrez Veille. L'application continue de tourner, mais les événements qu'elle envoie entre-temps sont perdus.

```bash
docker stop veille
docker cp veille:/var/lib/veille "veille-$(date +%F)"
docker start veille
```

Avec Compose, les trois mêmes commandes commencent par `docker compose`. Dans Kubernetes, lancez
`kubectl scale --namespace veille deployment/veille --replicas 0`, prenez un instantané du volume, puis remettez une
réplique.

Pour restaurer une sauvegarde, créez le conteneur avec un nouveau volume et arrêtez-le. Copiez le dossier avec
`docker cp veille-2026-12-22/. veille:/var/lib/veille`, puis démarrez-le. Sans Docker, recopiez-le avec l'utilisateur qui
fait tourner Veille.

## Désinstaller

Retirez d'abord le paquet de l'application :

- **Laravel for PHP** : supprimez la ligne de [Guzzle](laravel.md#les-paquets-qui-utilisent-guzzle) si vous l'avez
  ajoutée, sinon l'application ne démarrera plus. Lancez ensuite `composer remove fouteox/veille`, et supprimez
  `config/veille.php` s'il existe.
- **Laravel for Go** : retirez `veille.Monitor` de `main.go`, puis lancez `go mod tidy`.
- **Laravel for Rust** : retirez `VeilleServiceProvider`, puis lancez `cargo remove veille`.

Supprimez les réglages `VEILLE_` s'il y en a. Si Veille surveille d'autres applications, arrêtez-vous là : celle que vous
retirez quitte le tableau de bord quand ses données ont expiré, après 90 jours. Supprimez ensuite Veille **et ses
données** :

- **Avec `php artisan veille`** : arrêtez-la et retirez son service, puis supprimez `storage/veille`.
- **Avec le programme seul** : arrêtez-le et retirez son service, puis supprimez le programme et son dossier de données.
- **Avec Compose** : retirez du fichier le service `veille`, ses deux volumes et la ligne `veille-socket` de votre
  application. Lancez `docker compose up --detach --remove-orphans`, puis `docker volume rm` avec les noms que donne
  `docker volume ls`. `docker compose down --volumes` supprimerait aussi les volumes de vos autres services.
- **Avec `docker run`** : `docker rm --force veille && docker volume rm veille`.
- **Avec Kubernetes** : `kubectl delete namespace veille`.
