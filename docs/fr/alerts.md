<!-- Translated from docs/alerts.md, git blob da58799e45faa8de0c9587c251743cc7c65eb65a -->

# Alertes

Veille envoie ses alertes à un webhook, à une adresse e-mail ou aux deux, donnés dans [ses
réglages](configuration.md#veille). Il n'y a aucun seuil à régler.

```bash
# Slack, Mattermost ou Rocket.Chat. Pour Discord, ajoutez "/slack" à la fin de l'URL.
VEILLE_ALERT_WEBHOOK=https://hooks.slack.com/services/...
# L'e-mail demande les deux réglages. Le compte SMTP qui envoie les e-mails de votre application convient aussi.
VEILLE_ALERT_EMAIL=you@example.com
VEILLE_ALERT_SMTP=smtps://user:password@smtp.example.com:465
# L'adresse où vous ouvrez le tableau de bord, pour un lien vers le problème dans chaque alerte.
VEILLE_PUBLIC_URL=https://veille.example.com
```

Tout autre service qui accepte `{"text": "..."}` peut servir de webhook. Son certificat doit venir d'une autorité
publique, comme celui du serveur d'e-mail. Veille ne passe pas par un proxy pour les joindre.

Avec le port 587, écrivez `smtp://`. Encodez les caractères spéciaux de l'utilisateur et du mot de passe : `%40` pour
`@`, `%23` pour `#`, `%2F` pour `/`, `%3A` pour `:`, `%3F` pour `?`, `%25` pour `%`. Dans un fichier Compose, écrivez
aussi `$$` pour `$`. L'expéditeur est `VEILLE_ALERT_FROM`, à défaut l'utilisateur SMTP s'il s'agit d'une adresse e-mail,
à défaut le destinataire.

[Redémarrez Veille](configuration.md#appliquer-un-changement), puis envoyez un message d'essai avec l'une de ces
commandes. S'il ne peut pas partir, la commande affiche la raison :

- avec Docker, `docker exec veille veille test-alerts` ;
- avec `php artisan veille`, `php artisan veille:test-alerts` ;
- avec le programme seul, `veille test-alerts`, avec les mêmes réglages ;
- dans Kubernetes, `kubectl exec --namespace veille deploy/veille -- veille test-alerts`.

| Alerte | Quand elle part | Quand elle prend fin |
|---|---|---|
| Nouveau problème, ou problème résolu qui réapparaît | Une erreur signalée ou journalisée par l'application, un échec de job, de commande ou de tâche planifiée, une réponse 5xx, ou une tâche planifiée non lancée dont la prochaine exécution n'est pas prévue dans l'heure. Un message au plus toutes les 5 minutes, pour tous les nouveaux problèmes ensemble | Vous résolvez ou ignorez le problème |
| Trop d'erreurs | Au moins 10 erreurs dans la minute en cours et les cinq précédentes, et au moins 10 % des requêtes en échec. Les jobs et les tâches planifiées ont chacun leur propre alerte | Moins de 5 % échouent |
| Planificateur arrêté | Une tâche planifiée a cinq minutes de retard, et le planificateur n'a pas tourné depuis : `schedule:run` dans Laravel, le worker du planning dans Symfony | Le planificateur tourne à nouveau |
| Plus aucune requête, ou plus aucun job | Rien depuis au moins 15 minutes, alors qu'au moins 20 étaient attendus d'après la même heure des semaines précédentes. Demande une semaine d'historique | Une nouvelle requête ou un nouveau job arrive |
| Disque presque plein | Veille a cessé d'écrire les événements. Les alertes sur le planificateur et sur l'absence de requêtes ou de jobs sont suspendues en attendant | Il y a assez d'espace libre depuis cinq minutes |

Celles sur les erreurs trop nombreuses, le planificateur et l'absence de requêtes ou de jobs partent chacune au plus une
fois toutes les 5 minutes. Leur fin est toujours annoncée aussitôt.

Quand Veille surveille plusieurs applications, chacune a ses propres alertes, et le message commence par `Veille:` et
son nom, par exemple `Veille: [Shop]`. Seule l'alerte sur le disque vaut pour toutes.

Le message sur un problème contient son erreur, [masquée](configuration.md#le-masquage-des-messages), sa route, son job
ou sa commande, et le nombre d'utilisateurs touchés. Le service qui le reçoit en garde sa propre copie.

Un message qui n'a pas pu partir est retenté pendant 24 heures. Si le service ne refuse que celui-là, les suivants
partent sans l'attendre. Quand vous changez l'adresse d'un canal, les messages encore en attente partent à la nouvelle
adresse.

## Résoudre un problème

Quand un problème est corrigé, cliquez sur « Résoudre ». S'il se reproduit, il revient dans la liste, avec une alerte si
c'est une erreur ou une tâche non lancée. « Ignorer » arrête ses alertes pour de bon. « Effacer », sur sa page, le
retire avec [tout ce qu'il a laissé](personal-data.md#répondre-à-une-demande).

Si la correction n'est pas encore en ligne, ouvrez le problème et cliquez sur « Résoudre au prochain déploiement ». Il
ne revient alors que s'il se produit dans une version que Veille n'avait pas vue avant votre clic. Ni un ancien serveur
qui répond encore, ni un retour à une version antérieure ne le font revenir.

- Ce bouton a besoin de la [version de l'application](configuration.md#paquets), `VEILLE_RELEASE`, qui doit changer à
  chaque déploiement. En PHP, c'est par défaut le commit vu par le dernier `composer install` : si vous déployez sans
  cette commande, réglez `VEILLE_RELEASE` vous-même, sinon le problème ne reviendra jamais. Une erreur sans version fait
  toujours revenir le problème.
- Une tâche non lancée n'a pas ce bouton.
- Si la nouvelle version a déjà exécuté quelque chose, attendez qu'elle ait remplacé l'ancienne partout, puis cliquez
  sur « Résoudre ». Pour une route lente, [les 5 %](#ce-qui-nenvoie-pas-dalerte) comptent tous les serveurs : elle peut
  revenir tant que d'anciens serveurs répondent.

## Quand Veille elle-même s'arrête

Créez une surveillance de type « heartbeat » (signal de vie) dans un service comme Healthchecks.io, Better Stack ou
Uptime Kuma (sonde « Push »), sur une autre machine que Veille. Donnez à Veille l'adresse de cette surveillance. En
HTTPS, son certificat doit aussi venir d'une autorité publique :

```bash
VEILLE_HEARTBEAT_URL=https://hc-ping.com/...
```

Veille appelle alors cette adresse environ une fois par minute, tant qu'elle peut lire et écrire ses données. Le service
vous prévient quand les appels cessent : Veille ou sa machine est arrêtée, son réseau est coupé, ou elle ne peut plus
enregistrer les événements qu'elle reçoit. Dans le service, choisissez une période d'une minute et une tolérance de cinq
minutes, ce qui laisse le temps d'une mise à jour.

## Ce qui n'envoie pas d'alerte

- Les routes lentes et les N+1. Ils deviennent des problèmes quand ils se produisent cinq fois en 24 heures. Pour une
  route, il faut aussi que plus de 5 % de ses requêtes dépassent une seconde.
- Une file qui s'allonge. Dans Laravel for PHP, planifiez
  [`queue:monitor`](https://laravel.com/docs/queues#monitoring-your-queues) et journalisez une erreur quand il émet
  `QueueBusy` : l'erreur devient un problème, avec son alerte. Résolvez-le pour être alerté la fois suivante.
- Une tâche que le framework saute à cause d'une condition, d'un chevauchement ou d'un autre serveur. Ce n'est pas une
  tâche non lancée.
- Le taux d'erreur des jobs et des tâches planifiées qui durent plus de six minutes. À partir de quatre minutes environ,
  cette alerte n'est pas fiable : ils comptent dans la minute où ils ont commencé, mais Veille ne les connaît qu'à leur
  fin. Leurs erreurs restent des problèmes.
