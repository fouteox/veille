<!-- Translated from docs/laravel-go.md, git blob 929134d0dfc1ec73dcf405314248bdbc564022a6 -->

# Laravel for Go

Le paquet demande Laravel for Go 0.5 ou plus récent.

## Installer

Démarrez Veille dans [Docker](docker.md), dans [Kubernetes](kubernetes.md) ou
[seule](installation.md#le-programme-seul), puis ajoutez le paquet à l'application :

```bash
go get github.com/fouteox/veille/go
```

```go
// main.go
import veille "github.com/fouteox/veille/go"

func main() {
	laravel.Run(veille.Monitor(bootstrap.Options()))
}
```

Le serveur web, les workers et le planificateur sont ainsi couverts. S'ils tournent dans des conteneurs, montez
`/run/veille` dans chacun d'eux, comme indiqué pour [Docker](docker.md#avec-compose) et [Kubernetes](kubernetes.md).

Recompilez l'application, et son image si elle en a une. Redémarrez-la et ouvrez une de ses pages : sa route apparaît
dans le tableau de bord en quelques secondes.

Les traces que vous exportez avec les variables `OTEL_*` arrivent toujours à votre exportateur.

## Vérifier la liaison

Quand il ne peut pas joindre Veille, le paquet n'écrit aucun journal. Si aucune route n'apparaît, vérifiez que Veille
tourne et que l'application trouve `/run/veille/events.sock`, ou la socket que vous avez donnée dans `VEILLE_SOCKET`,
dans son conteneur si elle en a un.

## Réglages

Le paquet lit les [réglages communs à tous les paquets](configuration.md#paquets), à deux différences près :

- Pour désactiver le paquet, réglez `VEILLE_SOCKET=none`. Laravel for Go ne distingue pas une variable vide d'une
  variable absente.
- `VEILLE_RELEASE` vaut par défaut le commit que `go build` inscrit dans le programme. Dans une image construite sans le
  dossier `.git` ou sans `git`, comme `golang:alpine`, réglez-le vous-même.

## Ce qui n'est pas enregistré

En plus de [ce qu'aucun paquet n'enregistre](limits.md#ce-quaucun-paquet-nenregistre) :

- La ligne qui a renvoyé une erreur, car en Go une erreur n'a pas de pile. Le problème montre la ligne que Laravel
  signale, ou l'endroit où le job est déclaré. Une panique, une requête SQL et un appel sortant ont bien leur ligne.
- Ce qui passe directement par `net/http` ou `database/sql`.
- Ce qui est journalisé sans le contexte de la requête, du job, de la commande ou de la tâche : utilisez
  `slog.InfoContext`, pas `slog.Info`. [Tout le journal](configuration.md#tout-le-journal) a aussi ces lignes, mais sans
  lien avec leur requête.
- Le travail d'une commande qui ne se termine jamais. Si elle déclare `LongRunning`, les spans qu'elle ouvre avec
  `tracing.Start` sont enregistrés.
- L'attente d'un job après son premier essai. La première attente comprend le délai choisi par l'application et les jobs
  qui le précèdent dans une chaîne. Après `queue:retry`, elle part du premier envoi.
- Une commande de déploiement qui réussit, comme `migrate`.

Si plusieurs tâches planifiées ont le même nom mais pas le même horaire, chacune prend aussi le sien, par exemple
`reports:send (0 2 * * *)`. Nommez avec `.Name()` celles qui partagent aussi leur horaire.
