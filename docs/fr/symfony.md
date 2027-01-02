<!-- Translated from docs/symfony.md, git blob cbcbb56d3b0c425ae185ac6dfed012994f58a35e -->

# Symfony

Le paquet demande Symfony 7.4 LTS ou plus récent, avec PHP 8.4 ou plus récent. Avec Doctrine, il demande
DoctrineBundle 3 ou plus récent.

## Installer

Sur un serveur, lisez d'abord [Sur un serveur](#sur-un-serveur) : l'utilisateur qui lance ces commandes compte.

Dans l'application (sans la seconde commande si Veille tourne dans [Docker](docker.md) ou
[Kubernetes](kubernetes.md)) :

```bash
composer require fouteox/veille
php bin/console veille
```

La seconde commande télécharge Veille, la démarre et affiche l'adresse du tableau de bord. Ouvrez une page de votre
application : sa route apparaît en quelques secondes. `php bin/console veille:url` affiche à nouveau l'adresse.

Symfony Flex active le bundle. Sans Flex, ajoutez `Veille\VeilleBundle::class => ['all' => true]` à
`config/bundles.php`.

Pour démarrer Veille avec `symfony serve`, ajoutez-la aux workers de `.symfony.local.yaml` :

```yaml
workers:
  veille:
    cmd: ['symfony', 'console', 'veille']
```

Les autres pages de cette documentation écrivent `php artisan`, la commande de Laravel. Dans Symfony, les commandes de
Veille ont les mêmes noms, après `php bin/console`. Là où ces pages écrivent `storage/veille`, lisez
`var/share/prod/veille`, avec le nom de votre environnement, ou `var/veille` si `APP_SHARE_DIR` n'est pas défini.

Si vous passez de `php bin/console veille` à Docker, arrêtez Veille et supprimez ce dossier, avec les données qu'il
contient. Sinon, le paquet continue d'envoyer à cet endroit.

## Sur un serveur

Lancez `php bin/console veille` avec l'outil qui fait déjà tourner vos workers de Messenger, comme Supervisor ou
systemd. Par exemple, avec systemd :

```ini
# /etc/systemd/system/veille.service, puis : systemctl enable --now veille
[Unit]
StartLimitIntervalSec=0

[Service]
User=www-data
WorkingDirectory=/var/www/application
ExecStart=/usr/bin/php bin/console veille
Restart=always
RestartSec=1

[Install]
WantedBy=multi-user.target
```

