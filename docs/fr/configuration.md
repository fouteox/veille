<!-- Translated from docs/configuration.md, git blob 1e62d9adee1561ea51b32dcccac22b80d25489da -->

# Configuration

Tous les réglages sont des variables d'environnement facultatives. Les [paquets](#paquets) lisent les leurs dans
l'environnement de l'application. Ceux de [Veille](#veille) se placent :

- avec `php artisan veille`, dans le fichier `.env` de l'application ;
- avec [le programme seul](installation.md#le-programme-seul), dans son environnement, par exemple avec `Environment=`
  dans son unité systemd ;
- avec Docker, dans `--env` ou `environment` ;
- avec Helm, dans [`settings` ou `envFrom`](kubernetes.md#valeurs).

## Appliquer un changement

Les réglages sont lus au démarrage. Pour ceux d'un paquet, redémarrez l'application. Pour ceux de Veille :

- **Avec `php artisan veille`**, lancez d'abord `php artisan config:cache` si la configuration est en cache. Lancez
  ensuite `php artisan reload` si un gestionnaire de processus fait tourner Veille, sinon relancez vous-même
  `php artisan veille`.
- **Avec le programme seul**, redémarrez-le.
- **Avec Compose**, `docker compose up --detach`. Avec `docker run`, `docker stop veille && docker rm veille`, puis la
  première commande avec les nouveaux réglages. Les données sont dans le volume.
- **Avec Kubernetes**, `helm upgrade`. Quand seul un secret change,
  `kubectl rollout restart --namespace veille deployment/veille`.

## Veille

`veille --help` en donne aussi la liste.

| Réglage | Par défaut | Effet |
|---|---|---|
| `VEILLE_PASSWORD` | aléatoire | Mot de passe de l'utilisateur `veille` du tableau de bord, 16 caractères ou plus |
| `VEILLE_RETENTION_DAYS` | `7` | Nombre de jours d'événements à garder, de 1 à 90 |
| `VEILLE_LISTEN` | `127.0.0.1:8345` | Adresse du tableau de bord. Par défaut, le premier port libre à partir de 8345. Dans l'image, `0.0.0.0:8345` : changez plutôt le port publié |
| `VEILLE_RELAY_LISTEN` | aucune | Adresse qui reçoit les [relais](network.md#une-application-sur-une-autre-machine). Dans l'image, `0.0.0.0:8443` |
| `VEILLE_KEY` | aléatoire | Clé des relais, 64 caractères hexadécimaux |
| `VEILLE_CA_KEY` | aléatoire | Clé privée de l'autorité de certification à laquelle les relais font confiance, en PEM ou [sur une ligne](kubernetes.md#des-clés-choisies-davance) |
| `VEILLE_ASSISTANT_KEY` | aucun | Jeton des [assistants de code](assistants.md), 64 caractères hexadécimaux. Sans lui, ils n'ont pas accès à Veille tant que `veille mcp` n'en a pas créé un |
| `VEILLE_ALERT_WEBHOOK`, `VEILLE_ALERT_EMAIL`, `VEILLE_ALERT_FROM`, `VEILLE_ALERT_SMTP` | aucun | Voir [Alertes](alerts.md) |
| `VEILLE_PUBLIC_URL` | aucune | Adresse où vous ouvrez le tableau de bord, par exemple `https://veille.example.com`. Les [alertes](alerts.md) y mènent alors par un lien |
| `VEILLE_HEARTBEAT_URL` | aucune | Adresse d'un service de surveillance, appelée chaque minute tant que Veille fonctionne. Voir [Quand Veille elle-même s'arrête](alerts.md#quand-veille-elle-même-sarrête) |
| `VEILLE_DATA` | `/var/lib/veille` | Dossier des données. Deux Veille ne peuvent pas le partager, et il ne doit rien contenir d'autre |
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket des applications, dans un dossier qui ne sert à rien d'autre |

Deux seuils sont fixes : une requête est lente au-delà d'une seconde, et un N+1 est une requête SQL exécutée au moins cinq
fois dans la même requête ou le même job.

`php artisan veille` choisit lui-même le dossier des données et la socket, dans `storage/veille`. Le chart Helm fixe un
réglage de plus, `VEILLE_RELAY_SECRET`, le secret Kubernetes où les relais trouvent leur clé.

## Relais

`veille relay-env` affiche ces trois réglages.

| Réglage | Contenu |
|---|---|
| `VEILLE_SERVER` | Hôte de Veille, avec son port si ce n'est pas 8443. Avec ce réglage, le programme est un relais |
| `VEILLE_KEY` | Clé des relais |
| `VEILLE_CA` | Autorité de certification de Veille, en PEM ou sur une ligne |

Quand un envoi échoue, le journal du relais nomme le serveur, et `VEILLE_KEY` si le serveur refuse la clé.

## Paquets

Les paquets de tous les frameworks lisent ces réglages dans l'environnement de l'application :

| Réglage | Par défaut | Effet |
|---|---|---|
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket de Veille. Laravel essaie d'abord celle de `php artisan veille` |
| `VEILLE_SAMPLE_PERCENT` | `100` | Pourcentage des traces qui gardent leurs requêtes SQL et leurs appels sortants. Les autres sont tout de même comptées, et une requête, un job, une commande ou une tâche qui échoue ou dépasse une seconde garde toujours les siens |
| `VEILLE_MASK_MESSAGES` | `false` | Masque tout le message des erreurs. Par défaut, seuls sont masqués les valeurs entre guillemets, les e-mails, les jetons, les mots de passe, les adresses IP, les longs nombres et ce qui suit l'hôte dans une URL : un nom sans guillemets reste visible |
| `VEILLE_APP_NAME` | `APP_NAME` | Nom de l'application dans Veille, quand [plusieurs applications](installation.md#plusieurs-applications) la partagent |
| `VEILLE_RELEASE` | commit Git, aucune en Rust | Version de l'application, affichée avec chaque requête, job et problème |
| `VEILLE_SERVER_NAME` | nom d'hôte | Nom affiché pour ce serveur |

Avec `APP_ENV=testing`, rien n'est enregistré, sauf si `VEILLE_SOCKET` est réglé.

Quelques réglages changent d'un framework à l'autre : voir [Laravel for PHP](laravel.md#réglages), [Laravel for
Go](laravel-go.md#réglages) et [Laravel for Rust](laravel-rust.md#réglages).
