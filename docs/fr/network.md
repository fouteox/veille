<!-- Translated from docs/network.md, git blob 4959164448dd5eda0d6f4a42719862265b6ee9b1 -->

# Accès à distance et relais

## Ouvrir le tableau de bord depuis un autre ordinateur

Par défaut, le tableau de bord n'écoute que sur sa propre machine. Un tunnel SSH est le moyen le plus rapide d'y accéder :

```bash
ssh -N -L 8345:localhost:8345 user@server
```

La commande n'affiche rien. Laissez-la tourner, et ouvrez l'adresse que Veille a affichée sur le serveur. Si votre
ordinateur utilise déjà le port 8345, écrivez `-L 8346:localhost:8345` et ouvrez le port 8346.

Pour un nom de domaine, placez un proxy inverse en HTTPS devant le tableau de bord. Avec Caddy :

```
veille.example.com {
    reverse_proxy 127.0.0.1:8345
}
```

Avec nginx, dans le bloc `server` de votre domaine :

```nginx
location / {
    proxy_pass http://127.0.0.1:8345;
    proxy_set_header Host $http_host; # Sinon, Veille peut refuser des actions comme « Résoudre ».
    proxy_buffering off; # Pour l'écran « Activité en direct ».
}
```

Le navigateur demande un utilisateur, `veille`, et un mot de passe. Les deux sont dans l'adresse que Veille affiche :
`http://veille:<mot de passe>@localhost:8345/`. Pour choisir le mot de passe, réglez
[`VEILLE_PASSWORD`](configuration.md#veille).

N'exposez jamais le port 8345 à Internet sans proxy : le mot de passe et le jeton des [assistants de code](assistants.md)
circuleraient en clair.

## Une application sur une autre machine

Lancez un relais sur la machine de l'application. C'est le même programme avec d'autres réglages : il reçoit les
événements par la socket locale et les envoie à Veille en HTTPS. Si Veille ne répond pas, le relais les garde cinq
minutes, dans la limite de 32 Mio.

Ouvrez d'abord le port des relais sur l'adresse IP privée de la machine où tourne Veille, ici `10.0.0.5`. Ce port ne
donne pas accès au tableau de bord.

- Avec Docker, publiez-le : `--publish 10.0.0.5:8443:8443`, ou `ports: ["10.0.0.5:8443:8443"]` avec Compose.
- Avec `php artisan veille`, ajoutez `VEILLE_RELAY_LISTEN=10.0.0.5:8443` au fichier `.env`. Avec le programme seul,
  ajoutez-le à son environnement.

Affichez ensuite les réglages du relais, en ajoutant le port si ce n'est pas 8443 :

```bash
docker exec veille veille relay-env 10.0.0.5 > relay.env   # ou : php artisan veille:relay-env 10.0.0.5
```

Ils contiennent une clé qui permet d'envoyer des événements, pas de les lire. Sur l'autre machine, démarrez le relais
avec ce fichier :

```bash
docker run --detach --name veille --restart unless-stopped --env-file relay.env \
  --volume /run/veille:/run/veille ghcr.io/fouteox/veille
```

`docker logs veille` montre les envois qui échouent, et pourquoi. Un seul relais sert [toutes les
applications](installation.md#plusieurs-applications) de sa machine.

Sans Docker, donnez ces réglages au [programme seul](installation.md#le-programme-seul) ou, pour une application Laravel
for PHP, copiez-les dans son fichier `.env` et lancez `php artisan veille`. Faites de même sur une plateforme qui efface
son disque, comme Laravel Cloud, avec Veille sur un serveur que la plateforme peut joindre.
