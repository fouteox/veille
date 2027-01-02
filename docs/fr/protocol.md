<!-- Translated from docs/protocol.md, git blob e4ba3477bda3469557cc71cae0d515f93df36f81 -->

# Protocole

Le [schéma](../../protocol/v1.json) contient le format et ses vecteurs de test. Les tests de Veille et de chaque paquet
lisent ce fichier, avec les [piles](../../protocol/stacks.json) et le [masquage](../../protocol/masking.json) attendus.
Les entiers et les longueurs de chaînes peuvent prendre n'importe quelle largeur MessagePack.

Jusqu'à la première version stable, le format peut changer à chaque version. Veille lit ce qu'envoient les paquets et les
relais plus anciens, jusqu'à la version 0.2.0. À partir de la version 0.9, elle lit aussi ce qu'envoie un paquet plus
récent, sans ce qu'elle [ne connaît pas encore](#ce-quajoute-une-version-suivante). Il reste préférable de mettre à jour
Veille d'abord, puis ses relais, puis les paquets.

## Du paquet à Veille

Le paquet se connecte à une socket Unix de type stream, ouverte par Veille ou par un relais. Il peut garder la connexion
ouverte : Veille la ferme après 60 secondes de silence, ou après 5 secondes si rien n'a encore été envoyé. Chaque trame
est un tableau MessagePack précédé de sa longueur, de 1 à 16 384, sur deux octets dans l'ordre du réseau. Rien n'est
acquitté.

