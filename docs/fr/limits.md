<!-- Translated from docs/limits.md, git blob b31cd48c040ca77b7f4e41eb7eae9a6c404799c7 -->

# Limites connues

Les pages de [Laravel for PHP](laravel.md#ce-qui-nest-pas-enregistré), [Laravel for
Go](laravel-go.md#ce-qui-nest-pas-enregistré), [Laravel for Rust](laravel-rust.md#ce-qui-nest-pas-enregistré) et
[Symfony](symfony.md#ce-qui-nest-pas-enregistré) disent ce que chaque paquet n'enregistre pas.

## Ce qu'aucun paquet n'enregistre

- Les e-mails, les notifications, le cache et Redis. Un e-mail ou une notification qui passe par une file n'est vu que
  comme un job.
- Ce qui s'exécute après la réponse, sauf ses erreurs.
- Une erreur journalisée après la première, ou en plus d'une erreur signalée.
- Le journal de l'application, sauf [ses dernières lignes avant une erreur](configuration.md#le-journal-avant-une-erreur).
  Vous pouvez demander [toutes les lignes](configuration.md#tout-le-journal).
- Dans une requête, un job, une commande ou une tâche planifiée à plus de dix erreurs, celles entre la dixième et la
  dernière. Les erreurs de même classe et de même pile ne comptent qu'une fois.

## Capacité

- Une installation de Veille suit au plus 50 applications : [retirez-en une](maintenance.md#désinstaller) pour faire de
  la place. Elle accepte au plus 256 relais actifs.
- Ses données demandent un disque local ou un volume en mode bloc, avec environ 100 Mo par million d'événements. Une
  requête avec dix requêtes SQL en fait onze. Une erreur accompagnée de 20 lignes du journal en fait 21, et prend
  environ 3,5 Ko quand ces lignes sont toutes différentes.

## Événements perdus

- Si Veille est tuée, la dernière seconde d'événements est perdue, ou jusqu'à quatre minutes si son disque refusait les
  écritures. Un relais tué perd ce qu'il garde en mémoire.
- Les pertes sont comptées pour toutes les applications ensemble. Certaines ne le sont pas : quand Veille est tuée,
  avant son premier démarrage, après 262 144 échecs d'affilée, quand le disque est complètement plein et, sous macOS, au
  moment où Veille s'arrête.
- Veille cesse d'écrire les événements quand il reste moins de 5 % d'espace libre sur son volume, ou moins de 1 Gio sur
  un grand volume. Le tableau de bord répond toujours. Si ce sont ses données qui prennent la place, baissez
  `VEILLE_RETENTION_DAYS` et redémarrez Veille. Si le disque est complètement plein, Veille ne démarre pas : libérez
  d'abord un peu d'espace.
- [Tout le journal](configuration.md#tout-le-journal) cède la place au reste : Veille refuse ses lignes quand il reste
  moins de 25 % de libre sur son volume, ou moins de 5 Gio sur un grand volume, et quand elles arrivent plus vite
  qu'elle ne peut les écrire. Les lignes qu'elle a déjà restent jusqu'à l'expiration de leur jour : si elle en refuse
  souvent de nouvelles, baissez `VEILLE_RETENTION_DAYS` ou donnez-lui un plus grand volume. Un relais les refuse quand
  la moitié de sa mémoire est prise.
- Si l'horloge de la machine est en avance, Veille supprime les jours qui semblent trop vieux, un toutes les 30 secondes.
  Au-delà de 90 jours, elle supprime aussi les totaux par heure et les problèmes.
- Si le fichier d'un jour est abîmé, les traces et les erreurs de ce jour disparaissent du tableau de bord. Ses totaux
  par heure et ses problèmes restent. Le fichier reste dans le dossier des données, et son nom se termine par
  `.damaged` : supprimez-le vous-même.
- Si un fichier `veille.db` est abîmé, Veille ne démarre pas, et son erreur dit lequel. Arrêtez-la, puis
  [restaurez une sauvegarde](maintenance.md#sauvegarder). Sans sauvegarde, sortez les fichiers abîmés du dossier des
  données. Avec Docker, il faut pour cela [une autre image](maintenance.md#désinstaller).
  - `./veille.db` est celui de la première application, souvent la seule. Déplacez ce fichier, avec `veille.db-wal` et
    `veille.db-shm` s'ils existent, et rien d'autre. Veille retrouve les problèmes et les totaux par heure dans les
    jours que `VEILLE_RETENTION_DAYS` garde. Les plus anciens sont perdus, comme vos choix sur les problèmes : les
    problèmes des dernières 24 heures envoient de nouveau leur alerte, même ceux que vous aviez ignorés.
  - `./applications/<numéro>` est une autre application. Déplacez ce dossier entier : l'application repart sans son
    historique.

## Tableau de bord

- Il demande un navigateur de mai 2024 ou plus récent.
- Une trace montre ses 2 000 premiers événements. Au-delà, elle laisse d'abord de côté les lignes du journal de niveau
  inférieur à un avertissement, que l'écran Journal montre aussi.
- L'écran Journal cherche un numéro en entier : `290` ne trouve pas `290255`. Il ne distingue pas les majuscules, mais
  distingue les accents.
- Avec un taux d'échantillonnage inférieur à 100 %, le p95 des requêtes SQL et des appels sortants (95 % sont plus
  rapides) est trop élevé, car les traces lentes sont toujours gardées. Les totaux, les erreurs et les moyennes sont
  corrigés.
- Un p95 est connu à 1 % près : une route dont le p95 se situe entre 1 et 1,01 seconde peut ne pas devenir un problème.
- Un paquet mesure 71 minutes au plus. Un job, une commande ou une tâche qui dure plus longtemps affiche « 1 h 11 min
  ou plus ». Les moyennes, le p95 et les totaux le comptent pour 71 minutes, sans le dire.
- L'attente d'une file couvre tous les serveurs ensemble.
- Avec trop de routes, de jobs ou de requêtes SQL différents, une liste prend plus de cinq secondes et affiche une erreur
  jusqu'à leur expiration. Cela arrive quand les noms contiennent une valeur variable.
