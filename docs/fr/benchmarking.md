<!-- Translated from docs/benchmarking.md, git blob 78a2060c36ae66f3d55898279eaaf03ed033847d -->

# Mesurer le coût

L'objectif est d'ajouter moins de 50 µs à une requête au 99e centile, envoi des événements compris. Les durées mesurées
sur une machine partagée ne sont pas fiables : comptez plutôt les instructions, ou prenez deux machines dédiées. Cet
objectif n'a pas encore été vérifié sur des machines dédiées.

Les deux mesures du paquet PHP utilisent [PHPBench](https://phpbench.readthedocs.io). Elles portent sur le seul code du
paquet, sans le coût des événements de Laravel qui annoncent chaque requête SQL.

## Comparer deux versions

Cette commande mesure le coût habituel d'une entrée, dans la colonne `mode` :

```bash
composer bench -- --tag=before
# modifiez le code
composer bench -- --ref=before
```

## Mesurer sur deux machines

Lancez l'application sur une machine et Veille sur l'autre, sans rien d'autre sur aucune des deux. C'est cette mesure qui
décide si l'objectif est tenu.

1. Sur la première machine, démarrez Veille et ouvrez le port des relais, comme pour [une application sur une autre
   machine](network.md#une-application-sur-une-autre-machine).
2. Sur la seconde, démarrez un relais, puis clonez ce dépôt et lancez `composer install`.
3. Lancez la mesure. Pour chaque cas du tableau ci-dessous, elle simule 1 000 requêtes de cinq requêtes SQL chacune, une
   toutes les 10 ms. Il faut moins d'une minute :

   ```bash
   VEILLE_SOCKET=/run/veille/events.sock composer bench:latency
   ```

4. Lisez les centiles, en microsecondes, avec [datamash](https://www.gnu.org/software/datamash/) :

   ```bash
   datamash --header-in --sort --group subject median microseconds perc:95 microseconds perc:99 microseconds < requests.tsv
   ```

| Cas | Ce qu'il mesure |
|---|---|
| `benchNothing` | La mesure elle-même. À soustraire des autres cas |
| `benchEncode` | La construction de l'entrée, sans l'envoyer |
| `benchSendOnANewConnection` | La construction et l'envoi, avec une nouvelle connexion à chaque fois, comme PHP-FPM par défaut |
| `benchSendOnTheSameConnection` | La construction et l'envoi sur une connexion ouverte, comme un worker, ou PHP-FPM avec `VEILLE_FPM_PERSISTENT=true` |

Avant de vous fier à un résultat, vérifiez que :

- aucun événement n'a été perdu. Sur l'écran « Activité en direct », « Écrits » doit avoir augmenté de 12 000 (deux cas
  qui envoient, 1 000 requêtes chacun, une entrée et cinq requêtes SQL par requête), et « Perdus » ne doit pas avoir
  bougé ;
- aucune autre machine virtuelle n'a pris de temps processeur. La colonne `st` de `vmstat 1` doit rester à zéro ;
- le résultat est stable. Lancez la mesure dix fois et gardez la médiane de chaque centile.

## Une requête entière

[Callgrind](https://valgrind.org/docs/manual/cl-manual.html) compte les instructions, qui ne dépendent pas de la charge de
la machine. Lancez PHP-FPM sous Callgrind avec et sans le paquet, et comparez le compte pour une requête :

```bash
valgrind --tool=callgrind --dump-after=php_request_shutdown php-fpm8.4 --nodaemonize --force-stderr
```

Lancez-la en root, dans un dossier où le compte de PHP-FPM peut écrire. Callgrind écrit un fichier par requête,
`callgrind.out.<processus>.<numéro>`, dont la ligne `totals` donne le compte. Ignorez le numéro 1 de chaque processus,
qui comprend la compilation du code.

## Laravel for Go

La mesure de `go/` compare une requête avec et sans Veille. `cpu-ns/op` comprend le travail de la goroutine
d'arrière-plan :

```bash
go test -run '^$' -bench . -benchmem -count 10 . | tee requests.txt
```

[benchstat](https://pkg.go.dev/golang.org/x/perf/cmd/benchstat) compare ensuite deux versions de ce fichier.

## Laravel for Rust

Compilez votre application en mode release, puis comparez le temps processeur d'une requête avec et sans Veille : le total
de chaque processus, divisé par le nombre de requêtes qu'affiche `wrk`. `VEILLE_SOCKET=none` désactive le crate. Sous
Linux :

```bash
VEILLE_SOCKET=none target/release/example-app serve --port 8001 & target/release/example-app serve --port 8002 &
sleep 2
for port in 8001 8002; do
  wrk --duration 5s --latency "http://localhost:$port/"
  awk '{total += $1} END {print total}' /proc/$(pgrep --full "port $port")/task/*/schedstat
done
kill %1 %2
```

Le total est en nanosecondes, pour tous les threads du processus. Celui qui se nomme `veille` envoie les événements en
arrière-plan.
