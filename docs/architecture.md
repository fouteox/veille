# Architecture

```mermaid
flowchart LR
  subgraph machine [Application machine]
    app[Laravel + package] -- Unix socket --> veille[Veille]
  end
  subgraph other [Another machine]
    app2[Laravel + package] -- Unix socket --> relay[Relay]
  end
  relay -- HTTPS --> veille
  veille --> sqlite[(SQLite)]
  browser[Browser] --> veille
```

| Folder | What it holds |
|---|---|
| `src/`, `config/` | The Laravel package, at the root because Packagist only reads there |
| `go/` | The package of Laravel for Go, a Go module of its own |
| `crates/veille/` | The crate of Laravel for Rust |
| `crates/veille-server/` | The program in Rust: server, dashboard and relay |
| `crates/veille-protocol/` | What a monitored application sends: events, limits and encoding, shared by all the Rust code |
| `dashboard/` | The interface in Svelte, compiled into the program |
| `site/` | The public site, which shows this documentation |
| `protocol/` | What the package and the program agree on |
| `charts/veille/` | The Helm chart |

## The package

- **It never disturbs the application.** One write without waiting at the end of the request. No exception, no log, no retry
  worth waiting for. What cannot be sent is counted.
- **It works after the response.** Masking the SQL and encoding the details wait until the client has its answer.
- **Sampling is decided once for a trace**, by its first entry. An entry that fails or lasts more than a second is kept even
  so, but not the details of the rest of its trace. Every entry is counted, whatever the rate.
- **An error is a 5xx status, a reported exception or a `Log::error`.** Veille groups them by class and by function of the
  application, never by message or by line: one changes each time, the other at each deployment.

### Laravel for Go

The Go package follows the same rules, and shares their vectors in `protocol/`.

- **It listens to the spans of the framework.** Laravel for Go already opens one for each request, job, command, task, query
  and outgoing request. The package takes the place of the tracer provider, and passes everything to the one that was there.
- **Laravel masks the SQL first**, with the grammar of each database. The package then removes what Veille does not want in a
  name: comments, lengths of lists, names of parameters.
- **A goroutine sends.** It masks, encodes and writes behind the requests. A thousand entries can wait: beyond, they are
  counted as lost.

### Laravel for Rust

The crate follows the same rules, with the same vectors, and shares the encoding of the events with the program.

- **It listens to the spans of the framework**, with a layer of `tracing` that lives beside those of the application. Queries
  and errors come from the hooks of Laravel, because its spans do not have their text.
- **It adds no middleware.** Laravel runs its own faster when the application adds none.
- **A thread sends.** It masks, finds the names of the calls, encodes and writes. It lets the entries gather for 20 ms,
  because waking it up for each request would cost more than recording it. Its queue holds 8 MB: beyond, the entries are
  counted as lost.
- **What is left goes when the process stops**, within five seconds.

## The program

- **One program, no database to install.** SQLite takes one write per second, in a file per day. Deleting a day is deleting its
  file, and a damaged day does not stop the others.