| Type | Trame | Contenu |
|---|---|---|
| 1 | Entrée | Une requête, un job, une commande ou une tâche planifiée. Toujours envoyée, même si sa trace n'est pas gardée |
| 2 | Détail | Une requête SQL, un appel sortant, ou une ligne du journal. Envoyé seulement si son entrée est gardée, dans la même écriture, sauf une ligne de [tout le journal](#tout-le-journal) |
| 3 | Planification | Envoyée à chaque passage du planificateur, avant qu'il ne lance la première tâche : l'heure de début, puis le nom et la prochaine date d'exécution de chaque tâche qui peut tourner sur cette machine |
| 4 | Application | Le nom de l'application qui envoie les trames suivantes de cette connexion, jusqu'à un autre nom. Facultative |

Envoyez le nom avant la première entrée d'une connexion. Les entrées sans nom vont à la première application de
l'installation, comme celles des paquets jusqu'à la version 0.2.0, qui n'ont pas de nom à envoyer.

| Champ | Contenu |
|---|---|
| `application` | Une ligne, exactement comme le tableau de bord l'affiche. Un autre nom est une autre application |
| `trace_id` | Partagé par une requête et les jobs qu'elle lance, ou par une tâche planifiée et sa commande |
| `entry_id` | Propre à chaque entrée. Les détails portent l'`entry_id` de leur entrée |
| `start_us`, `duration_us` | Microsecondes. Pour une requête, comptées depuis son arrivée dans l'application. La durée maximale signifie « 71 minutes ou plus » |
| `key` | Empreinte XXH3 sur 64 bits du libellé masqué complet, avant troncature |
| `sample_percent` | Taux auquel la trace a été gardée, 100 après une erreur ou une entrée lente. Un détail compte pour 100 / taux, une entrée toujours pour un |
| `query_count`, `query_us` | Nombre et durée totale de toutes les requêtes SQL de l'entrée, y compris celles qui n'ont pas été envoyées |
| `repeat_max`, `repeat_key`, `repeat_location` | La requête SQL la plus répétée : combien de fois, sa clé et, à partir de cinq fois, la ligne de l'application qui la répète |
| `http_count`, `http_us` | Nombre et durée totale de tous les appels sortants de l'entrée |
| `status` | Statut HTTP. Les autres entrées utilisent 200 pour un succès et 500 pour un échec. 599 signifie qu'un appel sortant n'a pas eu de réponse. 100 signifie une erreur envoyée seule, dont le résultat est donné par une autre entrée. Pour une ligne du journal, son niveau : ceux de Laravel sont sous `levels` dans le schéma, et un autre nombre porte le nom du plus proche en dessous |
| `attempt`, `waited_us` | Pour un job, le numéro d'essai à partir de 1, et le temps pendant lequel le job était disponible avant qu'un worker ne le prenne, 0 si inconnu. Les deux valent 0 pour toute autre entrée |
| `user` | Empreinte de l'utilisateur connecté, 0 si inconnu |
| `queue`, `server`, `release` | File du job, nom de la machine, version de l'application |
| `label` | Route, job, commande, tâche planifiée, SQL masqué, hôte ou texte du journal. Au sein d'une entrée, les détails de même type et de même clé n'envoient le texte qu'une fois. Les libellés définis par Veille elle-même sont sous `labels` dans le schéma |

| Drapeau | Signification |
|---|---|
| 1 | La trace est gardée |
| 2 | Ceci est un détail |
| 4 | Une exception ou une erreur journalisée. La classe, le message et la pile ne sont remplis qu'avec ce drapeau |
| 8 | Des détails manquent, car une limite a été atteinte |
| 16 | Un texte a été tronqué |
| 32 | Le job retourne dans sa file. Sans ce drapeau, une erreur est définitive |
| 64 | Tâche planifiée qui tourne en arrière-plan. Seule sa fin est enregistrée |
| 128 | Une autre entrée de la trace compte déjà cette exécution |

### Règles d'une trame

Veille refuse une trame qui enfreint une de ces règles, et la compte comme perdue :

- `trace_id`, `entry_id` et `key` ne valent jamais 0, et le libellé d'une entrée, ou d'une ligne de tout le journal,
  n'est jamais vide.
- Un texte ne contient aucun caractère de contrôle, sauf les retours à la ligne de la pile.
- La classe, le message et la pile sont vides sans le drapeau 4.
- `sample_percent` vaut 100 pour une entrée dont le statut est de 500 ou plus, ou avec le drapeau 4. À 100, le drapeau 1
  est présent. À 0, il est absent.
- Un job a un numéro d'essai de 1 ou plus. Seul un job a un numéro d'essai, une attente, une file ou le drapeau 32, et
  seule une tâche planifiée a le drapeau 64.
- `repeat_max` ne dépasse pas `query_count`. Quand il vaut 0, `repeat_key` vaut 0 et `repeat_location` est vide.
- Un détail a les drapeaux 1 et 2, et aucun autre que 16.

### Ce qu'ajoute une version suivante

Une version suivante peut ajouter des champs à la fin d'une entrée, d'un détail ou d'une planification. Veille et ses
relais ignorent ceux qu'ils ne connaissent pas, et un relais les transmet. Ils refusent une trame, et ne
comptent qu'elle comme perdue, quand son type, son genre ou la version à son début est inconnu, ou quand ses tableaux
sont imbriqués sur plus de huit niveaux.

### Pile

Une ligne par appel, du plus récent au plus ancien, sous la forme `fichier:ligne fonction`. La fonction est celle qui
est appelée depuis cette ligne. La première ligne ne contient que l'emplacement de l'erreur, et une ligne
`caused by: classe fichier:ligne` peut suivre pour chaque cause. Les chemins sont relatifs à l'application. Ceux des
dépendances commencent par `vendor/`, ceux de tout autre fichier hors de l'application par `[external]/`, et ceux du
langage s'écrivent `[internal]`. Le nom d'une fonction anonyme se termine par `{closure}`. Veille regroupe les erreurs
par la première ligne qui appartient à l'application.

### Tout le journal

Les lignes qui précèdent une erreur sont des détails de type `log`. Quand l'application demande tout son journal, chaque
ligne est aussi envoyée comme un détail de type `line`, toujours avec son texte, et avec la même heure de début : Veille
ne la montre alors qu'une fois. Elle peut partir avant son entrée, ou sans aucune : les lignes écrites hors d'une entrée
partagent un `trace_id` et un `entry_id` qui leur sont propres. Elle est envoyée quel que soit l'échantillonnage, avec un
`sample_percent` de 100.

### Vie privée

Tout paquet qui met en œuvre ce protocole doit masquer les données avant qu'elles ne quittent l'application :

- Le texte d'une requête SQL est envoyé sans ses valeurs. Les paramètres liés ne sont pas lus du tout. Une requête SQL
  qui ne peut pas être analysée est masquée en entier.
- Une erreur est envoyée avec sa classe, son message et sa pile. Dans le message, les valeurs entre guillemets, les
  e-mails, les adresses IP, les jetons, les longs nombres et tout ce qui suit l'hôte dans une URL sont masqués, et la
  pile n'a pas d'arguments. Le nom d'une classe, d'une constante, d'une propriété, d'une table ou d'une colonne peut
  rester, là où un message connu du langage ou de la base en place un.
- Une ligne du journal qui précède une erreur est masquée comme le message d'une erreur. Les données qui l'accompagnent
  ne sont pas lues, sauf l'erreur qu'elle porte. Quand une erreur se répète dans la même entrée, ses lignes sont celles
  qui précèdent sa dernière occurrence. En PHP, la même exception signalée de nouveau n'est pas une nouvelle occurrence.
- Une ligne de tout le journal garde ses nombres jusqu'à huit chiffres, sauf après un mot qui annonce un secret, un
  téléphone ou une carte. Les données qui l'accompagnent suivent son texte sous la forme `nom=valeur`, et tout texte y
  devient `?`.
- Pour un appel sortant, seul l'hôte est envoyé, avec son port s'il est inhabituel (jamais en Rust). Une partie de l'hôte
  qui ressemble à un numéro de compte ou à un jeton devient `*`.
- Pour un utilisateur, seuls sont envoyés les huit premiers octets d'un HMAC-SHA256 de son type et de son identifiant
  (en Go, de son identifiant seul), signé avec la clé de l'application.

Dans une requête SQL écrite à la main pour SQLite, une valeur entre guillemets doubles peut passer pour un nom de colonne,
et n'est alors pas masquée. Laravel et Doctrine n'écrivent jamais leurs valeurs ainsi.

### Limites

| Élément | Limite | En cas de dépassement |
|---|---|---|
| Libellé d'une entrée | 4 096 octets | Tronqué, drapeau 16 |
| Classe de l'exception | 255 octets | Tronquée, drapeau 16 |
| Message | 1 024 octets | Tronqué, drapeau 16 |
| Pile | 8 192 octets | Les appels des dépendances sont retirés d'abord, et `[12 frames omitted]` prend leur place. Le drapeau 16 signifie qu'il manque une ligne de l'application |
| Tâches d'une planification | 16 384 octets en tout | Non surveillées |
| Application, file, serveur, version, tâche planifiée, `repeat_location` | 255 octets | Tronqués |
| Libellé d'un détail | 12 288 octets | Tronqué, drapeau 16 |
| Détails d'une entrée | 1 000 détails, et 128 Kio pour toute l'écriture | Le reste est abandonné, drapeau 8. `query_count` reste exact |
| Lignes du journal | Les 20 dernières avant chaque erreur, de 1 024 octets chacune | Les plus anciennes ne sont pas envoyées. Une ligne trop longue est tronquée, drapeau 16 |
| Ligne de tout le journal | 1 024 octets, avec ses données | Tronquée, drapeau 16 |
| Lot | 1 024 événements, et 256 Kio avant compression | Un nouveau lot commence |

### Pertes

Le paquet n'attend pas Veille et n'envoie pas un événement deux fois. Si une écriture échoue, les événements sont perdus.
Le paquet ajoute alors leur nombre au fichier `<socket>.lost`, sur quatre octets dans l'ordre du réseau, sous un `flock`
partagé. Veille lit et vide ce fichier toutes les deux secondes.

## Du relais au serveur

`POST /v1/batches` en HTTPS, avec `Authorization: Bearer <clé>` et `Content-Type: application/msgpack`. Si zstd rend le
corps plus petit, il est compressé et envoyé avec `Content-Encoding: zstd`.

`[version, sender, sequence, losses, events]`

- **Émetteur** (`sender`) : un identifiant aléatoire sur 64 bits, nouveau à chaque démarrage du relais.
- **Séquence** (`sequence`) : commence à 1 et augmente à chaque lot. L'émetteur et la séquence identifient un lot.
- **Pertes** (`losses`) : une liste de `[raison, nombre d'événements]`. Les raisons sont 1 pour le paquet, 2 pour une
  trame invalide, 3 pour un relais plein et 4 pour un lot refusé, ou pour les événements d'une application au-delà des 50
  premières. La raison 5, le stockage, n'est utilisée que par le serveur. Le nombre d'événements est entre 1 et 2^63 - 1.
- **Événements** (`events`) : les tableaux décrits ci-dessus, sans leur préfixe de longueur. Un nom s'applique aux
  événements suivants du lot. Il compte parmi les 1 024 événements. Un nom que le serveur ne peut pas lire fait
  refuser le lot entier.

| Réponse | Signification | Ce que fait le relais |
|---|---|---|
| 202 | Accepté en mémoire, ou déjà reçu | Envoie le lot suivant |
| 409 | Émetteur inconnu : c'est son premier lot, ou le serveur a redémarré | Renvoie dans l'ordre tous les lots qui ne sont pas stockés |
| 400, 413, 415 | Refusé définitivement | Compte le lot comme perdu |
| Toute autre | Résultat inconnu | Renvoie le même lot après 100 ms à 5 s. Sans aucune réponse, il renvoie tous les lots qui ne sont pas stockés |

L'en-tête `Veille-Stored` contient la séquence du dernier lot écrit sur le disque. Le relais garde un lot jusqu'à ce que
cet en-tête le confirme, pendant cinq minutes au plus et dans la limite de 32 Mio. Au-delà, ses événements sont perdus,
avec la raison 3. Si le relais n'a plus rien à envoyer mais que des lots ne sont pas encore confirmés, il interroge
`GET /v1/batches/{sender}` toutes les deux secondes. Après un redémarrage, le serveur lit la dernière séquence sur le
disque : aucun événement n'est donc stocké deux fois.
