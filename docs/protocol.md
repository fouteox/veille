# Protocol

The [schema and its vectors](../protocol/v1.json) are shared: the tests of the package and those of the program read the same
file. So are the [stacks](../protocol/stacks.json) and what must be [masked](../protocol/masking.json), whatever the language
of the package. The number of bytes that MessagePack gives to an integer or to the length of a text is free.

Until the first stable version, the format may change in any release: the package and the program always go together.

## Package to Veille

The same stream reaches the server of the machine, or the relay that stands beside a distant application: a persistent and
ordered Unix stream. A frame is a MessagePack array, after its length on two bytes in network order (1 to 16,384). Nothing
is acknowledged.

| Type | Frame | What it tells |
|---|---|---|
| 1 | Entry | A request, job, command or scheduled task. Always sent, even when its trace is not kept |
| 2 | Detail | A SQL query or an outgoing request. Sent only when its entry is kept, in the same write |
| 3 | Schedule | A pass of the scheduler, sent before it runs anything: its start, then the name and next date of each task that this machine would run |

| Field | What it holds |
|---|---|
| `trace_id` | Shared by a request and the jobs it dispatches, or by a scheduled task and its command |
| `entry_id` | One for each execution. Links the details to their entry |
| `start_us`, `duration_us` | In microseconds. For a request, from its arrival in the application. The largest duration means "71 minutes or more" |
| `key` | XXH3 hash, on 64 bits, of the whole masked label, before any cut |
| `sample_percent` | The rate that decided to keep the trace: a detail counts for 100 / rate. An entry always counts for one |
| `query_count`, `query_us` | Every query of the entry, sent or not |
| `repeat_max`, `repeat_key`, `repeat_location` | The most repeated query, and the line of the application that repeats it, from five executions |
| `http_count`, `http_us` | Every outgoing request of the entry, and the sum of their durations |
| `status` | HTTP status. For the rest, 200, or 500 for a failure. 599 for an outgoing request without a response. 100 for an error sent on its own: another entry tells how the execution ended |
| `attempt`, `waited_us` | For a job: its attempt from 1, and the time during which a worker could have taken it. Zero when unknown |
| `user` | Fingerprint of the signed-in user, zero when unknown |
| `queue`, `server`, `release` | Queue of the job, machine and version of the application |
| `label` | Route, job, command, masked SQL or host. In an entry, a detail only sends its text the first time. `labels` in the schema has the names that are not from the application |

| Flag | What it means |
|---|---|
| 1 | The trace is kept |
| 2 | Detail |
| 4 | Exception, or logged error. Only then are the class, the message and the stack filled |
| 8 | Some details are missing, beyond a limit |
| 16 | A text is cut |
| 32 | The job goes back to its queue. An error without this flag is final |
| 64 | Scheduled task in the background: only its end is seen |
| 128 | Another entry of the trace already counts this execution |

### Stack

One line for each call, the most recent first: `file:line function`, where the function is the one called from this line. The
first line only has the place of the error, and `caused by: class file:line` may follow for each cause. A path is relative to
the application. The code of a dependency starts with `vendor/`, that of the language is `[internal]`, and a function without
a name ends with `{closure}`. Veille groups the errors by the first line that is from the application.

### Privacy

Masking happens in the application, and it is required from any package that would speak this protocol:

- From a query, only the text without its values. No bound parameter is ever read. A query that cannot be analyzed is
  masked entirely.
- From an error, its class, its message without quoted values, emails, addresses, tokens and long numbers, and its stack
  without any argument.
- From an outgoing request, only the host, and its port when it is unusual.
- From a user, the first eight bytes of an HMAC-SHA256 of the class and identifier, under the key of the application.

### Limits

| Element | Limit | Beyond |
|---|---|---|
| Label, class, message, stack of an entry | 4,096, 255, 1,024 and 8,192 bytes | Cut, flag 16 |
| Queue, server, release, scheduled task | 255 bytes | Cut |
| Label of a detail | 12,288 bytes | Cut, flag 16 |
| Details of an entry | 1,000, and 128 KiB for the whole write | Flag 8. `query_count` stays exact |
| Batch | 1,024 events, 256 KiB before compression | Another batch |

### Losses

The package does not wait, and sends nothing twice: what Veille does not take is lost, and counted. The number of events is
added, on four bytes in network order, to the file `<socket>.lost`, under a shared `flock`. Veille reads and empties this
file every two seconds.

## Relay to server

`POST /v1/batches` over HTTPS, with `Authorization: Bearer <key>` and `Content-Type: application/msgpack`. The body is
compressed with zstd when that makes it shorter, and `Content-Encoding: zstd` then says so.

`[version, sender, sequence, losses, events]`

- **Sender**: a random identity of 64 bits, new at each start of the relay. **Sequence**: grows from 1. Together they name a
  batch.
- **Losses**: a list of `[reason, events lost]`. 1 package, 2 invalid frame, 3 relay full, 4 batch refused. 5, storage, is
  for the server. A number goes from 1 to 2^63 - 1.
- **Events**: the arrays above, without their length.

| Answer | Meaning | What the relay does |
|---|---|---|
| 202 | Admitted in memory, or already received | Sends the next batch |
| 409 | Unknown sender: first batch, or the server restarted | Sends again, in order, every batch that is not stored |
| 400, 413, 415 | Refused for good | Counts the batch as lost |
| Anything else | Unknown result | Sends the same batch again, 100 ms to 5 s later |

The `Veille-Stored` header gives the last sequence written on the disk. The relay keeps each batch until then. With nothing to
send, it asks `GET /v1/batches/{sender}`. After a restart, the server finds this sequence on the disk: no event is stored
twice.
