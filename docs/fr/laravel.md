<!-- Translated from docs/laravel.md, git blob 72c8b4d2c073dafd0136c6d5a55fd06c5c269dc1 -->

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
d'arrière-plan dans Forge ou Ploi. Par exemple, avec systemd :

```ini
# /etc/systemd/system/veille.service, puis : systemctl enable --now veille
[Service]
User=www-data
WorkingDirectory=/var/www/application
ExecStart=/usr/bin/php artisan veille
Restart=always

[Install]
WantedBy=multi-user.target
```

- Le tableau de bord n'écoute que sur le serveur. Depuis votre ordinateur, ouvrez-le [par un tunnel SSH ou un nom de
  domaine](network.md#ouvrir-le-tableau-de-bord-depuis-un-autre-ordinateur).
- Lancez toutes les commandes de Veille avec l'utilisateur de ce service, même la première fois :
  `sudo -u www-data php artisan veille`. Si un autre utilisateur l'a démarrée d'abord, arrêtez-la puis lancez
  `sudo chown -R www-data storage/veille`.
- Après l'installation, lancez `php artisan reload` et rechargez PHP-FPM, par exemple avec
  `sudo systemctl reload php8.4-fpm`, pour que les processus en cours chargent le paquet.
- Terminez chaque déploiement par `php artisan reload`, avec le même utilisateur. Veille redémarre alors à la version du
  paquet. La commande affiche « DONE » même si Veille n'a pas redémarré : `php artisan veille:restart` donne alors la
  raison.
- Le programme et ses données sont dans `storage/veille`, que Git ignore. Si chaque déploiement crée un nouveau dossier,
  partagez `storage` entre les déploiements, comme le font Forge et Deployer.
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

Si le fichier `.env` configure un [relais](network.md#une-application-sur-une-autre-machine), la commande ne vérifie que
la liaison avec le relais. Le journal du relais dit s'il joint Veille.

## Réglages

Placez-les dans le fichier `.env` de l'application, ou publiez `config/veille.php` avec
`php artisan vendor:publish --tag=veille-config`. Les [réglages communs à tous les paquets](configuration.md#paquets)
s'appliquent. Un `VEILLE_SOCKET` vide désactive le paquet, et `VEILLE_RELEASE` vaut par défaut le commit vu par le
dernier `composer install` : laissez-le vide pour n'en afficher aucun. Laravel for PHP a deux réglages de plus :

| Réglage | Par défaut | Effet |
|---|---|---|
| `VEILLE_FPM_PERSISTENT` | `false` | Garde la connexion à Veille ouverte entre deux requêtes de PHP-FPM. Chaque processus en tient alors une |
| `VEILLE_BINARY` | téléchargé | Chemin d'un programme que vous avez compilé, pour `php artisan veille` |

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

- Une commande qui ne se termine jamais, comme `queue:work`, une commande qui attend vos saisies, comme `tinker`, et une
  commande de déploiement qui réussit, comme `migrate`.
- Un essai de job ou une commande que le système a tués.
- Avec Octane sur Swoole, une requête arrêtée par `max_execution_time` ou à court de mémoire, et ce que lance
  `Octane::concurrently()`, sauf ses erreurs.
- L'attente d'un job qui fait partie d'un lot, ou envoyé pendant une transaction.
- L'utilisateur d'un guard autre que celui par défaut, sur une route sans middleware `auth:<guard>`.
- Ce que signale un worker entre deux jobs, et les visites qui reçoivent la page de `php artisan down`.
- Une exception qui a sa propre méthode `report()`, ou dont le signalement passe par `->stop()`, sauf si elle fait
  échouer une requête ou un job.
- La ligne d'une erreur dans une vue Blade. Le problème ne nomme que la vue.

Les fonctions passées à `Concurrency::run()` apparaissent comme des commandes à part, et leurs erreurs apparaissent deux
fois. Une commande qui appelle `exit()` compte comme un échec. Sous macOS, PHP a besoin de l'extension `sockets`, sinon
un événement de plus de 8 Kio est perdu. Homebrew et Herd l'incluent.
