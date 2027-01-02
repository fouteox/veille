<!-- Translated from docs/personal-data.md, git blob 3d8ed1aeb002176b1e4c5e30e5c0f0c3495e1008 -->

# Données personnelles

Veille tourne sur vos serveurs et n'envoie rien à ses auteurs. Elle masque ce qu'elle reconnaît, mais des données
personnelles peuvent quand même y arriver. Cette page dit lesquelles, où elles vont et comment les effacer. Ce n'est pas
un conseil juridique.

## Ce que garde Veille

| Donnée | Quand | Combien de temps |
|---|---|---|
| Une empreinte de l'utilisateur connecté, calculée à partir de son identifiant avec la clé de l'application | Toujours. En Rust, [si vous le demandez](laravel-rust.md#compter-les-utilisateurs-touchés) | Avec chaque requête et chaque job, la durée de conservation. Avec un problème, 90 jours après sa dernière occurrence |
| Le message d'une erreur, [masqué](configuration.md#le-masquage-des-messages) : un nom sans guillemets y reste visible | Sauf avec `VEILLE_MASK_MESSAGES=true` | Avec l'erreur, la durée de conservation. Avec un problème, 90 jours après sa dernière occurrence |
| Les 20 dernières lignes du journal avant une erreur, masquées de la même façon | Sauf avec `VEILLE_MASK_MESSAGES=true` | La durée de conservation |
| [Tout le journal](configuration.md#tout-le-journal), où les nombres jusqu'à huit chiffres, comme le numéro d'un utilisateur, restent aussi visibles | Avec `VEILLE_LOGS=true` | La durée de conservation |
| Le nom du serveur, et ceux des routes, des files, des commandes et des tâches, que choisit votre code | Toujours | Jusqu'à 90 jours après leur dernier usage, ou après la dernière date où une tâche était attendue |

La durée de conservation est `VEILLE_RETENTION_DAYS`, 7 jours par défaut, et le jour en cours. Vos
[sauvegardes](maintenance.md#sauvegarder) gardent leur propre copie.

Les paquets n'envoient ni l'adresse IP des visiteurs, ni leur navigateur, ni les cookies, ni les en-têtes, ni les
paramètres d'une adresse, ni le contenu des requêtes et des réponses, ni les valeurs des requêtes SQL.

L'empreinte ne nomme personne, mais quelqu'un qui a la clé de l'application et la liste de ses utilisateurs peut
retrouver la personne. Le RGPD parle alors de données pseudonymisées, qui [restent des données
personnelles](https://eur-lex.europa.eu/eli/reg/2016/679/oj?locale=fr).

## Où elles vont

Nulle part, tant que vous ne le demandez pas :

- **Les [alertes](alerts.md)** envoient le message d'une erreur, sa route, son job ou sa commande, et le nombre
  d'utilisateurs touchés à votre webhook ou à votre serveur d'e-mail.
- **Les [assistants de code](assistants.md)** envoient ce qu'ils lisent à l'entreprise qui fait tourner leur modèle.
  Avec les [corrections de nuit](nightly.md), GitHub le garde aussi dans ses journaux, 90 jours par défaut.
- **Une issue que vous créez** sur GitHub ou GitLab contient le message et la pile. Le service les reçoit dès
  l'ouverture du formulaire.

L'empreinte voyage aussi avec les jobs et les messages qu'une requête envoie, dans la file de votre application. En Go,
si vous réglez un propagateur d'OpenTelemetry, elle part dans l'en-tête `tracestate` des appels à d'autres services.

## Répondre à une demande

Pour trouver ce qui concerne une personne, cherchez son numéro dans l'écran Journal si `VEILLE_LOGS=true`, puis son nom
dans les messages des problèmes, y compris ceux qui sont résolus ou ignorés.

« Résoudre » et « Ignorer » n'effacent rien, et ce que Veille reçoit s'efface par jour entier. Arrêtez d'abord Veille,
puis allez dans son [dossier de données](maintenance.md#sauvegarder) avec l'utilisateur qui la fait tourner. Avec
Docker, ouvrez ce dossier dans une autre image, car celle de Veille n'a pas de shell :

```bash
docker stop veille
docker run --rm --interactive --tty --volumes-from veille --workdir /var/lib/veille alpine
apk add sqlite
```

- **Un jour** : son fichier porte le nombre de jours écoulés depuis 1970, en UTC. Les problèmes et les totaux par heure
  restent.

  ```bash
  rm days/$(( $(date -u -d 2026-12-29 +%s) / 86400 )).db*
  ```

- **Un problème**, avec son message et ses empreintes. Ici pour l'adresse `/issues/12`. Ses erreurs restent dans le
  fichier de leur jour.

  ```bash
  sqlite3 veille.db "PRAGMA secure_delete = ON; DELETE FROM issue WHERE id = 12; VACUUM;"
  ```

Ces fichiers sont ceux de la première application. Ceux d'une autre sont dans `applications/<numéro>`, comme l'explique
[son retrait](maintenance.md#désinstaller). Redémarrez ensuite Veille, et supprimez aussi les sauvegardes et les alertes
déjà envoyées.

## En garder moins

- Dans le journal, écrivez le numéro d'une personne plutôt que son nom, et mettez le reste dans les données de la ligne,
  où tout autre texte est masqué.
- Si vos messages nomment souvent des personnes, réglez `VEILLE_MASK_MESSAGES=true`.
- Baissez `VEILLE_RETENTION_DAYS`.
- Toute personne qui a le mot de passe voit tout, et Veille n'enregistre pas qui a lu quoi. Si vous devez le savoir,
  placez devant le tableau de bord un [proxy qui demande de se connecter](network.md#avec-un-nom-de-domaine).
