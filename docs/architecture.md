# Architecture

```mermaid
flowchart LR
  accTitle: The path of the events
  accDescr: The package sends the events of the application to Veille through a Unix socket. On another machine, a relay receives them and sends them to Veille over HTTPS. Veille keeps them on its disk and serves the browser.
  subgraph machine [Application machine]
    app[Application + package] -- Unix socket --> veille[Veille]
  end
  subgraph other [Another machine]
    app2[Application + package] -- Unix socket --> relay[Relay]
  end
  relay -- HTTPS --> veille
  veille --> sqlite[(SQLite)]
  browser[Browser] --> veille
```

| Folder | What it holds |
|---|---|
| `src/`, `config/` | The package of Laravel for PHP and Symfony, at the root because Packagist only reads there |
| `go/` | The package of Laravel for Go, a Go module of its own |
| `crates/veille/` | The crate of Laravel for Rust |
| `crates/veille-server/` | Veille itself, in Rust: server, dashboard and relay |
| `crates/veille-protocol/` | The events, their limits and their encoding, shared by the two crates above |
| `dashboard/` | The interface in Svelte, compiled into the program |
| `site/` | The public site, which shows this documentation |
| `protocol/` | The schema of the protocol, and the test vectors that every package must pass |
| `charts/veille/` | The Helm chart |

## The package

Once the response has left, the package masks the SQL, encodes the details and sends everything in one write that does
not wait. It throws nothing, logs nothing and counts what it cannot send.

The first entry of a trace, which is a request, job, command or scheduled task, decides whether the trace is sampled. An
entry that fails or takes more than a second keeps its own details in any case, but not those of the rest of the trace.

The package keeps the last 20 lines of the log in memory, and masks and sends them only if [an error
follows](configuration.md#log-before-an-error). When it sends [the whole log](configuration.md#the-whole-log), it
masks the lines at the end of the entry, or about every second in a long one.

An error is a 5xx response, or an error that the application reports or logs. Veille groups errors by class and by
function of the application. The message can change each time, and the line at each deployment. A failed job, command or
task is also grouped by its name. When PHP runs out of memory or of time, it does not say which calls led there: each
route has its own issue, unless `VEILLE_MASK_MESSAGES` hides why it stopped.

### Symfony

The same Composer package holds a bundle. Laravel and Symfony share the masking, the encoding and the commands: only
`src/Laravel` and `src/Symfony` know a framework, and an application never installs the other one.

The bundle listens to the events of Symfony, adds a middleware to Doctrine DBAL and a handler to each channel of
Monolog, and wraps the client that sends the requests of HttpClient. A message takes its trace along in the context that
Symfony keeps for its serializer, so an application without the package can still read the same queue.

### Laravel for Go

The Go package follows the same rules and passes the same test vectors.

It reads the spans of the framework. Laravel for Go already opens one for each request, job, command, task, query and
outgoing request, so the package installs itself as the tracer provider and forwards every span to the provider that was
configured before.

Laravel for Go masks the SQL first, with the grammar of each database. The package then removes what would split one
query into several: comments, list lengths and parameter names.

A background goroutine masks, encodes and writes the entries. Up to 1,024 of them, or 8 MB, can wait in its queue.
The next ones are counted as lost. The lines of [the whole log](configuration.md#the-whole-log) gather there for 20 ms,
and are lost first, when half of the queue is taken.

### Laravel for Rust

The crate follows the same rules, passes the same test vectors, and shares the encoding of events with Veille.

It reads the spans of the framework through a `tracing` layer, added next to those of the application. The spans do not
contain the text of queries and errors, so the crate gets it from the hooks of Laravel. It adds no middleware: Laravel
for Rust runs faster without any.

A thread masks, encodes and writes. It wakes up at most every 20 ms, because waking it for each request would cost more
than recording the request. Its queue holds 8 MB. Beyond that, entries are counted as lost. The lines of [the
whole log](configuration.md#the-whole-log) are lost first, when half of the queue is taken. When the process stops, the
thread has five seconds to send what remains.

## Veille

Veille stores events in SQLite, with one file per day. It groups the events of each second into one write, or sooner
when there are more than 3,000. Removing an old day means deleting its file, and a damaged one affects only its own day.

The lines of the whole log are kept in compressed blocks of 256 KiB of text. Each block has a [Bloom
filter](https://en.wikipedia.org/wiki/Bloom_filter), which knows its numbers, and the letters of its words three by
three. A search only opens the blocks that may hold what it looks for, the latest first. After 300 ms, Veille answers with
what it found, and the dashboard asks for the rest.

Each application has a folder of its own, with the same files, so no screen or calculation has to separate them. The
first one is in the data folder itself. It also holds what belongs to no application: the losses, and the last batch of
each relay. Veille follows at most 50 applications: any account of the machine can send a new name, and each one takes
about 1 MB of memory, or 4 MB when it is very active, and 11 open files. An application other than the first one
disappears at the first start of Veille after its last hourly total is deleted.

Percentiles come from [DDSketch](https://arxiv.org/abs/1908.10693) sketches, accurate to 1%, computed per minute and
then per hour. Hourly totals are kept for 90 days, whatever the retention of the events.

When a queue is full, the application is not slowed down: the events that do not fit are counted as lost, and the
dashboard shows how many.

A relay sends its events in numbered batches. Veille writes the number in the same transaction as the events, so a batch
sent twice is stored once. When a batch comes from several applications, the first one is written last: only then does
the relay forget the batch. After a few minutes, the applications no longer wait for the one whose files cannot be
written: it alone loses its events, and the dashboard counts them.

If Veille starts as root, it opens the socket and the folders, then switches to an unprivileged user. The dashboard uses
plain HTTP and listens on the local machine by default. Relays connect to a separate port over TLS, with a key that
allows sending events but not reading them.

[Coding assistants](assistants.md) read the address `/mcp` of the dashboard, with a token of their own. They call the
same reads as the dashboard, one at a time, through the official Rust library of the Model Context Protocol.

[Known limits](limits.md) lists what can be lost.
