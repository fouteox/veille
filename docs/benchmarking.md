# Benchmarking

The goal is to add less than 50 µs to a request at the 99th percentile, including the time to send its events. Durations
measured on a shared machine are not reliable: count instructions instead, or use two dedicated machines. This goal has
not been checked on dedicated machines yet.

The two benchmarks of the PHP package use [PHPBench](https://phpbench.readthedocs.io). They measure the code of the
package only, without the cost of the Laravel events that report each query.

## Compare two versions

This measures the usual cost of an entry, in the `mode` column:

```bash
composer bench -- --tag=before
# change the code
composer bench -- --ref=before
```

## Measure on two machines

Run the application on one machine and Veille on the other, with nothing else on either. This is the measurement that
decides whether the goal is met.

1. On the first machine, start Veille and open its relay port, as described for [an application on another
   machine](network.md#an-application-on-another-machine).
2. On the second one, start a relay, then clone this repository and run `composer install`.
3. Run the benchmark. For each case in the table below, it simulates 1,000 requests with five queries each, one every 10
   ms. This takes less than a minute:

   ```bash
   VEILLE_SOCKET=/run/veille/events.sock composer bench:latency
   ```

4. Read the percentiles, in microseconds, with [datamash](https://www.gnu.org/software/datamash/):

   ```bash
   datamash --header-in --sort --group subject median microseconds perc:95 microseconds perc:99 microseconds < requests.tsv
   ```

| Case | What it measures |
|---|---|
| `benchNothing` | The measurement itself. Subtract it from the other cases |
| `benchEncode` | Building the entry, without sending it |
| `benchSendOnANewConnection` | Building and sending, with a new connection each time, as PHP-FPM does by default |
| `benchSendOnTheSameConnection` | Building and sending on an open connection, as a worker does, or PHP-FPM with `VEILLE_FPM_PERSISTENT=true` |

Before you trust a result, check that:

- no event was lost. On the "Live activity" screen, "Written" must have increased by 12,000 (two cases that send, 1,000
  requests each, one entry and five queries per request), and "Lost" must not have changed;
- no other virtual machine took processor time. The `st` column of `vmstat 1` must stay at zero;
- the result is stable. Run the benchmark ten times and keep the median of each percentile.

## A whole request

[Callgrind](https://valgrind.org/docs/manual/cl-manual.html) counts instructions, which do not depend on the load of the
machine. Run PHP-FPM under Callgrind with and without the package, and compare the count for one request:

```bash
valgrind --tool=callgrind --dump-after=php_request_shutdown php-fpm8.4 --nodaemonize --force-stderr
```

Run it as root, in a folder where the account of PHP-FPM can write. Callgrind writes one file for each request,
`callgrind.out.<process>.<number>`, whose `totals` line is the count. Ignore number 1 of each process, which includes
compiling the code.

## Laravel for Go

The benchmark in `go/` compares a request with and without Veille. `cpu-ns/op` includes the work of the background
goroutine:

```bash
go test -run '^$' -bench . -benchmem -count 10 . | tee requests.txt
```

[benchstat](https://pkg.go.dev/golang.org/x/perf/cmd/benchstat) then compares two versions of this file.

## Laravel for Rust

Compile your application in release mode, then compare the CPU time of one request with and without Veille: the total of
each process, divided by the number of requests that `wrk` prints. `VEILLE_SOCKET=none` turns the crate off. On Linux:

```bash
VEILLE_SOCKET=none target/release/example-app serve --port 8001 & target/release/example-app serve --port 8002 &
sleep 2
for port in 8001 8002; do
  wrk --duration 5s --latency "http://localhost:$port/"
  awk '{total += $1} END {print total}' /proc/$(pgrep --full "port $port")/task/*/schedstat
done
kill %1 %2
```

The total is in nanoseconds, for all the threads of the process. The thread named `veille` sends the events in the
background.
