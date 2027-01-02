<!-- Translated from docs/architecture.md, git blob 6beb8c77420396d7027411e6d9e34fd873a438e8 -->

# Architecture

```mermaid
flowchart LR
  accTitle: Le chemin des événements
  accDescr: Le paquet envoie les événements de l'application à Veille par une socket Unix. Sur une autre machine, un relais les reçoit et les envoie à Veille en HTTPS. Veille les garde sur son disque et répond au navigateur.
  subgraph machine [Machine de l'application]
    app[Application + paquet] -- Socket Unix --> veille[Veille]
  end
  subgraph other [Autre machine]
    app2[Application + paquet] -- Socket Unix --> relay[Relais]
  end
  relay -- HTTPS --> veille
  veille --> sqlite[(SQLite)]
  browser[Navigateur] --> veille
```

| Dossier | Contenu |
|---|---|
| `src/`, `config/` | Le paquet de Laravel for PHP et de Symfony, à la racine car Packagist ne lit qu'à cet endroit |
| `go/` | Le paquet de Laravel for Go, un module Go à part |
| `crates/veille/` | Le crate de Laravel for Rust |
| `crates/veille-server/` | Veille elle-même, en Rust : serveur, tableau de bord et relais |
| `crates/veille-protocol/` | Les événements, leurs limites et leur encodage, partagés par les deux crates ci-dessus |
| `dashboard/` | L'interface en Svelte, compilée dans le programme |
| `site/` | Le site public, qui affiche cette documentation |
| `protocol/` | Le schéma du protocole, et les vecteurs de test que chaque paquet doit passer |
| `charts/veille/` | Le chart Helm |

## Le paquet

Une fois la réponse partie, le paquet masque le SQL, encode les détails et envoie le tout en une seule écriture qui
n'attend pas. Il ne lève aucune exception, n'écrit aucun journal et compte ce qu'il ne peut pas envoyer.

La première entrée d'une trace, qui est une requête, un job, une commande ou une tâche planifiée, décide si la trace est
échantillonnée. Une entrée qui échoue ou dépasse une seconde garde ses propres détails dans tous les cas, mais pas ceux
du reste de la trace.

