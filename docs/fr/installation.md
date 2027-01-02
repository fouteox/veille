<!-- Translated from docs/installation.md, git blob 481f34ef06344105341f95084e9d2057fccafe0e -->

# Installation

Veille se compose de deux parties :

- **un paquet**, à ajouter à votre application. Il enregistre les requêtes, les jobs, les commandes, les tâches
  planifiées, les requêtes SQL, les appels sortants et les erreurs ;
- **Veille elle-même**, un programme qui les reçoit, les stocke et affiche le tableau de bord.

Le paquet envoie des **événements** à Veille par une **socket**, un fichier que les deux peuvent ouvrir. Les événements
d'une requête et des jobs qu'elle lance forment une **trace**. Les erreurs, les routes lentes, les requêtes SQL répétées
en boucle (N+1) et les tâches planifiées non lancées sont regroupées en **problèmes**.

Commencez par le paquet de votre framework :

| Framework | Prérequis |
|---|---|
| [Laravel for PHP](laravel.md) | Laravel 13.17 et PHP 8.4, ou plus récents |
| [Laravel for Go](laravel-go.md) | Laravel for Go 0.5 ou plus récent |
| [Laravel for Rust](laravel-rust.md) | Laravel for Rust 0.5, 0.6 ou 0.7 |
| [Symfony](symfony.md) | Symfony 7.4 LTS et PHP 8.4, ou plus récents |

Choisissez ensuite où tourne Veille, sous Linux (x86-64 ou ARM64) ou sur un Mac à puce Apple :

| Où | Quand |
|---|---|
| Dans une application PHP, avec [Laravel](laravel.md#installer) ou [Symfony](symfony.md#installer) | Vous utilisez PHP et ne voulez pas de conteneur |
| [Dans Docker](docker.md) | Vous utilisez déjà Docker, Compose, Sail, Coolify ou Dokploy |
| [Dans Kubernetes](kubernetes.md) | Vous utilisez k3s ou tout autre cluster |
| [Le programme seul](#le-programme-seul) | Vous utilisez Go ou Rust et ne voulez pas de conteneur |

Ailleurs, par exemple sous Windows ou sur un Mac Intel, lancez l'application et Veille toutes les deux [dans
Docker](docker.md).

Une installation peut surveiller [plusieurs applications](#plusieurs-applications). Si elles tournent sur plusieurs
machines, installez Veille sur l'une d'elles, et sur chacune des autres [un
relais](network.md#une-application-sur-une-autre-machine), qui lui envoie leurs événements.

Le tableau de bord a un seul utilisateur, `veille`. Son mot de passe est aléatoire, et Veille affiche les deux dans
l'adresse du tableau de bord.

Tous les réglages sont facultatifs. Vous pouvez changer le mot de passe, la durée de conservation, l'échantillonnage et
le masquage dans la [Configuration](configuration.md), et activer les [Alertes](alerts.md).

## Plusieurs applications

Ajoutez le paquet à chaque application et reliez-les toutes à la même installation de Veille. Il n'y a rien à déclarer :
une application apparaît à l'arrivée de ses premiers événements, et le tableau de bord affiche alors un menu pour passer
de l'une à l'autre. Chacune a ses propres problèmes, requêtes et alertes, quel que soit son framework.

- Avec [Docker](docker.md#plusieurs-applications) ou [Kubernetes](kubernetes.md#plusieurs-applications), montez le
  dossier de la socket dans chaque application.
- Avec `php artisan veille` ou [le programme seul](#le-programme-seul), donnez aux autres le chemin complet de sa
  socket, par exemple `VEILLE_SOCKET=/var/www/shop/storage/veille/events.sock`. Dans Symfony, la socket est dans [un
  autre dossier](symfony.md#installer). Les commandes comme `php artisan veille:url` ne fonctionnent que dans
  l'application qui fait tourner Veille.

Veille les distingue par leur `APP_NAME`, ou par `VEILLE_APP_NAME`, dont Symfony a besoin. Deux applications du même nom
n'en font qu'une à l'écran, même sur deux machines : pour les séparer, ou pour séparer la production de la
préproduction, réglez `VEILLE_APP_NAME` dans l'une d'elles. Une application qui change de nom repart sans son
historique, sauf si `VEILLE_APP_NAME` garde l'ancien.

Quiconque a le mot de passe voit toutes les applications, tout comme un [assistant de code](assistants.md) qui a un
jeton. Pour les séparer complètement, installez Veille une fois pour chacune.

Si des conteneurs qui tournent en root partagent le dossier de la socket, montez-le en lecture seule dans chaque
application, avec `:ro` dans Docker ou `readOnly: true` dans Kubernetes. Sinon, l'un d'eux pourrait recevoir les
événements des autres. Les événements perdus pendant l'arrêt de Veille ne sont alors plus comptés.

## Le programme seul

Téléchargez le programme de la [dernière version](https://github.com/fouteox/veille/releases/latest), ici pour un Mac.
Sous Linux, prenez `veille-linux-x86_64` ou `veille-linux-arm64`. Pour l'essayer, lancez ces commandes avec votre propre
compte, pas en root :

```bash
curl -Lo veille https://github.com/fouteox/veille/releases/latest/download/veille-macos-arm64
chmod +x veille
export VEILLE_DATA="$HOME/.veille/data" VEILLE_SOCKET="$HOME/.veille/events.sock"
./veille
```

Il affiche l'adresse du tableau de bord. Dans un autre terminal, `./veille url` l'affiche à nouveau, avec les deux mêmes
variables. Donnez le même `VEILLE_SOCKET` à l'application, dans son environnement, sous forme de chemin complet.

Vous pouvez [vérifier qui l'a construit](../../SECURITY.md#check-what-you-install). Sur un serveur Linux, copiez le
programme avec `sudo install veille /usr/local/bin/` et laissez systemd le démarrer en root :

```ini
# /etc/systemd/system/veille.service, puis : systemctl enable --now veille
[Unit]
Wants=network-online.target
After=network-online.target
StartLimitIntervalSec=0

[Service]
ExecStart=/usr/local/bin/veille
EnvironmentFile=-/etc/veille.env
Restart=always
RestartSec=1

[Install]
WantedBy=multi-user.target
```

Il ouvre `/run/veille` et `/var/lib/veille`, puis passe sous un utilisateur sans privilèges. Ni Veille ni l'application
n'ont besoin de réglage. `sudo veille url` affiche l'adresse du tableau de bord.

Pour changer un [réglage](configuration.md#veille), créez un fichier que seul root peut lire, puis écrivez-y le réglage,
avec sa valeur entre guillemets simples :

```bash
sudo touch /etc/veille.env && sudo chmod 600 /etc/veille.env
```

Redémarrez le service. Donnez ce même fichier aux commandes de Veille, qui ne connaissent pas les réglages du service.
Sans lui, `veille url` peut afficher un mot de passe que le tableau de bord refuse :

```bash
sudo sh -c 'set -a; . /etc/veille.env; veille url'
```
