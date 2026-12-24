<!-- Translated from docs/limits.md, git blob 3b4a727eb954d917130ce5b6e6d12d589c047470 -->

# Limites connues

Les pages de [Laravel for PHP](laravel.md#ce-qui-nest-pas-enregistré), [Laravel for
Go](laravel-go.md#ce-qui-nest-pas-enregistré) et [Laravel for Rust](laravel-rust.md#ce-qui-nest-pas-enregistré) disent
ce que chaque paquet n'enregistre pas.

## Ce qu'aucun paquet n'enregistre

- Ce qui s'exécute après la réponse, sauf ses erreurs.
- Une erreur journalisée après la première, ou en plus d'une erreur signalée.
- Dans une requête, un job, une commande ou une tâche planifiée à plus de dix erreurs, celles entre la dixième et la
  dernière. Laravel for PHP ne compte qu'une fois celles qui ont la même classe et la même pile.

## Capacité

Une installation de Veille suit au plus 50 applications, avec au plus 256 relais actifs. Ses données demandent un disque
local ou un volume en mode bloc. Les événements perdus sont comptés pour toutes les applications ensemble.

## Événements perdus

- Si Veille est tuée, la dernière seconde d'événements est perdue, ou jusqu'à quatre minutes si son disque refusait les
  écritures. Un relais tué perd ce qu'il garde en mémoire.
- Certaines pertes ne sont pas comptées : avant le premier démarrage de Veille, après 262 144 échecs d'affilée et, sous
  macOS, au moment où Veille s'arrête.
- Veille cesse d'écrire les événements quand il reste moins de 5 % d'espace libre sur son volume, ou moins de 1 Gio sur
  un grand volume. Le tableau de bord répond toujours. Si le disque est complètement plein, Veille ne démarre pas.
- Si l'horloge de la machine est en avance, Veille supprime les jours qui semblent trop vieux, un toutes les 30 secondes.
  Au-delà de 90 jours, elle supprime aussi les totaux par heure et les problèmes.
- Si le fichier d'un jour est abîmé, les traces et les erreurs de ce jour disparaissent du tableau de bord. Ses totaux
  par heure et ses problèmes restent. Le fichier reste dans le dossier des données, et son nom se termine par
  `.damaged`.

## Tableau de bord

- Il demande un navigateur de mai 2024 ou plus récent.
- Avec un taux d'échantillonnage inférieur à 100 %, le p95 des requêtes SQL et des appels sortants (95 % sont plus
  rapides) est trop élevé, car les traces lentes sont toujours gardées. Les totaux, les erreurs et les moyennes sont
  corrigés.
- L'attente d'une file couvre tous les serveurs ensemble.
- Avec trop de routes, de jobs ou de requêtes SQL différents, une liste prend plus de cinq secondes et affiche une erreur
  jusqu'à leur expiration. Cela arrive quand les noms contiennent une valeur variable.
