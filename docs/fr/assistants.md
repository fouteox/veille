<!-- Translated from docs/assistants.md, git blob 800682063cf43f1dff1948d9e8489c1f7c867a58 -->

# Assistants de code

Un assistant de code peut lire ce que sait Veille, pour chercher la cause d'une erreur ou d'une page lente à côté de
votre code. Il passe par le [Model Context Protocol](https://modelcontextprotocol.io), que la plupart des assistants
prennent en charge. Il ne peut rien modifier, pas même résoudre un problème.

## Donner accès

Cet accès est fermé tant que vous ne l'ouvrez pas avec l'une de ces commandes :

- avec Docker, `docker exec veille veille mcp` ;
- avec `php artisan veille`, `php artisan veille:mcp` ;
- avec le programme seul, `veille mcp`, avec les mêmes réglages, et `sudo` sous systemd ;
- dans Kubernetes, `kubectl exec --namespace veille deploy/veille -- veille mcp`.

Si les réglages de Veille sont dans `/etc/veille.env`, [donnez ce fichier à la
commande](installation.md#le-programme-seul).

La commande affiche les réglages de l'assistant, avec un jeton :

```json
{
  "mcpServers": {
    "veille": {
      "headers": {
        "Authorization": "Bearer <jeton>"
      },
      "type": "http",
      "url": "http://127.0.0.1:8345/mcp"
    }
  }
}
```

Copiez-les dans vos réglages MCP personnels, pas dans un fichier du projet : le jeton ouvre les données de toutes les
applications. Beaucoup d'assistants lisent ce format tel quel. Cline demande `"type": "streamableHttp"`. Codex, OpenCode
et Zed ont chacun leur format : donnez-leur la même adresse et le même en-tête `Authorization`.

L'adresse doit être celle où vous ouvrez le tableau de bord. Changez-la si vous utilisez un autre port publié,
[Tailscale ou un nom de domaine](network.md#ouvrir-le-tableau-de-bord-depuis-un-autre-ordinateur). Avec un tunnel SSH
ou `kubectl port-forward`, gardez-le ouvert pendant que l'assistant travaille.

Si vos secrets sont gérés ailleurs, choisissez vous-même le jeton avec
[`VEILLE_ASSISTANT_KEY`](configuration.md#veille), et écrivez ces réglages avec lui. `veille mcp` n'est alors pas
nécessaire.

Un proxy d'accès qui demande aux gens de se connecter arrête l'assistant. Laissez-le passer pour `/mcp` seulement, avec un
identifiant prévu pour les programmes, comme un [jeton de
service](https://developers.cloudflare.com/cloudflare-one/access-controls/service-credentials/service-tokens/) de
Cloudflare Access : ajoutez ses deux en-têtes à côté de `Authorization`.

Demandez ensuite, par exemple : « Quels problèmes montre Veille ? Trouve la cause du premier. »

## Ce qu'il lit

| Outil | Ce qu'il donne |
|---|---|
| `list_issues` | Les problèmes à traiter, ou ceux qui sont résolus ou ignorés |
| `get_issue` | Un problème, avec sa pile ou sa requête SQL, le journal avant sa dernière erreur, et ses dernières occurrences |
| `get_trace` | Ce qu'a fait une requête, un job, une commande ou une tâche planifiée : ses requêtes SQL, ses appels sortants, ses jobs, ses erreurs et le journal qui les précède |
| `slow_routes` | Les routes au p95 le plus élevé (95 % de leurs requêtes sont plus rapides), sur 24 heures par défaut |
| `slow_queries` | Les requêtes SQL qui ont pris le plus de temps, sur 24 heures par défaut |

Une liste s'arrête à 30 lignes, ou plus tôt quand elles sont longues, et dit qu'elle a été coupée. Quand Veille surveille
[plusieurs applications](installation.md#plusieurs-applications), l'assistant donne le nom de celle qu'il lit.

## Garder la main

L'assistant reçoit ce que montre le tableau de bord, sauf [tout le journal](configuration.md#tout-le-journal) : il ne
lit que les lignes qui précèdent une erreur. Les valeurs SQL, ainsi que les e-mails, la plupart des jetons et les valeurs
entre guillemets des messages d'erreur et des lignes du journal, sont [déjà masqués](configuration.md#paquets). Un nom
sans guillemets ne l'est pas, sauf avec `VEILLE_MASK_MESSAGES`. Comme votre code, ce qu'il lit part chez l'entreprise qui
fait tourner son modèle.

Un message d'erreur, ou une ligne du journal, peut reprendre ce qu'un visiteur a saisi, y compris des ordres écrits pour
un assistant. Veille demande à l'assistant de traiter ces textes comme des données, mais rien ne garantit qu'il obéisse.
Tant qu'il lit Veille, approuvez vous-même chaque commande qu'il veut lancer. Pour le laisser travailler sans personne
devant l'écran, suivez la [recette des corrections de nuit](nightly.md), qui limite ce qu'il peut faire.

## Fermer l'accès

La même commande avec `--revoke`, par exemple `php artisan veille:mcp --revoke`, annule aussitôt le jeton et le confirme.
Le prochain `veille mcp` en crée un autre. Un jeton choisi avec `VEILLE_ASSISTANT_KEY` fonctionne jusqu'à ce que vous
changiez ou retiriez ce réglage et redémarriez Veille.

Tous les assistants partagent le même jeton. Il n'a pas de date de fin, et Veille ne tient aucun journal de ce qu'ils
lisent. Il se trouve dans le dossier des données, sauf si vous l'avez choisi : après avoir restauré une sauvegarde,
révoquez-le à nouveau si vous l'aviez révoqué depuis.
