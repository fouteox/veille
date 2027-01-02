<!-- Translated from docs/configuration.md, git blob 1e6f365c23c6bb0a8ba1644ca594405ef388ab29 -->

# Configuration

Tous les réglages sont des variables d'environnement facultatives. Les [paquets](#paquets) lisent les leurs dans
l'environnement de l'application. Ceux de [Veille](#veille) se placent :

- avec `php artisan veille`, ou `php bin/console veille` [dans Symfony](symfony.md), dans le fichier `.env` de
  l'application ;
- avec [le programme seul](installation.md#le-programme-seul), dans son environnement, ou dans `/etc/veille.env` avec
  systemd ;
- avec Docker, dans `--env` ou `environment` ;
- avec Helm, dans [`settings` ou `envFrom`](kubernetes.md#valeurs). Ceux dont le nom finit par `_KEY` ne vont que dans
  `envFrom`.

## Appliquer un changement

Les réglages sont lus au démarrage. Si Laravel for PHP garde sa configuration en cache, lancez d'abord
`php artisan config:cache`. Si Symfony lit ses fichiers `.env` dans `.env.local.php`, lancez d'abord
`composer dump-env prod`. Pour les réglages d'un paquet, redémarrez l'application. Pour ceux de Veille :

- **Avec `php artisan veille`**, lancez `php artisan reload` si un gestionnaire de processus fait tourner Veille. Sinon,
  relancez vous-même `php artisan veille` ou `php artisan dev`. Dans Symfony, `php bin/console veille:restart` remplace
  `php artisan reload`.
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
| `VEILLE_RETENTION_DAYS` | `7` | Nombre de jours d'événements à garder en plus du jour en cours, de 1 à 90. Les jours sont en UTC. Les totaux par heure restent 90 jours, et un problème 90 jours après sa dernière occurrence, avec son dernier message et sa pile |
| `VEILLE_LISTEN` | `127.0.0.1:8345` | Adresse du tableau de bord. Par défaut, le premier port libre à partir de 8345. Dans l'image, `0.0.0.0:8345` : changez plutôt le port publié |
| `VEILLE_RELAY_LISTEN` | aucune | Adresse qui reçoit les [relais](network.md#une-application-sur-une-autre-machine). Dans l'image, `0.0.0.0:8443` |
| `VEILLE_KEY` | aléatoire | Clé des relais, 64 caractères hexadécimaux |
| `VEILLE_CA_KEY` | aléatoire | Clé privée de l'autorité de certification à laquelle les relais font confiance, en PEM ou [sur une ligne](kubernetes.md#des-clés-choisies-davance) |
| `VEILLE_ASSISTANT_KEY` | aucun | Jeton des [assistants de code](assistants.md), 64 caractères hexadécimaux. Sans lui, ils n'ont pas accès à Veille tant que `veille mcp` n'en a pas créé un |
| `VEILLE_ALERT_WEBHOOK`, `VEILLE_ALERT_EMAIL`, `VEILLE_ALERT_FROM`, `VEILLE_ALERT_SMTP` | aucun | Voir [Alertes](alerts.md) |
| `VEILLE_PUBLIC_URL` | aucune | Adresse où vous ouvrez le tableau de bord, par exemple `https://veille.example.com`. Les [alertes](alerts.md) y mènent alors par un lien |
| `VEILLE_REPOSITORY` | aucune | Adresse du code sur GitHub, GitLab ou Bitbucket. Voir [Des liens vers votre code](#des-liens-vers-votre-code) |
| `VEILLE_HEARTBEAT_URL` | aucune | Adresse d'un service de surveillance, appelée chaque minute tant que Veille fonctionne. Voir [Quand Veille elle-même s'arrête](alerts.md#quand-veille-elle-même-sarrête) |
| `VEILLE_DATA` | `/var/lib/veille` | Dossier des données. Deux Veille ne peuvent pas le partager, et il ne doit rien contenir d'autre. Laissez Veille le créer : elle garde le mot de passe et les clés qu'elle y trouve |
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket des applications, dans un dossier qui ne sert à rien d'autre |

Deux seuils sont fixes : une requête est lente au-delà d'une seconde, et un N+1 est une requête SQL exécutée au moins
cinq fois dans la même requête, le même job, la même commande ou la même tâche planifiée. La page
[Alertes](alerts.md#ce-qui-nenvoie-pas-dalerte) dit quand ils deviennent des problèmes.

`php artisan veille` choisit lui-même le dossier des données et la socket, dans `storage/veille`. Le chart Helm fixe un
réglage de plus, `VEILLE_RELAY_SECRET`, le secret Kubernetes où les relais trouvent leur clé.

## Des liens vers votre code

Indiquez à Veille où se trouve le code de l'application, sur GitHub, GitLab ou Bitbucket. Sur la page d'un problème, et
dans la pile d'une erreur d'une trace, chaque ligne de votre code mène alors à son fichier sur ce service. Avec GitHub
et GitLab, le bouton « Créer une issue GitHub » ou « Créer une issue GitLab » d'un problème ouvre aussi un formulaire
déjà rempli. Bitbucket [n'a plus
d'issues](https://community.atlassian.com/forums/discussion/3193882/announcing-sunset-of-bitbucket-issues-and-wikis) :
copiez plutôt le texte du problème avec le bouton « Copier ». Veille n'a besoin ni d'un accès à ces services, ni d'un
jeton.

```bash
VEILLE_REPOSITORY=https://github.com/acme/shop
# L'application est dans un dossier du dépôt : ajoutez-le, sans la branche.
VEILLE_REPOSITORY=https://github.com/acme/shop/apps/api
# Plusieurs applications, par le nom que Veille affiche. Dans un .env, un nom avec une espace demande des guillemets
# autour de la valeur.
VEILLE_REPOSITORY=Shop=https://github.com/acme/shop,Blog=https://gitlab.com/acme/blog
```

Une adresse sans nom est celle de la première application seulement, celle que le tableau de bord ouvre par défaut. La
forme de l'adresse dépend du service :

| Service | Adresse, puis le dossier de l'application si elle en a un |
|---|---|
| GitHub, ou un serveur GitHub Enterprise | `https://github.com/acme/shop/apps/api` |
| GitLab, ou un serveur dont le nom contient `gitlab` | `https://gitlab.com/acme/web/shop/-/apps/api`. Le `/-/` termine le nom du projet, qui peut être dans plusieurs groupes |
| GitLab sur un serveur qui porte un autre nom | `https://git.example.com/acme/shop/-/`. Gardez le `/-/`, même sans dossier : il indique à Veille qu'il s'agit d'un GitLab |
| Bitbucket Cloud | `https://bitbucket.org/acme/shop/src/main/apps/api`, comme le navigateur l'affiche. Gardez `src/main`, ou une autre branche : Veille la laisse de côté, et `src/api` seul désignerait une branche nommée `api` |
| Bitbucket Data Center | `https://git.example.com/projects/ACME/repos/shop/browse/apps/api` |

- Les liens ouvrent la version de la dernière occurrence, ou celle de la trace : `VEILLE_RELEASE` doit donc être un
  commit, un tag ou une branche que le service connaît. Sans version, ils ouvrent la branche par défaut, où la ligne a
  pu bouger. En Rust, réglez `VEILLE_RELEASE` au déploiement. Bitbucket Cloud ne sait pas ouvrir un tag ou une branche
  dont le nom contient un `/` : donnez le commit, sinon Veille n'affiche pas de lien.
- Le formulaire contient l'erreur, sa route ou son job, sa pile ou sa requête SQL, masqués comme tout dans Veille, le
  nombre d'occurrences et d'utilisateurs touchés, sa première et sa dernière date avec leur version, et l'adresse du
  problème. Il laisse de côté le journal, les serveurs et les dernières occurrences, que le texte du bouton « Copier »
  contient. Le service reçoit ce texte quand vous ouvrez le formulaire, et le publie quand vous l'envoyez : dans un
  dépôt public, relisez-le avant.

## Relais

`veille relay-env` affiche ces trois réglages.

| Réglage | Contenu |
|---|---|
| `VEILLE_SERVER` | Hôte de Veille, avec son port si ce n'est pas 8443. Avec ce réglage, le programme est un relais |
| `VEILLE_KEY` | Clé des relais |
| `VEILLE_CA` | Autorité de certification de Veille, en PEM ou sur une ligne |

Quand un envoi échoue, le journal du relais nomme le serveur, et `VEILLE_KEY` ou `VEILLE_CA` si ce réglage est faux.

## Paquets

Les paquets de tous les frameworks lisent ces réglages dans l'environnement de l'application ou son fichier `.env` :

| Réglage | Par défaut | Effet |
|---|---|---|
| `VEILLE_SOCKET` | `/run/veille/events.sock` | Socket de Veille. En PHP, le paquet essaie d'abord celle de `php artisan veille` |
| `VEILLE_SAMPLE_PERCENT` | `100` | Pourcentage des traces qui gardent leurs requêtes SQL et leurs appels sortants. Les autres sont tout de même comptées, et une requête, un job, une commande ou une tâche qui échoue ou dépasse une seconde garde toujours les siens |
| `VEILLE_MASK_MESSAGES` | `false` | `true` masque tout le message des erreurs, et n'envoie aucune ligne du journal. Voir [Le masquage des messages](#le-masquage-des-messages) |
| `VEILLE_LOGS` | `false` | `true` envoie toutes les lignes du journal. Voir [Tout le journal](#tout-le-journal) |
| `VEILLE_APP_NAME` | `APP_NAME`, aucun dans Symfony | Nom de l'application dans Veille, quand [plusieurs applications](installation.md#plusieurs-applications) la partagent |
| `VEILLE_RELEASE` | commit Git, aucune en Rust | Version de l'application, affichée avec chaque requête, job et problème |
| `VEILLE_SERVER_NAME` | nom d'hôte | Nom affiché pour ce serveur |

Avec `APP_ENV=testing`, ou `test` dans Symfony, rien n'est enregistré, sauf si `VEILLE_SOCKET` est réglé.

Quelques réglages changent d'un framework à l'autre : voir [Laravel for PHP](laravel.md#réglages), [Laravel for
Go](laravel-go.md#réglages), [Laravel for Rust](laravel-rust.md#réglages) et [Symfony](symfony.md#réglages).

### Le masquage des messages

Les valeurs SQL sont toujours masquées. Dans le message d'une erreur, le paquet masque par défaut :

- les valeurs entre guillemets, les e-mails, les adresses IP, les nombres de cinq chiffres ou plus et la plupart des
  jetons de 16 caractères ou plus ;
- le mot qui suit `=`, ou `password:`, `token:` et d'autres mots semblables ;
- les mots de passe dans une adresse, et ce qui suit l'hôte dans une URL.

Le reste est visible, comme un nom sans guillemets ou la fin de `password: deux mots`.

Les noms de votre code le restent aussi, même entre guillemets, dans les erreurs courantes seulement : une classe, une
interface ou un trait introuvable, une constante non définie, une propriété lue sur null, un champ que serde ne trouve
pas en Rust, et la table ou la colonne dans les erreurs de MySQL, de MariaDB et de PostgreSQL, comme
`Unknown column 'colour' in 'field list'`. La base ou le schéma placé devant une table reste masqué. Dans du SQL écrit à
la main, une valeur sans guillemets que la base prend pour une colonne peut donc apparaître.

Avec `VEILLE_MASK_MESSAGES=true`, rien du message n'est envoyé, ni aucune ligne du journal. Écrivez `true` ou `false`,
pas `on` ni `off`.

Pour compter les utilisateurs touchés par un problème, le paquet envoie aussi une empreinte de l'utilisateur connecté,
jamais son identifiant ni son nom. En Rust, il le fait [si vous le
demandez](laravel-rust.md#compter-les-utilisateurs-touchés). [Données personnelles](personal-data.md) dit ce que Veille
peut garder d'autre sur une personne, et comment l'effacer.

### Le journal avant une erreur

Quand une requête, un job, une commande ou une tâche planifiée échoue, ou rencontre une erreur, le paquet envoie aussi
les 20 dernières lignes que l'application a écrites dans son journal avant cette erreur. Le problème et la trace les
montrent. Sans erreur, aucune ligne n'est envoyée, sauf si vous demandez [tout le journal](#tout-le-journal).

- Seul ce que garde votre journal est envoyé : avec `LOG_LEVEL=error`, un avertissement ne l'est pas. Dans Symfony, [le
  niveau de vos *handlers* ne compte pas](symfony.md#ce-que-veille-reçoit-du-journal).
- Ne sont jamais envoyées : en PHP, les annonces d'obsolescence (*deprecations*) ; en Go et en Rust, les lignes de
  Laravel lui-même de niveau inférieur à un avertissement ; en Rust, celles des autres dépendances de niveau inférieur à
  une erreur.
- Une ligne a son heure, son niveau et son texte, masqué comme le message d'une erreur et coupé à 1 Ko. Les données qui
  accompagnent le texte restent dans l'application, sauf l'erreur que porte une ligne en Go, ou le champ `error` d'une
  ligne en Rust, qui termine son texte. Dans Symfony, les numéros courts, les dates, les références et les valeurs
  d'enum remplissent aussi ses `{placeholders}`.

### Tout le journal

Avec `VEILLE_LOGS=true`, Veille garde toutes les lignes que votre application écrit dans son journal. L'écran Journal
les recherche, et chaque ligne mène à sa trace, qui montre les lignes de la même requête, du même job ou de la même
commande. Mettez à jour Veille et ses relais en 0.6 ou plus récent avant d'activer ce réglage : une version plus
ancienne refuse ces lignes, et peut refuser les erreurs envoyées avec elles.

- Les mêmes lignes qu'[avant une erreur](#le-journal-avant-une-erreur) sont envoyées, mais toutes, et avec leurs
  données. Celles de `Context` dans Laravel for PHP, de `extra` dans Symfony, du `log.With` de Laravel en Go, des spans
  et de `laravel::context` en Rust restent dans l'application. En Go, celles de `slog.With` sont envoyées.
- La page d'un problème montre les lignes qui précèdent sa dernière erreur avec leurs données. Le bouton « Copier » et les
  [assistants de code](assistants.md) laissent ces données de côté.
- Les nombres jusqu'à huit chiffres, les dates et les références comme `ORD-290255` restent visibles : ils mènent à une
  commande ou à un utilisateur. Le reste est [masqué](#le-masquage-des-messages) comme le message d'une erreur. Dans les
  données, tout autre texte devient `?`, mais les noms de leurs clés restent. En PHP, la valeur d'un enum reste aussi
  et, dans Laravel, le numéro d'un modèle. En Rust, une liste écrite avec `?`, comme `ids = ?ids`, devient `?` elle
  aussi.
- Un téléphone, une carte ou un code à usage unique est reconnu au mot qui le précède, comme dans `phone: 91234567` ou
  `otp=482913`. `Code 482913 envoyé` reste visible, comme un nom sans guillemets ou un mot de passe écrit dans une
  phrase : placez ces valeurs dans les données. Nommez-y un code `otp`, par exemple : sous le nom `code`, il reste
  visible.
- En PHP, les lignes partent après la réponse. Une requête ou un job qui dure les envoie environ toutes les secondes,
  ou toutes les 500 lignes, quand il en écrit une nouvelle. S'il est tué, celles qu'il a écrites depuis le dernier envoi sont
  perdues. En Go et en Rust, elles partent en une fraction de seconde.
- Un million de lignes courtes, d'une centaine de caractères, prend de 10 à 40 Mo. Des lignes longues, avec beaucoup de
  données, peuvent prendre 200 Mo. Elles sont supprimées avec leur jour, après `VEILLE_RETENTION_DAYS`. Les nouvelles
  lignes sont refusées [bien avant que le volume soit plein](limits.md#événements-perdus).
