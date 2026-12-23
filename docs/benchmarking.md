# Benchmarking

The goal: less than 50 µs added to a request at the 99th percentile, sending included. On a shared machine, durations prove
nothing: compare instructions, or use two dedicated machines.

Both benchmarks use [PHPBench](https://phpbench.readthedocs.io), and measure what the package does of itself: the events of
Laravel that bring its queries are not included.

## Compare two versions

The mean cost of an entry, on any machine:

```bash
composer bench -- --tag=before
# change the code
composer bench -- --ref=before
```

## Measure on two machines

The application on one machine, Veille on the other, and nothing else on either: this is what the goal is judged on.

1. On the machine of Veille, start it and open the port of its relays, as for
   [any other machine](installation.md#an-application-on-another-machine).
2. On the machine of the application, start a relay, then clone this repository and run `composer install`.
3. Send 1,000 requests of five queries in each case, one every 10 ms. This takes less than a minute:

   ```bash
   VEILLE_SOCKET=/run/veille/events.sock composer bench:latency
   ```

4. Read the percentiles, in microseconds, with [datamash](https://www.gnu.org/software/datamash/):

   ```bash
   datamash --header-in --sort --group subject median microseconds perc:95 microseconds perc:99 microseconds < requests.tsv
   ```

| Case | What it measures |
|---|---|
| `benchNothing` | What the measurement costs, to subtract from the others |
| `benchEncode` | The entry, without sending it |
| `benchSendOnANewConnection` | As PHP-FPM does by default |
| `benchSendOnTheSameConnection` | As a worker does, or PHP-FPM with `VEILLE_FPM_PERSISTENT=true` |

A run only counts when:

- **no event is missing.** The live screen of the dashboard gains 12,000 stored events, and no loss;
- **no processor time was stolen** by a neighbor: the `st` column of `vmstat 1` stays at zero;
- **it repeats.** Run it ten times, and keep the median of each percentile.

## A whole request

[Callgrind](https://valgrind.org/docs/manual/cl-manual.html) counts instructions, which do not depend on the load of the
machine. Run PHP-FPM under it with and without the package, and compare the count of one request:

```bash
valgrind --tool=callgrind --dump-after=php_request_shutdown php-fpm8.4 --nodaemonize --force-stderr
```

## Laravel for Go

In `go/`, a benchmark compares a request with and without Veille. `cpu-ns/op` counts what the background does too:

```bash
go test -run '^$' -bench . -benchmem -count 10 . | tee requests.txt
```

[benchstat](https://pkg.go.dev/golang.org/x/perf/cmd/benchstat) then compares two versions of this file.

## Laravel for Rust

Compile your application in release mode, then compare the processor time that it takes for the same requests with and without
Veille. `VEILLE_SOCKET=none` stops the crate:

```bash
VEILLE_SOCKET=none target/release/app serve --port 8001 & target/release/app serve --port 8002 &
wrk --duration 5s --latency http://localhost:8001/
wrk --duration 5s --latency http://localhost:8002/
grep --text '' /proc/$(pgrep --full 'port 8002')/task/*/schedstat
```

The first number of each line is the time that a thread spent on the processor, in nanoseconds. The thread `veille` works
behind the requests.