Le paquet garde en mémoire les 20 dernières lignes du journal, et ne les masque et ne les envoie que si [une erreur
suit](configuration.md#le-journal-avant-une-erreur). Quand il envoie [tout le
journal](configuration.md#tout-le-journal), il masque les lignes à la fin de l'entrée, ou environ toutes les secondes
dans une entrée longue.

Une erreur est une réponse 5xx, ou une erreur signalée ou journalisée par l'application. Veille regroupe les erreurs par
classe et par fonction de l'application. Le message peut changer à chaque fois, et la ligne à chaque déploiement. Un
job, une commande ou une tâche en échec est aussi regroupé par son nom. Quand PHP manque de mémoire ou de temps, il ne
dit pas quels appels y ont mené : chaque route a son propre problème, sauf si `VEILLE_MASK_MESSAGES` cache la raison de
l'arrêt.

### Symfony

Le même paquet Composer contient un bundle. Laravel et Symfony partagent le masquage, l'encodage et les commandes :
seuls `src/Laravel` et `src/Symfony` connaissent un framework, et une application n'installe jamais l'autre.

Le bundle écoute les événements de Symfony, ajoute un middleware à Doctrine DBAL et un *handler* à chaque canal de
Monolog, et enveloppe le client qui envoie les requêtes de HttpClient. Un message emporte sa trace dans le contexte que
Symfony garde pour son sérialiseur : une application sans le paquet peut donc toujours lire la même file.

### Laravel for Go

Le paquet Go suit les mêmes règles et passe les mêmes vecteurs de test.

Il lit les spans du framework. Laravel for Go en ouvre déjà un pour chaque requête, job, commande, tâche, requête SQL et
appel sortant : le paquet s'installe donc comme tracer provider et transmet chaque span à celui qui était configuré
auparavant.

Laravel for Go masque d'abord le SQL, avec la grammaire de chaque base de données. Le paquet retire ensuite ce qui
ferait d'une même requête SQL plusieurs requêtes différentes : les commentaires, la longueur des listes et les noms des
paramètres.

Une goroutine d'arrière-plan masque, encode et écrit les entrées. Sa file en garde jusqu'à 1 024, ou
8 Mo. Les suivantes sont comptées comme perdues. Les lignes de [tout le journal](configuration.md#tout-le-journal) s'y
regroupent pendant 20 ms, et sont perdues en premier, quand la file est à moitié pleine.

### Laravel for Rust

Le crate suit les mêmes règles, passe les mêmes vecteurs de test et partage l'encodage des événements avec Veille.

Il lit les spans du framework par une couche `tracing`, ajoutée à côté de celles de l'application. Les spans ne
contiennent pas le texte des requêtes SQL ni des erreurs : le crate l'obtient par les points d'extension de Laravel. Il
n'ajoute aucun middleware, car Laravel for Rust est plus rapide quand il n'y en a aucun.

Un thread masque, encode et écrit. Il se réveille au plus toutes les 20 ms, car le réveiller à chaque requête coûterait
plus cher que d'enregistrer la requête. Sa file contient 8 Mo. Au-delà, les entrées sont comptées comme perdues. Les
lignes de [tout le journal](configuration.md#tout-le-journal) sont perdues en premier, quand la file est à moitié
pleine. Quand le processus s'arrête, le thread a cinq secondes pour envoyer ce qui reste.

## Veille

Veille stocke les événements dans SQLite, avec un fichier par jour. Elle regroupe les événements de chaque seconde en
une écriture, ou écrit plus tôt quand il y en a plus de 3 000. Supprimer un ancien jour revient à supprimer son fichier,
et un fichier abîmé ne touche que son propre jour.

Les lignes de tout le journal sont gardées dans des blocs compressés de 256 Kio de texte. Chaque bloc a un [filtre de
Bloom](https://fr.wikipedia.org/wiki/Filtre_de_Bloom), qui connaît ses nombres, et les lettres de ses mots trois par
trois. Une recherche n'ouvre que les blocs qui peuvent contenir ce qu'elle cherche, les plus récents d'abord. Après
300 ms, Veille répond avec ce qu'elle a trouvé, et le tableau de bord demande la suite.

Chaque application a son propre dossier, avec les mêmes fichiers : aucun écran ni aucun calcul n'a donc à les séparer.
La première est directement dans le dossier des données. Il contient aussi ce qui n'appartient à aucune application :
les pertes, et le dernier lot de chaque relais. Veille suit au plus 50 applications : n'importe quel compte de la
machine peut envoyer un nouveau nom, et chacune prend environ 1 Mo de mémoire, ou 4 Mo quand elle est très active, et
11 fichiers ouverts. Une application autre que la première disparaît au premier démarrage de Veille qui suit la
suppression de son dernier total par heure.

Les centiles viennent de structures [DDSketch](https://arxiv.org/abs/1908.10693), précises à 1 %, calculées par minute
puis par heure. Les totaux par heure sont gardés 90 jours, quelle que soit la durée de conservation des événements.

Quand une file est pleine, l'application n'est pas ralentie : les événements qui n'y tiennent pas sont comptés comme
perdus, et le tableau de bord en montre le nombre.

Un relais envoie ses événements par lots numérotés. Veille écrit le numéro dans la même transaction que les événements :
un lot envoyé deux fois n'est donc stocké qu'une fois. Quand un lot vient de plusieurs applications, la première est
écrite en dernier : c'est seulement alors que le relais oublie le lot. Au bout de quelques minutes, les
applications n'attendent plus celle dont les fichiers ne peuvent pas être écrits : elle seule perd ses événements, et le
tableau de bord en montre le nombre.

Si Veille démarre en root, elle ouvre la socket et les dossiers, puis passe sous un utilisateur sans privilèges. Le
tableau de bord parle HTTP sans chiffrement et n'écoute par défaut que sur la machine locale. Les relais se connectent à
un autre port, en TLS, avec une clé qui permet d'envoyer des événements mais pas de les lire.

Les [assistants de code](assistants.md) lisent l'adresse `/mcp` du tableau de bord, avec un jeton qui leur est propre. Ils
passent par les mêmes lectures que le tableau de bord, une à la fois, grâce à la bibliothèque Rust officielle du Model
Context Protocol.

Les [limites connues](limits.md) disent ce qui peut être perdu.
