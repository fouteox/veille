<!-- Translated from docs/configuration.md, git blob 5b624a4f5a940a5bab076c5eb6a090bc8f3ea5a7 -->

# Configuration

Tous les réglages sont des variables d'environnement facultatives. Les [paquets](#paquets) lisent les leurs dans
l'environnement de l'application. Ceux de [Veille](#veille) se placent :

- avec `php artisan veille`, dans le fichier `.env` de l'application ;
- avec [le programme seul](installation.md#le-programme-seul), dans son environnement, ou dans `/etc/veille.env` avec
  systemd ;
- avec Docker, dans `--env` ou `environment` ;
- avec Helm, dans [`settings` ou `envFrom`](kubernetes.md#valeurs).

## Appliquer un changement

Les réglages sont lus au démarrage. Dans une application PHP dont la configuration est en cache, lancez d'abord
`php artisan config:cache`. Pour les réglages d'un paquet, redémarrez l'application. Pour ceux de Veille :

- **Avec `php artisan veille`**, lancez `php artisan reload` si un gestionnaire de processus fait tourner Veille. Sinon,
  relancez vous-même `php artisan veille` ou `php artisan dev`.
- **Avec le programme seul**, redémarrez-le.
- **Avec Compose**, `docker compose up --detach`. Avec `docker run`, `docker stop veille && docker rm veille`, puis la
  première commande avec les nouveaux réglages. Les données sont dans le volume.
- **Avec Kubernetes**, [`helm upgrade`](kubernetes.md#valeurs) avec `--reset-then-reuse-values`, qui garde vos autres
  valeurs. Quand seul un secret change, `kubectl rollout restart --namespace veille deployment/veille`.

## Veille

`veille --help` en donne aussi la liste.

| Réglage | Par défaut | Effet |
|---|---|---|
| `VEILLE_PASSWORD` | aléatoire | Mot de passe de l'utilisateur `veille` du tableau de bord, 16 caractères ou plus |
| `VEILLE_RETENTION_DAYS` | `7` | Nombre de jours d'événements à garder, de 1 à 90 |
| `VEILLE_LISTEN` | `127.0.0.1:8345` | Adresse du tableau de bord. Par défaut, le premier port libre à partir de 8345. Dans l'image, `0.0.0.0:8345` : changez plutôt le port publié |
| `VEILLE_RELAY_LISTEN` | aucune | Adresse qui reçoit les [relais](network.md#une-application-sur-une-autre-machine). Dans l'image, `0.0.0.0:8443` |
| `VEILLE_KEY` | aléatoire | Clé des relais, 64 caractères hexadécimaux |
| `VEILLE_CA_KEY` | aléatoire | Clé privée de l'autorité de certification à laquelle les relais font confiance, en PEM ou [sur une ligne](kubernetes.md#des-clés-choisies-davance) |
| `VEILLE_ASSISTANT_KEY` | aucun | Jeton des [assistants de code](assistants.md), 64 caractères hexadécimaux. Sans lui, ils n'ont pas accès à Veille tant que `veille mcp` n'en a pas créé un |
| `VEILLE_ALERT_WEBHOOK`, `VEILLE_ALERT_EMAIL`, `VEILLE_ALERT_FROM`, `VEILLE_ALERT_SMTP` | aucun | Voir [Alertes](alerts.md) |
| `VEILLE_PUBLIC_URL` | aucune | Adresse où vous ouvrez le tableau de bord, par exemple `https://veille.example.com`. Les [alertes](alerts.md) y mènent alors par un lien |
| `VEILLE_REPOSITORY` | aucune | Adresse du code sur GitHub. Voir [Des liens vers GitHub](#des-liens-vers-github) |
| `VEILLE_HEARTBEAT_URL` | aucune | Adresse d'un service de surveillance, appelée chaque minute tant que Veille fonctionne. Voir [Quand Veille elle-même s'arrête](alerts.md#quand-veille-elle-même-sarrête) |
| `VEILLE_DATA` | `/var/lib/veille` | Dossier des données. Deux Veille ne peuvent pas le partager, et il ne doit rien contenir d'autre |
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket des applications, dans un dossier qui ne sert à rien d'autre |

Deux seuils sont fixes : une requête est lente au-delà d'une seconde, et un N+1 est une requête SQL exécutée au moins
cinq fois dans la même requête, le même job, la même commande ou la même tâche planifiée.

`php artisan veille` choisit lui-même le dossier des données et la socket, dans `storage/veille`. Le chart Helm fixe un
réglage de plus, `VEILLE_RELAY_SECRET`, le secret Kubernetes où les relais trouvent leur clé.

## Des liens vers GitHub

Indiquez à Veille où se trouve le code de l'application. Sur la page d'un problème, chaque ligne de votre code mène alors
à GitHub, et le bouton « Créer une issue » ouvre un formulaire déjà rempli. Veille n'a besoin ni d'un accès à GitHub, ni
d'un jeton.

```bash
VEILLE_REPOSITORY=https://github.com/acme/shop
# L'application est dans un dossier du dépôt : ajoutez-le, sans la branche.
VEILLE_REPOSITORY=https://github.com/acme/shop/apps/api
# Plusieurs applications, par le nom que Veille affiche. Dans un .env, un nom avec une espace demande des guillemets
# autour de la valeur.
VEILLE_REPOSITORY=Shop=https://github.com/acme/shop,Blog=https://github.com/acme/blog
```

Une adresse sans nom est celle de la première application seulement, celle que le tableau de bord ouvre par défaut. Un
serveur GitHub Enterprise convient aussi.

- Les liens ouvrent la version de la dernière occurrence : `VEILLE_RELEASE` doit donc être un commit, un tag ou une branche
  que GitHub connaît. Sans version, ils ouvrent la branche par défaut, où la ligne a pu bouger. En Rust, réglez
  `VEILLE_RELEASE` au déploiement.
- Le formulaire contient l'erreur, sa route ou son job, sa pile ou sa requête SQL, masqués comme tout dans Veille, le
  nombre d'occurrences et d'utilisateurs touchés, et l'adresse du problème. Il laisse de côté les serveurs et les
  dernières occurrences. GitHub reçoit ce texte quand vous ouvrez le formulaire, et le publie quand vous l'envoyez :
  dans un dépôt public, relisez-le avant.

## Relais

`veille relay-env` affiche ces trois réglages.

| Réglage | Contenu |
|---|---|
| `VEILLE_SERVER` | Hôte de Veille, avec son port si ce n'est pas 8443. Avec ce réglage, le programme est un relais |
| `VEILLE_KEY` | Clé des relais |
| `VEILLE_CA` | Autorité de certification de Veille, en PEM ou sur une ligne |

Quand un envoi échoue, le journal du relais nomme le serveur, et `VEILLE_KEY` si le serveur refuse la clé.

## Paquets

Les paquets de tous les frameworks lisent ces réglages dans l'environnement de l'application ou son fichier `.env` :

| Réglage | Par défaut | Effet |
|---|---|---|
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket de Veille. Laravel for PHP essaie d'abord celle de `php artisan veille` |
| `VEILLE_SAMPLE_PERCENT` | `100` | Pourcentage des traces qui gardent leurs requêtes SQL et leurs appels sortants. Les autres sont tout de même comptées, et une requête, un job, une commande ou une tâche qui échoue ou dépasse une seconde garde toujours les siens |
| `VEILLE_MASK_MESSAGES` | `false` | Masque tout le message des erreurs. Par défaut, seuls sont masqués les valeurs entre guillemets, les e-mails, les jetons, les mots de passe, les adresses IP, les longs nombres et ce qui suit l'hôte dans une URL : un nom sans guillemets reste visible |
| `VEILLE_APP_NAME` | `APP_NAME` | Nom de l'application dans Veille, quand [plusieurs applications](installation.md#plusieurs-applications) la partagent |
| `VEILLE_RELEASE` | commit Git, aucune en Rust | Version de l'application, affichée avec chaque requête, job et problème |
| `VEILLE_SERVER_NAME` | nom d'hôte | Nom affiché pour ce serveur |

Avec `APP_ENV=testing`, rien n'est enregistré, sauf si `VEILLE_SOCKET` est réglé.

Quelques réglages changent d'un framework à l'autre : voir [Laravel for PHP](laravel.md#réglages), [Laravel for
Go](laravel-go.md#réglages) et [Laravel for Rust](laravel-rust.md#réglages).
