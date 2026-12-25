<!-- Translated from docs/laravel.md, git blob 6505983015e54db5d61bf3e4085cf31bfe73e233 -->

# Laravel for PHP

Le paquet demande Laravel 13.17 et PHP 8.4, ou plus récents.

## Installer

Sur un serveur, lisez d'abord [Sur un serveur](#sur-un-serveur) : l'utilisateur qui lance ces commandes compte.

Dans l'application (sans la seconde commande si Veille tourne dans [Docker](docker.md) ou
[Kubernetes](kubernetes.md)) :

```bash
composer require fouteox/veille
php artisan veille
```

La seconde commande télécharge Veille, la démarre et affiche l'adresse du tableau de bord. Ouvrez une page de votre
application : sa route apparaît en quelques secondes. `php artisan veille:url` affiche à nouveau l'adresse.

`php artisan dev` démarre désormais Veille aussi, de même que `composer dev` s'il lance cette commande. Pour l'en
exclure, appelez `\Illuminate\Foundation\DevCommands::except('veille')` dans la méthode `boot()` d'un fournisseur de
services.

Si vous passez de `php artisan veille` à Docker, arrêtez Veille et supprimez `storage/veille`, avec les données qu'il
contient. Sinon, le paquet continue d'envoyer à cet endroit.

## Sur un serveur

Lancez `php artisan veille` avec l'outil qui fait déjà tourner vos workers, comme Supervisor, systemd ou un processus
d'arrière-plan dans Forge ou un daemon dans Ploi. Par exemple, avec systemd :

```ini
# /etc/systemd/system/veille.service, puis : systemctl enable --now veille
[Unit]
StartLimitIntervalSec=0

[Service]
User=www-data
WorkingDirectory=/var/www/application
ExecStart=/usr/bin/php artisan veille
Restart=always
RestartSec=1

[Install]
WantedBy=multi-user.target
```

