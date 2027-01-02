<!-- Translated from docs/laravel-rust.md, git blob af82a28fd416744e75a9c15603398cd7add14a4c -->

# Laravel for Rust

Le crate prend en charge Laravel for Rust 0.5, 0.6 et 0.7. L'application doit avoir un pilote de base de données parmi
les features de Laravel, comme `database-sqlite`. Sans pilote, le framework ne se compile plus.

## Installer

Démarrez Veille dans [Docker](docker.md), dans [Kubernetes](kubernetes.md) ou
[seule](installation.md#le-programme-seul), puis ajoutez le crate à l'application :

```bash
cargo add veille
```

```rust
// src/app.rs
use veille::laravel::VeilleServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(VeilleServiceProvider::new());
})
```

Le serveur web, les workers et le planificateur sont ainsi couverts. S'ils tournent dans des conteneurs, montez
`/run/veille` dans chacun d'eux, comme indiqué pour [Docker](docker.md#avec-compose) et [Kubernetes](kubernetes.md).

Recompilez l'application, et son image si elle en a une. Redémarrez-la et ouvrez une de ses pages : sa route apparaît
dans le tableau de bord en quelques secondes.

Les traces que vous exportez avec les variables `OTEL_*` arrivent toujours à votre exportateur. Le crate ajoute sa
propre tâche planifiée, `veille:announce-schedule`, qui dit à Veille quand les autres doivent s'exécuter.

Si votre application reste en 0.5 ou en 0.6, `cargo update` peut ajouter la 0.7 à côté pour ce crate. La compilation
échoue alors et demande un pilote de base de données, même si vous en avez un. Redonnez la même version aux deux, ici la
0.5.0. Le `cargo update` suivant oublie ce choix : relancez cette commande après chacun.

```bash
cargo update --package laravel-rust@0.7.0 --precise 0.5.0
```

## Vérifier la liaison

Quand il ne peut pas joindre Veille, le crate n'écrit aucun journal. Si aucune route n'apparaît, vérifiez que Veille
tourne et que l'application trouve `/run/veille/events.sock`, ou la socket que vous avez donnée dans `VEILLE_SOCKET`,
dans son conteneur si elle en a un.

## Compter les utilisateurs touchés

Pour voir combien d'utilisateurs une erreur touche, donnez le type d'utilisateur de votre application. Appelez `users`
une fois pour chaque type s'il y en a plusieurs. Veille reçoit une empreinte, pas l'identifiant :

```rust
providers.add(VeilleServiceProvider::new().users::<User>());
```

## Les numéros de ligne dans les piles

Un problème montre la ligne d'une erreur et les fonctions qui y ont mené. Pour obtenir aussi la ligne de chaque appel
dans votre code, ajoutez les informations de débogage au profil release, sans celles des dépendances :

```toml
# Cargo.toml
[profile.release]
debug = "limited"

[profile.release.package."*"]
debug = false
```

Ne mettez pas `strip = true` : les fonctions perdraient leur nom. Avec `"line-tables-only"`, les fonctions asynchrones
perdent leur nom, et leurs erreurs semblent nouvelles chaque fois que leur ligne change.

À sa première erreur, le processus charge de quoi nommer les fonctions, et le garde. Une nouvelle application passe
alors d'environ 60 à 80 Mo de mémoire, et à environ 95 Mo avec ce profil. Les lignes des dépendances ajouteraient plus
de 250 Mo. La mémoire augmente avec l'application : tenez-en compte si vous fixez une limite.

## Réglages

Le crate lit les [réglages communs à tous les paquets](configuration.md#paquets), à deux différences près :

- Pour désactiver le crate, réglez `VEILLE_SOCKET=none`. Une variable vide compte comme une variable absente.
- `VEILLE_RELEASE` n'a pas de valeur par défaut, car Cargo n'inscrit pas le commit dans le programme.

Vous pouvez aussi les donner dans le code, dans la section `veille::laravel::Veille` de la configuration :

```rust
use veille::laravel::Veille;

Application::configure()
    .with_config(|config, _| config.section_mut::<Veille>().release = "1.4.2".to_owned())
```

## Ce qui n'est pas enregistré

En plus de [ce qu'aucun paquet n'enregistre](limits.md#ce-quaucun-paquet-nenregistre) :

- Quoi que ce soit sous Windows : l'application s'y compile, mais le crate n'enregistre rien.
- L'attente d'un job. Laravel for Rust ne la donne pas.
- Ce qui s'exécute dans une tâche `tokio::spawn`. Utilisez `laravel::task::spawn`, qui garde le lien avec la requête.
  [Tout le journal](configuration.md#tout-le-journal) a aussi les lignes de cette tâche, mais sans lien avec leur requête.
- Le travail d'une commande déclarée `long_running`, erreurs comprises.
- Un appel sortant qui ne passe pas par le client HTTP de Laravel.
- Une ligne qu'une dépendance écrit dans le journal, quand son niveau est inférieur à une erreur.
- L'erreur d'un job dont le contenu est illisible, et une requête SQL en échec dont l'application ne signale pas
  l'erreur.
- La durée d'une requête SQL qui échoue.
- Une commande de déploiement qui réussit, comme `migrate`.

Sous Linux, une commande planifiée fait partie de la trace de sa tâche, et son échec ne fait qu'un problème. Il faut la
déclarer avec `schedule.command()` : lancée par `shell()` ou `exec()`, elle a sa propre trace et compte à part de sa
tâche. Il en va de même de toute commande planifiée sous macOS.

Si plusieurs tâches planifiées ont le même nom mais pas le même horaire, chacune prend aussi le sien, par exemple
`reports:send (0 2 * * *)`. Nommez avec `.name()` celles qui partagent aussi leur horaire.