- **Percentiles come from sketches** ([DDSketch](https://arxiv.org/abs/1908.10693), within 1 %), by minute then by hour. The
  events stay 7 days, the hours 90 days.
- **Everything has a limit.** A full queue does not slow the application: its events are counted as lost, and the dashboard
  says so.
- **Nothing is stored twice.** A batch of a relay has an identity and a sequence, written in the same transaction as its
  events.
- **It gives up its rights.** Root only opens the socket and the folders. The dashboard speaks HTTP on the machine itself, and
  the relays enter by another port, over TLS, with a key that reads nothing.

## Known limits

**What the package cannot see**

- The packages that call cURL themselves, or that choose the handler of Guzzle.
- A job attempt or a command killed by the system. The next attempt is seen.
- What the application does after its response, unless an error is reported there.
- With Octane on Swoole, a request stopped by `max_execution_time` or out of memory, and what `Octane::concurrently()` runs,
  except its errors.
- How long the jobs of a batch waited, nor those dispatched inside a transaction: Laravel may hold them until its end.
- The user of a guard that is not the default one, when the route has no `auth:<guard>` middleware.
- What a queue worker reports between two jobs, such as a Redis that does not answer.
- The visits that receive the page of `php artisan down`.
- That the closures of `Concurrency::run()` belong to a request: they are commands of their own, and their errors come twice.
- The exit code of a command stopped by `exit()`: it counts as a failure.
- An exception that the application reports in its own way, with a `report()` method or `stop()`, unless it makes a request or a
  job fail.
- Beyond ten exceptions in one entry, only the first ten and the last one are sent. Those with the same class and stack count once.
- Of the errors logged without an exception, an entry only sends the first one, and none if it reports an exception.
- The line of a Blade view where an error occurs: only the view is known.
- A value between double quotes in a SQL query written by hand for SQLite reads as a column name, and is not masked. Laravel
  never writes its values this way.

**What the package of Laravel for Go cannot see**

- The line that returned an error, unless it is a panic, a query or an outgoing request: an error of Go does not know its
  calls. The issue then shows the line that Laravel knows, or where the job is declared.
- What uses `net/http` or `database/sql` directly, and what runs with a context that does not come from the request.
- The work of a command that never ends, except in the spans that it opens itself with `tracing.Start`.
- How long a job waited after its first attempt. Its first wait includes the delay that the application chose, and the jobs
  before it in a chain. After `queue:retry`, it is counted from the first dispatch.

**What the crate of Laravel for Rust cannot see**

- Anything on Windows, where the application compiles but records nothing.
- How long a job waited: Laravel does not say it.
- What runs in a task of `tokio::spawn` that does not have the span of its request, given by `.instrument(Span::current())`.
- That a scheduled command belongs to its task: Laravel runs it in another process, so it has a trace of its own.
- The error of a job whose payload cannot be read.
- A failed query that the application handles without reporting its error.
- The time of a query that fails.

**What may be lost**

- Killed, Veille loses the last second of the applications of its machine, or up to four minutes while its disk refuses to
  write. A killed relay loses what it holds in memory.
- Stopped while its disk refuses to write, Veille loses what waits, and only its log says so.
- What an application could not send before the first start of Veille is not counted, nor beyond 262,144 failures in a row.
- On macOS, what an application sends in the instant when Veille stops is lost without being counted.
- On macOS, an entry larger than 8 KiB when PHP does not have the `sockets` extension. Homebrew and Herd include it.
- Losses that the disk refused to store stay in memory until it accepts them again.
- Veille leaves 5 % of its volume free, 1 GiB at most. Below, it keeps running and its dashboard still answers, but it writes
  no more events: after four minutes, they are counted as lost, and its log says why. On a disk that is completely full, it
  does not start until some room is made.
- A clock that is ahead removes the days that seem too old, one every 30 seconds. More than 90 days ahead, it also erases the
  hours and the issues at once.
- When the disk damages the file of a day, that day leaves the dashboard. The file stays in the data folder, with a name that
  ends in `.damaged`.

**What the dashboard does not tell**

- With a sampling rate under 100 %, the 95th percentile of the queries and outgoing requests is too high: slow traces are over
  represented. The totals, the errors and the mean are corrected.
- An entry only shows its most repeated query among the N+1 queries. The others are in its trace.
- The wait of a queue gathers every server.
- The number of different names is not limited. With about a million routes, jobs or queries in a period, or fewer when they
  come back every hour, a list reaches its limit of five seconds and shows an error until they expire. A name that holds a
  variable value, or a local account that sends false events, can cause it.

**Alerts**

- A task that Laravel itself sets aside is not a missed task: a condition, an overlap, another server.
- The error rate counts an entry when it started: that of the jobs longer than five minutes is never announced. Their errors
  are, as issues.
- Veille does not tell that it is stopped itself.

**Deployment**

- One installation follows one application, on a local disk or a block volume, with at most 256 active relays.