- Le tableau de bord n'écoute que sur le serveur. [Ouvrez-le depuis votre ordinateur ou votre
  téléphone](network.md#ouvrir-le-tableau-de-bord-depuis-un-autre-ordinateur), avec ou sans nom de domaine.
- Lancez toutes les commandes de Veille avec l'utilisateur de ce service, même la première fois :
  `sudo -u www-data php bin/console veille`. Si un autre utilisateur l'a démarrée d'abord, arrêtez-la puis lancez
  `sudo chown -R www-data var/share`.
- Après l'installation, lancez `php bin/console messenger:stop-workers` et rechargez PHP-FPM, par exemple avec
  `sudo systemctl reload php8.4-fpm`, pour que les processus en cours chargent le paquet.
- Terminez chaque déploiement par `php bin/console veille:restart`, avec le même utilisateur. Veille redémarre alors à
  la version du paquet, ou la commande dit pourquoi elle ne le peut pas.
- Le programme et ses données sont dans `var/share/prod/veille`, que Git ignore et que `cache:clear` garde. Si chaque
  déploiement crée un nouveau dossier, partagez `var/share` entre les déploiements.
- En ligne de commande, PHP a besoin des extensions `pcntl` et `posix`. PHP-FPM s'en passe.

## Vérifier la liaison

Quand il ne peut pas joindre Veille, le paquet n'écrit aucun journal et ne lève aucune exception. Pour savoir pourquoi,
lancez cette commande avec l'utilisateur de PHP-FPM :

```bash
sudo -u www-data php bin/console veille:check
```

Dans un conteneur : `docker compose exec --user www-data app php bin/console veille:check`, avec le service et
l'utilisateur de votre application.

Dans Kubernetes, ou avec un [relais](network.md#une-application-sur-une-autre-machine), la commande ne vérifie que la
liaison avec le relais. Le journal du relais dit s'il joint Veille.

## Réglages

Placez-les dans l'environnement de l'application, ou dans son fichier `.env.local`. Les [réglages communs à tous les
paquets](configuration.md#paquets) s'appliquent. Un `VEILLE_SOCKET` vide désactive le paquet, et `VEILLE_RELEASE` vaut
par défaut le commit vu par le dernier `composer install` : donnez-lui une valeur vide pour n'en afficher aucun.

- Symfony ne donne pas de nom à une application : quand [plusieurs applications](installation.md#plusieurs-applications)
  partagent Veille, donnez un `VEILLE_APP_NAME` à chacune.
- `VEILLE_PASSWORD` et les autres réglages de [Veille](configuration.md#veille) peuvent aussi être dans les secrets de
  Symfony. Ceux du paquet ne le peuvent pas.
- `VEILLE_FPM_PERSISTENT` et `VEILLE_BINARY` marchent [comme dans Laravel](laravel.md#réglages).

## Messages et tâches planifiées

Veille montre comme des jobs les messages que traite un worker de Messenger, avec le nom de leur classe, et leur
transport comme file. Un message appartient à la trace de la requête qui l'a envoyé. Son temps d'attente n'est connu que
pour le premier essai. Un message traité aussitôt, sans transport ou avec `sync://`, n'est pas un job : ce qu'il fait
compte dans la requête.

Les messages de Scheduler sont des tâches planifiées. Si un planning en envoie un à un autre transport, le worker de ce
transport a ensuite un job. Quand le worker du planificateur redémarre, Veille signale une [tâche non lancée](alerts.md)
si elle a une expression cron sans délai aléatoire (*jitter*) : Veille ne peut pas savoir quand finit une période ou un
tel délai.

Si plusieurs tâches ont le même nom mais pas le même horaire, chacune prend aussi le sien, par exemple
`App\Message\SendReport (0 2 * * *)`. Deux messages de la même classe qui ont la même expression cron, même dans deux
fuseaux horaires, comptent comme une seule tâche : donnez à chacun sa classe.

- Si un planning est `stateful`, comme l'est `default` dans les nouvelles applications, ces signalements attendent la
  première tâche que le worker exécute. Les tâches manquées de ce planning n'en ont pas : Symfony les exécute lui-même
  quand le worker redémarre.
- Une tâche qui occupe le worker plus de cinq minutes retarde les autres, et Veille dit alors que le planificateur est
  arrêté. Envoyez les longues tâches à un transport qui a son propre worker, avec `RedispatchMessage`.
- Si plusieurs workers se partagent les plannings, Veille voit seulement qu'ils sont tous arrêtés, pas que l'un d'eux
  l'est. Préférez un seul worker pour tous les plannings : `messenger:consume scheduler_default scheduler_reports`.

## Ce que Veille reçoit du journal

Veille reçoit les lignes que l'application écrit avec Monolog, quel que soit le niveau de ses *handlers*. Celles de
Symfony et de Doctrine ne comptent qu'à partir d'un avertissement. Les annonces d'obsolescence (*deprecations*) ne
comptent jamais, ni les exceptions que Symfony transforme en réponse 4xx. Le reste est le même [que
partout](configuration.md#le-journal-avant-une-erreur).

## Ce qui n'est pas enregistré

En plus de [ce qu'aucun paquet n'enregistre](limits.md#ce-quaucun-paquet-nenregistre) :

- Une commande qui ne se termine jamais, comme `messenger:consume`, sauf si une erreur l'arrête. Une commande qui attend
  vos saisies, et une commande de déploiement qui réussit, comme `cache:clear` ou `doctrine:migrations:migrate`.
- Un message ou une commande que le système a tués.
- Ce que fait un message quand `messenger:consume` a l'option `--concurrency`, de Symfony 8.2 : un autre processus fait
  le travail. Veille ne voit alors ni ses requêtes SQL ni sa vraie durée.
- L'attente et la trace d'un message que son transport envoie en XML ou, avant Symfony 8.2, à une file Amazon SQS FIFO.
- Les requêtes SQL d'une connexion qui ne vient pas de DoctrineBundle, et ce qui utilise PDO directement.
- Les appels sortants d'un autre client que les services de Symfony, comme `HttpClient::create()` ou Guzzle.
- L'utilisateur quand `APP_SECRET` est vide, ou quand rien dans la requête n'a demandé qui il est.
- Ce qui arrive avant le démarrage du paquet, comme une erreur dans la configuration.
- Les visites auxquelles le cache de Symfony (`HttpCache`) répond seul.

Une commande qui appelle `exit()` compte comme un échec. Sous macOS, PHP a besoin de l'extension `sockets`, sinon un
événement de plus de 8 Kio est perdu. Homebrew l'inclut.
