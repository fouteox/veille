<!-- Translated from docs/alternatives.md, git blob d1c701fe5d8259272261f9c8f4603a856c49c940 -->

# Veille, Nightwatch et les autres outils

Veille est une alternative open source à [Laravel Nightwatch](https://laravel.com/nightwatch), que vous hébergez sur
votre propre serveur. C'est un projet indépendant, non affilié à Laravel. Cette page décrit les autres outils tels
qu'ils étaient en janvier 2027 : vérifiez sur leurs sites avant de choisir.

| Outil | Où il tourne et garde ses données | Prix et licence |
|---|---|---|
| Veille | Sur votre serveur, dans SQLite | Gratuit, MIT |
| Nightwatch | Sur les serveurs de Laravel, dans la région que vous choisissez | Une offre gratuite, puis des offres payantes |
| LaraOwl auto-hébergé | Sur votre serveur, avec PostgreSQL, MySQL ou MariaDB | Gratuit, Apache 2.0 |
| NightOwl | Les données dans votre PostgreSQL, le tableau de bord sur les serveurs de NightOwl | Des offres payantes, et un agent MIT |
| Pulse | Dans votre application, avec MySQL, MariaDB ou PostgreSQL | Gratuit, MIT |
| Telescope | Dans votre application, avec sa base de données ou une autre | Gratuit, MIT |
| Messenger Monitor | Dans votre application Symfony, avec sa base de données | Gratuit, MIT |
| Sentry auto-hébergé | Sur votre serveur, avec les bases de données qu'il démarre | Gratuit, [Fair Source](https://github.com/getsentry/self-hosted/blob/master/LICENSE.md) |

## Nightwatch

Nightwatch et Veille répondent aux mêmes questions : quelles requêtes, quels jobs, quelles commandes et quelles tâches
planifiées échouent ou sont lents, avec quelles requêtes SQL, quels appels sortants et quelles lignes du journal. Les
deux regroupent les erreurs et les routes lentes en problèmes, qu'un assistant de code peut lire.

Choisissez Nightwatch si :

- vous ne voulez héberger ni le tableau de bord, ni ses données. Nightwatch est [entièrement
  géré](https://laravel.com/nightwatch/pricing) par l'équipe de Laravel : seul son agent tourne chez vous ;
- vous voulez aussi suivre vos e-mails, vos notifications et votre cache, que Veille n'enregistre pas ;
- vous voulez aussi un problème quand un job, une commande ou une tâche planifiée est trop lent, ou vos propres seuils.
  Veille n'a ni l'un ni l'autre ;
- votre équipe a besoin d'un compte par personne, ou veut attribuer les problèmes. Veille n'a qu'un seul mot de passe ;
- vous voulez savoir quels utilisateurs ont rencontré une erreur. Veille ne fait que les compter ;
- votre application utilise une version de Laravel antérieure à la 13.17, ou de PHP antérieure à la 8.4.

Choisissez Veille si :

- ce que fait votre application doit rester sur votre serveur ;
- vous ne voulez ni abonnement, ni quota d'événements ;
- vous avez aussi des applications en [Laravel for Go](laravel-go.md), en [Laravel for Rust](laravel-rust.md) ou en
  [Symfony](symfony.md) : une seule installation de Veille les suit toutes. Nightwatch ne prend en charge que Laravel,
  mais un [bundle tiers](https://packagist.org/packages/ondrejmirtes/nightwatch-bundle) lui envoie les données de vos
  applications Symfony.

## LaraOwl

[LaraOwl](https://github.com/laraowl/laraowl) est le plus proche de Veille : il est open source, vous l'hébergez
vous-même, et il suit des applications en Laravel pour PHP, en Laravel for Go et en Laravel for Rust. C'est une
application Laravel, que vous faites tourner avec sa base de données, un worker de file, un serveur WebSocket et un
planificateur. Il existe aussi en service hébergé payant.

Choisissez LaraOwl si :

- votre équipe a besoin d'un compte par personne, avec des rôles ;
- vous voulez aussi suivre vos e-mails, vos notifications et votre cache, vérifier que votre site répond, ou être
  prévenu des paquets vulnérables ;
- vous voulez vos propres seuils, ou savoir quels utilisateurs ont rencontré une erreur ;
- votre application utilise une version de Laravel antérieure à la 13.17, ou de PHP antérieure à la 8.4.

Choisissez Veille si :

- vous voulez héberger un seul programme, sans serveur de base de données ;
- vous avez aussi des applications en [Symfony](symfony.md).

## NightOwl

[NightOwl](https://usenightowl.com) suit votre application Laravel avec le paquet de Nightwatch, et garde les données
dans une base PostgreSQL que vous fournissez. Son tableau de bord est un service hébergé, qui se connecte à cette base
avec les identifiants que vous lui donnez : elle doit être joignable depuis Internet. Son prix ne dépend pas du nombre
d'événements.

Son [agent](https://packagist.org/packages/nightowl/agent) est open source et fonctionne aussi sans ce service. Il
remplit alors la base et envoie des alertes, mais n'a pas de tableau de bord.

Choisissez NightOwl si :

- vous voulez garder les données sans héberger le tableau de bord ;
- votre équipe a besoin d'un compte par personne, ou veut attribuer les problèmes ;
- vous voulez aussi suivre vos e-mails, vos notifications et votre cache, ou fixer vos propres seuils ;
- votre application utilise une version de Laravel antérieure à la 13.17, ou de PHP antérieure à la 8.4.

Choisissez Veille si :

- le tableau de bord doit lui aussi rester sur votre serveur, ou votre base de données ne doit pas être ouverte à
  Internet ;
- vous ne voulez pas d'abonnement ;
- vous avez aussi des applications en Laravel for Go, en Laravel for Rust ou en Symfony.

## Pulse

[Pulse](https://laravel.com/docs/pulse) ajoute à votre application un tableau de bord, avec ses routes lentes, ses jobs
lents, ses requêtes SQL lentes, ses erreurs, ses files et ses utilisateurs les plus actifs. Il montre des totaux, pas ce
qui s'est passé dans une requête précise.

Choisissez Pulse si ces totaux vous suffisent, ou pour suivre votre cache et le processeur, la mémoire et le disque de
vos serveurs. Choisissez Veille pour remonter d'une erreur ou d'une route lente à la requête en cause, et pour être
[alerté](alerts.md) des nouvelles erreurs.

## Telescope

[Telescope](https://laravel.com/docs/telescope) montre chaque requête en détail pendant que vous développez, avec ses
e-mails, ses dumps, ses modèles et son cache. Il est conçu pour le développement local plutôt que pour la production.

Les deux ne se concurrencent pas : utilisez Telescope là où vous écrivez le code, et Veille là où sont vos utilisateurs.

## Messenger Monitor

[Messenger Monitor](https://github.com/zenstruck/messenger-monitor-bundle) ajoute à une application Symfony une page
avec les workers, les transports, les plannings et les messages de Messenger. Il peut relancer un message en échec, ce
que Veille ne fait pas.

Choisissez-le si vous ne voulez suivre que Messenger. Choisissez Veille pour voir aussi les requêtes, leurs requêtes SQL
et leurs erreurs, et pour être alerté. Les deux vont bien ensemble.

## Sentry

[Sentry](https://sentry.io) suit les erreurs et les performances dans de nombreux langages, dans les navigateurs et dans
les applications mobiles. C'est un service hébergé, avec une offre gratuite. Vous pouvez aussi l'héberger vous-même : il
démarre alors de nombreux services avec Docker Compose, et [demande un plus gros
serveur](https://develop.sentry.dev/self-hosted/).

Choisissez Sentry si vous voulez aussi les erreurs de votre JavaScript, ou si vous ne suivez pas uniquement des
applications Laravel et Symfony. Choisissez Veille si ces deux frameworks vous suffisent et que vous voulez héberger un
seul programme.

## Avant de choisir Veille

Veille est jeune : sa première version date de décembre 2026. Lisez ses [limites connues](limits.md), puis essayez la
[démonstration en ligne](https://veille.fadogen.app/demo/), avec des données inventées et rien à installer.