- Le tableau de bord n'écoute que sur le serveur. [Ouvrez-le depuis votre ordinateur ou votre
  téléphone](network.md#ouvrir-le-tableau-de-bord-depuis-un-autre-ordinateur), avec ou sans nom de domaine.
- Lancez toutes les commandes de Veille avec l'utilisateur de ce service, même la première fois :
  `sudo -u www-data php artisan veille`. Si un autre utilisateur l'a démarrée d'abord, arrêtez-la puis lancez
  `sudo chown -R www-data storage/veille`.
- Après l'installation, lancez `php artisan reload` et rechargez PHP-FPM, par exemple avec
  `sudo systemctl reload php8.4-fpm`, pour que les processus en cours chargent le paquet.
- Terminez chaque déploiement par `php artisan reload`, avec le même utilisateur. Veille redémarre alors à la version du
  paquet. La commande affiche « DONE » même si Veille n'a pas redémarré : `php artisan veille:restart` donne alors la
  raison, ou dit que Veille ne tourne pas. Dans ce cas, lisez le journal du service, par exemple avec
  `journalctl -u veille`.
- Le programme et ses données sont dans `storage/veille`, que Git ignore. Si chaque déploiement crée un nouveau dossier,
  partagez `storage` entre les déploiements. Deployer le fait de lui-même. Dans Forge, vérifiez que `storage` est dans
  les chemins partagés.
- En ligne de commande, PHP a besoin des extensions `pcntl` et `posix`. PHP-FPM s'en passe.
- Plusieurs applications d'une même machine peuvent [partager une installation de
  Veille](installation.md#plusieurs-applications). Sinon, chacune lance la sienne, sur les ports 8345, 8346 et ainsi de
  suite. `VEILLE_LISTEN` fixe une autre adresse.

## Vérifier la liaison

Quand il ne peut pas joindre Veille, le paquet n'écrit aucun journal et ne lève aucune exception. Pour savoir pourquoi,
lancez cette commande avec l'utilisateur de PHP-FPM :

```bash
sudo -u www-data php artisan veille:check
```

Dans un conteneur : `docker compose exec --user www-data app php artisan veille:check`, avec le service et l'utilisateur
de votre application.

Dans Kubernetes, ou avec un [relais](network.md#une-application-sur-une-autre-machine), la commande ne vérifie que la
liaison avec le relais. Le journal du relais dit s'il joint Veille.

## Réglages

Placez-les dans le fichier `.env` de l'application, ou publiez `config/veille.php` avec
`php artisan vendor:publish --tag=veille-config`. Les [réglages communs à tous les paquets](configuration.md#paquets)
s'appliquent. Un `VEILLE_SOCKET` vide désactive le paquet, et `VEILLE_RELEASE` vaut par défaut le commit vu par le
dernier `composer install` : donnez-lui une valeur vide pour n'en afficher aucun. Laravel for PHP a trois réglages de
plus :

| Réglage | Par défaut | Effet |
|---|---|---|
| `VEILLE_FPM_PERSISTENT` | `false` | Garde la connexion à Veille ouverte entre deux requêtes de PHP-FPM. Chaque processus en tient alors une |
| `VEILLE_LOGS` | `false` | `true` envoie toutes les lignes du journal. Voir [Tout le journal](#tout-le-journal) |
| `VEILLE_BINARY` | téléchargé | Chemin d'un programme que vous avez compilé, pour `php artisan veille` |

## Tout le journal

Avec `VEILLE_LOGS=true`, Veille garde toutes les lignes que votre application écrit dans son journal. L'écran Journal les
recherche, et chaque ligne mène à sa trace, qui montre les lignes de la même requête, du même job ou de la même commande.
Mettez à jour Veille et ses relais avant d'activer ce réglage : une version plus ancienne refuse ces lignes.

- Seul ce que garde votre journal est envoyé, avec son contexte : `LOG_LEVEL` s'applique. Les données de la façade
  `Context` ne sont pas envoyées.
- Les nombres jusqu'à huit chiffres restent visibles : ils mènent à une commande ou à un utilisateur. Le reste est
  [masqué](configuration.md#le-masquage-des-messages) comme le message d'une erreur. Dans le contexte, tout autre texte
  devient `?`, mais les noms de ses clés restent.
- Un téléphone, une carte ou un code à usage unique est reconnu au mot qui le précède, comme dans `phone: 91234567` ou
  `['otp' => 482913]`. `Code 482913 envoyé` reste visible, comme un nom sans guillemets ou un mot de passe écrit dans
  une phrase : placez ces valeurs dans le contexte.
- Les lignes partent après la réponse. Une requête ou un job qui dure les envoie environ toutes les secondes, quand il en
  écrit une nouvelle. S'il est tué, celles qu'il a écrites depuis le dernier envoi sont perdues.
- Un million de lignes prend de 10 à 40 Mo selon leur longueur. Elles sont supprimées avec leur jour, après
  `VEILLE_RETENTION_DAYS`.
- Avec `VEILLE_MASK_MESSAGES=true`, aucune ligne n'est envoyée.

## Les paquets qui utilisent Guzzle

Les appels du client `Http` de Laravel sont enregistrés automatiquement. Pour enregistrer aussi ceux que des paquets
envoient directement avec Guzzle, ajoutez cette ligne à `boot()` dans `app/Providers/AppServiceProvider.php` :

```php
\GuzzleHttp\Utils::setDefaultHandlerFactory(\Veille\GuzzleHandler::create(...));
```

Il faut Guzzle 8.5 ou plus récent. Les appels des paquets qui choisissent leur propre gestionnaire Guzzle, ou qui
passent directement par cURL, ne sont pas enregistrés.

## Ce qui n'est pas enregistré

En plus de [ce qu'aucun paquet n'enregistre](limits.md#ce-quaucun-paquet-nenregistre) :

- Une commande qui ne se termine jamais, comme `queue:work` ou `mcp:start`, une commande qui attend vos saisies, comme
  `tinker`, et une commande de déploiement qui réussit, comme `migrate`.
- Un essai de job ou une commande que le système a tués.
- Avec Octane sur Swoole, une requête arrêtée par `max_execution_time`, et ce que lance `Octane::concurrently()`, sauf
  ses erreurs.
- L'attente d'un job après son premier essai, ou s'il fait partie d'un lot ou a été envoyé pendant une transaction.
- L'utilisateur d'un guard autre que celui par défaut, sur une route sans middleware `auth:<guard>`.
- Ce que signale un worker entre deux jobs, et les visites qui reçoivent la page de `php artisan down`.
- Une exception qui a sa propre méthode `report()`, ou dont le signalement passe par `->stop()`, sauf si elle fait
  échouer une requête, un job ou une tâche planifiée.
- Une requête SQL en échec dont l'application ne signale pas l'erreur, la durée d'une requête SQL qui échoue, et ce qui
  passe directement par PDO.
- Ce qui arrive avant le démarrage du paquet : une erreur dans la configuration ou dans la méthode `register()` d'un
  fournisseur de services, et une commande quand l'application ne peut pas démarrer.
- La ligne d'une erreur dans une vue Blade. Le problème ne nomme que la vue.
- La page de Laravel Folio visitée : toutes partagent une seule route.

Les fonctions passées à `Concurrency::run()` apparaissent comme des commandes dans la trace, mais pas dans la liste des
commandes, et leurs erreurs apparaissent deux fois. Une commande qui appelle `exit()` compte comme un échec. Sous macOS,
PHP a besoin de l'extension `sockets`, sinon un événement de plus de 8 Kio est perdu. Homebrew et Herd l'incluent.
