<!-- Translated from docs/laravel-rust.md, git blob b12f32503d6c419c9bcc2ee0887eb42f37d51574 -->

# Laravel for Rust

Le crate demande Laravel for Rust 0.5.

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

Redémarrez l'application et ouvrez une de ses pages : sa route apparaît dans le tableau de bord en quelques secondes.
Sinon, vérifiez que Veille tourne et que l'application trouve `/run/veille/events.sock`, ou la socket que vous avez
donnée dans `VEILLE_SOCKET`, dans son conteneur si elle en a un. Le crate lui-même n'écrit aucun journal.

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
debug = "line-tables-only"

[profile.release.package."*"]
debug = false
```

Le processus charge ces informations à la première erreur et les garde. Dans une petite application, la mémoire passe
alors de 28 à 44 Mo. Avec aussi les lignes des dépendances, elle passe de 26 à 196 Mo, et le programme de 48 à 185 Mo.
Les deux augmentent avec l'application : tenez-en compte si vous fixez une limite de mémoire.

## Réglages

Le crate lit les [réglages communs à tous les paquets](configuration.md#paquets) dans l'environnement, à deux différences
près :

- Pour désactiver le crate, réglez `VEILLE_SOCKET=none`.
- `VEILLE_RELEASE` n'a pas de valeur par défaut, car Cargo n'inscrit pas le commit dans le programme.

Vous pouvez aussi les donner dans le code, dans la section `veille::laravel::Veille` de la configuration :

```rust
use veille::laravel::Veille;

Application::configure()
    .with_config(|config, _| config.section_mut::<Veille>().release = "1.4.2".to_owned())
```

## Ce qui n'est pas enregistré

- Quoi que ce soit sous Windows : l'application s'y compile, mais le crate n'enregistre rien.
- L'attente d'un job. Laravel for Rust ne la donne pas.
- Ce qui s'exécute dans une tâche `tokio::spawn` sans le span de sa requête. Ajoutez `.instrument(Span::current())` à la
  tâche.
- Un appel sortant qui ne passe pas par le client HTTP de Laravel.
- L'erreur d'un job dont le contenu est illisible, et une requête SQL en échec dont l'application ne signale pas
  l'erreur.
- La durée d'une requête SQL qui échoue.
- Une commande de déploiement qui réussit, comme `migrate`.

Sous Linux, une commande planifiée fait partie de la trace de sa tâche, et son échec ne fait qu'un problème. Il faut la
déclarer avec `schedule.command()` : lancée par `shell()` ou `exec()`, elle a sa propre trace et compte à part de sa
tâche. Il en va de même de toute commande planifiée sous macOS.
