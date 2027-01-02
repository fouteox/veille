<!-- Translated from docs/maintenance.md, git blob a4c998671db058a2c114383e9e5e9891ce815d08 -->

# Mettre à jour, sauvegarder, désinstaller

## Mettre à jour

Le paquet et Veille portent le même numéro de version : mettez les deux à jour. Les données et les clés sont conservées.
Avant une nouvelle version mineure, comme la 0.8, lisez ses [notes de
version](https://github.com/fouteox/veille/releases).

- **Avec `php artisan veille`** : `composer require fouteox/veille`, puis `php artisan reload`, ou
  `php bin/console veille:restart` dans Symfony. Le nouveau programme est téléchargé avant l'arrêt de l'ancien. Si le
  téléchargement échoue, l'ancien continue de tourner, et `php artisan veille:restart` dit pourquoi. Sans gestionnaire
  de processus, relancez vous-même `php artisan veille`.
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

Si vous ne pouvez pas tout mettre à jour d'un coup, commencez par Veille, puis ses relais, puis les paquets. Un paquet
ou un relais plus ancien fonctionne avec une Veille plus récente, mais une Veille plus ancienne peut refuser ce
qu'envoie un relais plus récent.

Pour une nouvelle version mineure, utilisez `composer require` : `composer update` l'ignore. Après le redémarrage, le
tableau de bord peut signaler des événements perdus : l'application les a envoyés pendant que Veille était arrêtée.

Vous pouvez revenir à une version plus ancienne de Veille, jusqu'à la 0.5, avec les mêmes données.

### Depuis la 0.4 ou avant

L'historique est conservé. Une fois mises à jour, les données ne s'ouvrent plus avec une Veille plus ancienne :
[sauvegardez-les](#sauvegarder) si vous pensez revenir en arrière.

Si vous venez de la 0.2 ou d'une version antérieure, l'historique revient à la première application qui donne son nom.
Pour [en surveiller une deuxième](installation.md#plusieurs-applications), mettez d'abord à jour le paquet de celle que
Veille surveille déjà.

## Sauvegarder

Tout est dans un seul dossier, clés comprises : `/var/lib/veille` dans le conteneur ou sous systemd,
`storage/veille/data` avec `php artisan veille`, ou le dossier de `VEILLE_DATA`. Arrêtez Veille, copiez le dossier et
redémarrez Veille : une copie faite pendant qu'elle tourne peut être abîmée, sans que rien le dise. L'application
continue de tourner, mais les événements qu'elle envoie entre-temps sont perdus.

```bash
docker stop veille
docker cp veille:/var/lib/veille "veille-$(date +%F-%H%M)"
docker start veille
```

Avec Compose, les trois mêmes commandes commencent par `docker compose`. Sans Docker, copiez le dossier avec
l'utilisateur qui fait tourner Veille, ou en root avec `cp -a`, qui garde le propriétaire des fichiers.

Dans Kubernetes, si Argo CD ou Flux gère Veille, suspendez d'abord sa synchronisation automatique, qui relancerait
Veille pendant votre copie. Lancez ensuite `kubectl scale --namespace veille deployment/veille --replicas 0`, prenez un
instantané du volume, puis remettez une réplique. Pendant ce temps, les relais gardent les événements, cinq minutes au
plus. Le volume par défaut de k3s ne permet pas d'instantané. C'est un dossier du nœud, à copier en root avec `cp -a`.
Cette commande l'affiche :

```bash
kubectl get persistentvolume --output jsonpath='{.spec.hostPath.path}{.spec.local.path}' \
  "$(kubectl get persistentvolumeclaim veille --namespace veille --output jsonpath='{.spec.volumeName}')"
```

Pour restaurer une sauvegarde, créez le conteneur avec un nouveau volume et arrêtez-le. Copiez le dossier avec
`docker cp veille-2026-12-22-1030/. veille:/var/lib/veille`, puis démarrez-le. Sans Docker, arrêtez Veille, videz son
dossier de données, copiez-y la sauvegarde de la même façon, puis démarrez Veille.

Ne copiez jamais une sauvegarde par-dessus les fichiers d'une autre Veille : si elle a été tuée, ceux qu'elle laisse
abîment la sauvegarde.

Dans Kubernetes, faites de même après une nouvelle installation, puis redémarrez les relais, qui ont la clé de cette
installation : `kubectl rollout restart --namespace veille daemonset/veille-relay`.

## Désinstaller

Retirez d'abord le paquet de l'application :

- **Laravel for PHP** : supprimez la ligne de [Guzzle](laravel.md#les-paquets-qui-utilisent-guzzle) si vous l'avez
  ajoutée, sinon l'application ne démarrera plus. Lancez ensuite `composer remove fouteox/veille`, et supprimez
  `config/veille.php` s'il existe.
- **Laravel for Go** : retirez `veille.Monitor` et son import de `main.go`, puis lancez `go mod tidy`.
- **Laravel for Rust** : retirez `VeilleServiceProvider`, puis lancez `cargo remove veille`.
- **Symfony** : lancez `composer remove fouteox/veille`. Sans Flex, retirez d'abord sa ligne de `config/bundles.php`.

Supprimez les réglages `VEILLE_` s'il y en a. Si Veille surveille d'autres applications, arrêtez-vous là. Les données de
celle que vous retirez expirent après 90 jours, sauf les [fichiers `.damaged`](limits.md#événements-perdus), à supprimer
vous-même. Elle quitte le tableau de bord au démarrage suivant de Veille. Seule la première application que Veille a
surveillée reste dans la liste, vide.

Pour la retirer tout de suite, avec son historique, arrêtez Veille, supprimez le dossier `applications/<numéro>` de son
dossier de données, puis démarrez Veille. Le numéro est la valeur de `app` dans l'adresse du tableau de bord quand il
affiche cette application. La première application n'y a pas de numéro, et ne peut pas être retirée ainsi.

Avec Docker, supprimez ce dossier avec une autre image, car celle de Veille n'a pas de commande pour cela. Ici pour le
numéro 2. Avec Compose, `docker compose ps` donne le nom du conteneur :

```bash
docker stop veille
docker run --rm --volumes-from veille busybox rm -r /var/lib/veille/applications/2
docker start veille
```

Si Veille ne surveille rien d'autre, supprimez-la **avec ses données** :

- **Avec `php artisan veille`** : arrêtez-la et retirez son service, puis supprimez `storage/veille`.
- **Avec le programme seul** : arrêtez-le et retirez son service, puis supprimez le programme et son dossier de données.
- **Avec Compose** : retirez du fichier le service `veille`, ses deux volumes et la ligne `veille-socket` de votre
  application. Lancez `docker compose up --detach --remove-orphans`, puis `docker volume rm` avec les noms que donne
  `docker volume ls`. `docker compose down --volumes` supprimerait aussi les volumes de vos autres services.
- **Avec `docker run`** : `docker rm --force veille && docker volume rm veille`.
- **Avec Kubernetes** : `kubectl delete namespace veille`.
