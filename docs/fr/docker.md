<!-- Translated from docs/docker.md, git blob 5cc14d9eeb16b2230e5d030500da30d3a90c0805 -->

# Docker

## Avec Compose

Ajoutez Veille à côté de votre application, avec un volume pour la socket qu'elles partagent. C'est la même chose avec
Sail, Coolify et Dokploy :

```yaml
services:
  veille:
    image: ghcr.io/fouteox/veille
    restart: unless-stopped
    ports: ["127.0.0.1:8345:8345"]
    volumes: ["veille:/var/lib/veille", "veille-socket:/run/veille"]
  app: # Votre application, "laravel.test" avec Sail. Gardez le reste du service.
    volumes: ["veille-socket:/run/veille"]
volumes:
  veille:
  veille-socket:
```

```bash
docker compose up --detach
docker compose exec veille veille url
```

La seconde commande affiche l'adresse du tableau de bord. Cette adresse contient l'utilisateur, `veille`, et le mot de
passe : le navigateur les demande si vous passez par un nom de domaine.

Sur un serveur, [ouvrez le tableau de bord par un tunnel SSH ou un nom de
domaine](network.md#ouvrir-le-tableau-de-bord-depuis-un-autre-ordinateur). Avec Coolify ou Dokploy, retirez `ports` et
donnez au service `veille` un domaine sur le port 8345.

Ajoutez ensuite le paquet de votre framework : [Laravel for PHP](laravel.md), [Laravel for Go](laravel-go.md) ou
[Laravel for Rust](laravel-rust.md).

Dans le reste de la documentation, remplacez `docker exec veille` par `docker compose exec veille`.

## Avec docker run

Pour une application qui tourne directement sur une machine Linux :

```bash
docker run --detach --name veille --restart unless-stopped --publish 127.0.0.1:8345:8345 \
  --volume veille:/var/lib/veille --volume /run/veille:/run/veille ghcr.io/fouteox/veille
docker exec veille veille url
```

Le paquet trouve alors Veille dans `/run/veille`, sans aucun réglage.

Si Veille ne démarre pas, `docker logs veille` dit pourquoi. Si le port 8345 est déjà pris, lancez `docker rm veille`,
puis publiez-en un autre, par exemple `127.0.0.1:8346:8345`. `veille url` affiche toujours le port 8345 : ouvrez 8346.

## En production

Fixez l'image à la version de votre paquet, `ghcr.io/fouteox/veille:<version>`, et mettez les deux à jour ensemble. Sans
version, Docker prend la plus récente.

[compose.yaml](../../compose.yaml) met aussi le système de fichiers en lecture seule et retire les capacités dont Veille
n'a pas besoin.

## Plusieurs applications

Elles peuvent [partager une installation de Veille](installation.md#plusieurs-applications). Avec `docker run`, il n'y a
rien à changer. Avec Compose, montez `veille-socket` dans chaque application. Si elles sont dans plusieurs projets
Compose, déclarez ce volume avec `external: true` dans les autres, sous le nom que donne `docker volume ls`.

Pour les séparer complètement, lancez Veille une fois pour chacune, avec un nom, un port, un volume et un dossier
différents :

```bash
docker run --detach --name veille-shop --restart unless-stopped --publish 127.0.0.1:8346:8345 \
  --volume veille-shop:/var/lib/veille --volume /run/veille-shop:/run/veille ghcr.io/fouteox/veille
```

Réglez ensuite `VEILLE_SOCKET=/run/veille-shop/events.sock` dans l'application. `veille url` et `veille mcp` affichent
toujours le port 8345 : prenez 8346 à la place.
