<!-- Translated from docs/network.md, git blob 2e35323da9e48bc47090b587ad929e2f14e0ab31 -->

# Accès à distance et relais

## Ouvrir le tableau de bord depuis un autre ordinateur

Par défaut, le tableau de bord n'écoute que sur sa propre machine. Il y a trois façons de l'ouvrir depuis un autre
appareil, et les deux premières se passent de nom de domaine :

| Depuis | Avec | Il vous faut |
|---|---|---|
| Votre ordinateur, quand vous voulez regarder | [Un tunnel SSH](#depuis-votre-ordinateur-avec-ssh) | Votre accès SSH |
| Votre téléphone et vos ordinateurs, à tout moment | [Tailscale](#depuis-votre-téléphone-avec-tailscale) | Un compte, et son application sur chaque appareil |
| N'importe quel navigateur | [Un nom de domaine](#avec-un-nom-de-domaine) | Un domaine et un proxy inverse |

Le navigateur demande un utilisateur, `veille`, et un mot de passe. Les deux sont dans l'adresse du tableau de bord,
`http://veille:<mot de passe>@127.0.0.1:8345/`, que le serveur affiche avec l'une de ces commandes :

- avec Docker, `docker exec veille veille url` ;
- avec `php artisan veille`, `php artisan veille:url`, avec l'utilisateur qui la lance ;
- avec [le programme seul](installation.md#le-programme-seul), `sudo veille url`.

Le mot de passe aléatoire est long. Si vous devez le taper sur un téléphone, choisissez le vôtre avec
[`VEILLE_PASSWORD`](configuration.md#veille). Si votre Veille utilise un autre port, comme 8346, mettez-le partout à la
place de 8345 dans ce qui suit.

### Depuis votre ordinateur, avec SSH

```bash
ssh -N -L 8345:127.0.0.1:8345 user@server
```

La commande n'affiche rien. Laissez-la tourner, et ouvrez l'adresse du tableau de bord sur votre ordinateur. Ctrl+C
ferme le tunnel. Si votre ordinateur utilise déjà le port 8345, écrivez `-L 8346:127.0.0.1:8345` et ouvrez le port 8346.

Pour l'ouvrir souvent, ajoutez ceci à `~/.ssh/config` sur votre ordinateur :

```
Host veille
    HostName server.example.com
    User user
    LocalForward 8345 127.0.0.1:8345
```

La commande devient alors `ssh -N veille`.

### Depuis votre téléphone, avec Tailscale

[Tailscale](https://tailscale.com) réunit vos appareils dans un réseau privé. Le serveur reçoit une adresse HTTPS que
seuls les appareils de ce réseau peuvent ouvrir. C'est [gratuit pour un usage non
commercial](https://tailscale.com/pricing), jusqu'à six utilisateurs. Une entreprise doit payer un abonnement.

Lancez ces commandes sur le serveur, même si Veille tourne dans Docker.

1. Si le serveur n'utilise pas encore Tailscale, installez-le. La seconde commande affiche un lien : ouvrez-le pour vous
   connecter et ajouter le serveur.

   ```bash
   curl -fsSL https://tailscale.com/install.sh | sh
   sudo tailscale up --accept-dns=false # Garde les réglages DNS du serveur.
   ```

2. Le nom du serveur sera public, dans le [registre des
   certificats](https://tailscale.com/docs/how-to/set-up-https-certificates). S'il en dit trop, changez-le maintenant
   dans [la liste de vos machines](https://console.tailscale.com/admin/machines).
3. Ouvrez le tableau de bord à vos appareils avec la commande ci-dessous. La première fois, elle affiche un lien :
   ouvrez-le, **décochez « Tailscale Funnel »**, qui peut ouvrir un serveur à tout Internet, et activez le HTTPS. Elle
   affiche alors l'adresse du tableau de bord, comme `https://server.tail1234.ts.net:8345`.

   ```bash
   sudo tailscale serve --bg --https=8345 8345
   ```

4. Installez [Tailscale](https://tailscale.com/download) sur votre téléphone ou votre ordinateur, connectez-vous avec le
   même compte, et ouvrez cette adresse. La première fois, elle peut mettre une minute à répondre.

Avant de la laisser en place :

- Gardez `--https=8345`. Sinon, Tailscale prend le port 443, et le serveur web de votre application peut échouer à son
  prochain redémarrage.
- Par défaut, les appareils du réseau peuvent joindre tous les ports les uns des autres, même ceux que le pare-feu du
  serveur bloque. Si d'autres personnes utilisent ce réseau, limitez cela dans ses [règles
  d'accès](https://tailscale.com/docs/features/access-control/acls).
- Le serveur doit se reconnecter au bout de 180 jours. Pour l'éviter, choisissez « Disable key expiry » dans le menu du
  serveur, dans la liste de vos machines.

Pour fermer cette adresse, lancez `sudo tailscale serve --https=8345 off`. Pour sortir le serveur du réseau, lancez
`sudo tailscale logout`.

### Avec un nom de domaine

Placez un proxy inverse en HTTPS devant le tableau de bord. Avec Caddy :

```
veille.example.com {
    reverse_proxy 127.0.0.1:8345
}
```

Avec nginx, dans le bloc `server` d'un domaine réservé à Veille :

```nginx
location / {
    proxy_pass http://127.0.0.1:8345;
    proxy_set_header Host $http_host; # Sinon, Veille peut refuser des actions comme « Résoudre ».
    proxy_buffering off; # Pour l'écran « Activité en direct ».
}
```

N'exposez jamais le port 8345 à Internet sans proxy : le mot de passe et le jeton des [assistants de code](assistants.md)
circuleraient en clair.

Avec Tailscale ou un nom de domaine, réglez `VEILLE_PUBLIC_URL` sur la nouvelle adresse : les liens des
[alertes](alerts.md) y mènent alors.

## Une application sur une autre machine

Lancez un relais sur la machine de l'application. C'est le même programme avec d'autres réglages : il reçoit les
événements par la socket locale et les envoie à Veille en HTTPS. Si Veille ne répond pas, le relais les garde cinq
minutes, dans la limite de 32 Mio.

Ouvrez d'abord le port des relais sur l'adresse IP privée de la machine où tourne Veille, ici `10.0.0.5`. Ce port ne
donne pas accès au tableau de bord.

- Avec Docker, publiez-le : `--publish 10.0.0.5:8443:8443`, ou `ports: ["10.0.0.5:8443:8443"]` avec Compose.
- Avec `php artisan veille`, ajoutez `VEILLE_RELAY_LISTEN=10.0.0.5:8443` au fichier `.env`. Avec le programme seul,
  ajoutez-le à son environnement.
- Avec Kubernetes, créez un service pour ce seul port. `service.type` ouvrirait aussi le tableau de bord, sans HTTPS.
  `kubectl get service --namespace veille veille-relays` donne ensuite son adresse. Chez un hébergeur cloud, elle est
  souvent publique : n'y laissez entrer que vos autres machines.

  ```bash
  kubectl expose deployment veille --namespace veille --name veille-relays --type LoadBalancer \
    --port 8443 --target-port relay
  ```

Affichez ensuite les réglages du relais, en ajoutant le port si ce n'est pas 8443 :

```bash
# Avec Docker. Sinon, remplacez « docker exec veille veille relay-env » par « php artisan veille:relay-env »,
# ou par « kubectl exec --namespace veille deploy/veille -- veille relay-env ».
(umask 077 && docker exec veille veille relay-env 10.0.0.5 > relay.env)
```

Ils contiennent une clé qui permet d'envoyer des événements, pas de les lire : seul votre compte peut donc lire ce
fichier. Sur l'autre machine, démarrez le relais avec lui :

```bash
docker run --detach --name veille --restart unless-stopped --env-file relay.env \
  --volume /run/veille:/run/veille ghcr.io/fouteox/veille
```

`docker logs veille` montre les envois qui échouent, et pourquoi. Pour remplacer la clé, donnez à Veille une nouvelle
[`VEILLE_KEY`](configuration.md#veille), redémarrez-la, affichez à nouveau les réglages et démarrez chaque relais avec
eux. Un seul relais sert [toutes les applications](installation.md#plusieurs-applications) de sa machine.

Sans Docker, donnez ces réglages au [programme seul](installation.md#le-programme-seul) ou, pour une application en PHP,
copiez-les dans son fichier `.env` et lancez `php artisan veille`, ou `php bin/console veille` dans Symfony. Faites de
même sur une plateforme qui efface son disque, comme Laravel Cloud, avec Veille sur un serveur que la plateforme peut
joindre.
