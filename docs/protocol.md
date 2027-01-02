# Protocol

The [schema](../protocol/v1.json) contains the format and its test vectors. The tests of Veille and of every package
read this file, along with the expected [stack traces](../protocol/stacks.json) and [masking](../protocol/masking.json).
Integers and string lengths may use any MessagePack width.

Until the first stable version, the format may change in any release. Veille reads what older packages and relays send,
back to version 0.2.0. From version 0.9, it also reads what a newer package sends, without what it [does not know
yet](#what-a-later-version-adds). It is still better to update Veille first, then its relays, then the packages.

## Package to Veille

The package connects to a Unix stream socket, opened by Veille or by a relay. It may keep the connection open: Veille
closes it after 60 seconds of silence, or after 5 seconds if nothing was ever sent. Each frame is a MessagePack array
preceded by its length, from 1 to 16,384, as two bytes in network order. Nothing is acknowledged.

| Type | Frame | Contents |
|---|---|---|
| 1 | Entry | A request, job, command or scheduled task. Always sent, even if its trace is not kept |
| 2 | Detail | A SQL query, an outgoing request, or a line of the log. Sent only if its entry is kept, in the same write, except a line of [the whole log](#the-whole-log) |
| 3 | Schedule | Sent by each run of the scheduler before it starts any task: the start time, then the name and next run date of each task that can run on this machine |
| 4 | Application | The name of the application that sends the next frames of this connection, until another name. Optional |

Send the name before the first entry of a connection. Entries without a name go to the first application of the
installation, as do those of the packages up to version 0.2.0, which have no name to send.

| Field | Contents |
|---|---|
| `application` | One line, exactly as the dashboard shows it. Another name is another application |
| `trace_id` | Shared by a request and the jobs it dispatches, or by a scheduled task and its command |
| `entry_id` | Unique to each entry. Details carry the `entry_id` of their entry |
| `start_us`, `duration_us` | Microseconds. For a request, counted from its arrival in the application. The maximum duration means "71 minutes or more" |
| `key` | 64-bit XXH3 hash of the full masked label, before truncation |
| `sample_percent` | Rate at which the trace was kept, 100 after an error or a slow entry. A detail counts for 100 / rate, an entry always for one |
| `query_count`, `query_us` | Number and total duration of all queries of the entry, including those that were not sent |
| `repeat_max`, `repeat_key`, `repeat_location` | The most repeated query: how many times, its key and, from five times, the line of the application that repeats it |
| `http_count`, `http_us` | Number and total duration of all outgoing requests of the entry |
| `status` | HTTP status. Other entries use 200 for success and 500 for failure. 599 means an outgoing request got no response. 100 means an error sent on its own, while another entry gives the result. For a line of the log, its level: those of Laravel are under `levels` in the schema, and another number has the name of the closest one below |
| `attempt`, `waited_us` | For a job, the attempt number from 1, and how long the job was available before a worker took it, 0 if unknown. Both are 0 for any other entry |
| `user` | Fingerprint of the signed-in user, 0 if unknown |
| `queue`, `server`, `release` | Queue of the job, name of the machine, version of the application |
| `label` | Route, job, command, scheduled task, masked SQL, host or text of the log. Within an entry, details of the same kind with the same key send the text only once. The labels that Veille defines itself are under `labels` in the schema |

| Flag | Meaning |
|---|---|
| 1 | The trace is kept |
| 2 | This is a detail |
| 4 | An exception or a logged error. The class, message and stack trace are filled only with this flag |
| 8 | Some details are missing because a limit was reached |
| 16 | A text was truncated |
| 32 | The job goes back to its queue. Without this flag, an error is final |
| 64 | Scheduled task running in the background. Only its end is recorded |
| 128 | Another entry of the trace already counts this execution |

### Rules of a frame

Veille refuses a frame that breaks one of these rules, and counts it as lost:

- `trace_id`, `entry_id` and `key` are never 0, and the label of an entry, or of a line of the whole log, is never
  empty.
- A text holds no control character, except the line breaks of the stack trace.
- The class, message and stack trace are empty without flag 4.
- `sample_percent` is 100 for an entry with a status of 500 or more, or with flag 4. At 100, flag 1 is set. At 0, it is
  not.
- A job has an attempt of 1 or more. Only a job has an attempt, a waiting time, a queue or flag 32, and only a scheduled
  task has flag 64.
- `repeat_max` is at most `query_count`. When it is 0, `repeat_key` is 0 and `repeat_location` is empty.
- A detail has flags 1 and 2, and no other than 16.

### What a later version adds

A later version may add fields at the end of an entry, a detail or a schedule. Veille and its relays ignore those that
they do not know, and a relay passes them on. They refuse a frame, and count it alone as lost, when its type, its kind
or the version at its start is unknown, or when its arrays are nested more than eight deep.

### Stack trace

One line per call, most recent first, in the form `file:line function`. The function is the one called from that line.
The first line contains only the location of the error, and a line `caused by: class file:line` may follow for each
cause. Paths are relative to the application. Those of dependencies start with `vendor/`, those of any other file
outside the application with `[external]/`, and those of the language are written `[internal]`. The name of a closure
ends with `{closure}`. Veille groups errors by the first line that belongs to the application.

### The whole log

The lines that precede an error are details of kind `log`. When the application asks for its whole log, each line is also
sent as a detail of kind `line`, always with its text, and with the same start time: Veille then shows it once. It may
leave before its entry, or without any: the lines written outside an entry share a `trace_id` and an `entry_id` of their
own. It is sent whatever the sampling, with a `sample_percent` of 100.

### Privacy

Every package that implements this protocol must mask data before it leaves the application:

- The SQL of a query is sent without its values. Bound parameters are not read at all. If a query cannot be parsed, it
  is masked entirely.
- An error is sent with its class, its message and its stack trace. Quoted values, emails, IP addresses, tokens, long
  numbers and everything after the host in a URL are masked in the message, and the stack trace has no arguments. The
  name of a class, a constant, a property, a table or a column may stay, where a known message of the language or of the
  database puts one.
- A line of the log that precedes an error is masked like the message of an error. The data that comes with it is not
  read, except the error that it holds. When an error happens again in the same entry, its lines are those that precede
  its last occurrence. In PHP, the same exception reported again is not a new occurrence.
- A line of the whole log keeps its numbers up to eight digits, except after a word that announces a secret, a phone or a
  card. The data that comes with it follows its text as `name=value`, and any text in it becomes `?`.
- For an outgoing request, only the host is sent, with its port when it is unusual (never in Rust). A part of the host
  that looks like an account number or a token becomes `*`.
- For a user, only the first eight bytes of an HMAC-SHA256 of its type and its identifier are sent (in Go, of its
  identifier only), signed with the key of the application.

In a SQL query written by hand for SQLite, a value between double quotes may read as a column name, and is then not
masked. Laravel and Doctrine never write their values this way.

### Limits

| Element | Limit | If exceeded |
|---|---|---|
| Label of an entry | 4,096 bytes | Truncated, flag 16 |
| Exception class | 255 bytes | Truncated, flag 16 |
| Message | 1,024 bytes | Truncated, flag 16 |
| Stack trace | 8,192 bytes | The calls of the dependencies are removed first, and `[12 frames omitted]` takes their place. Flag 16 means that a line of the application is missing |
| Tasks of a schedule | 16,384 bytes in all | Not watched |
| Application, queue, server, release, scheduled task, `repeat_location` | 255 bytes | Truncated |
| Label of a detail | 12,288 bytes | Truncated, flag 16 |
| Details of an entry | 1,000 details, and 128 KiB for the whole write | The rest is dropped, flag 8. `query_count` stays exact |
| Lines of the log | The last 20 before each error, and 1,024 bytes each | The older ones are not sent. A long line is truncated, flag 16 |
| Line of the whole log | 1,024 bytes, with its data | Truncated, flag 16 |
| Batch | 1,024 events, and 256 KiB before compression | A new batch starts |

### Losses

The package does not wait for Veille and does not send an event twice. If a write fails, the events are lost. The
package then appends their number to the file `<socket>.lost`, as four bytes in network order, while holding a shared
`flock`. Veille reads and empties this file every two seconds.

## Relay to server

`POST /v1/batches` over HTTPS, with `Authorization: Bearer <key>` and `Content-Type: application/msgpack`. If zstd makes
the body smaller, it is compressed and sent with `Content-Encoding: zstd`.

`[version, sender, sequence, losses, events]`

- **Sender**: a random 64-bit identifier, new each time the relay starts.
- **Sequence**: starts at 1 and increases with each batch. Sender and sequence identify a batch.
- **Losses**: a list of `[reason, number of events]`. The reasons are 1 for the package, 2 for an invalid frame, 3 for a
  full relay and 4 for a refused batch, or for the events of an application beyond the first 50. Reason 5, storage, is
  used by the server only. The number of events is between 1 and 2^63 - 1.
- **Events**: the arrays described above, without their length prefix. A name applies to the next events of the batch.
  It counts among the 1,024 events. A name that the server cannot read refuses the whole batch.

| Response | Meaning | What the relay does |
|---|---|---|
| 202 | Accepted in memory, or already received | Sends the next batch |
| 409 | Unknown sender: this is its first batch, or the server has restarted | Resends every batch that is not stored, in order |
| 400, 413, 415 | Permanently refused | Counts the batch as lost |
| Anything else | Unknown result | Sends the same batch again after 100 ms to 5 s. Without any answer, it sends every batch that is not stored |

The `Veille-Stored` header contains the sequence of the last batch written to disk. The relay keeps a batch until this
header confirms it, for five minutes at most and within 32 MiB. Beyond that, its events are lost, with reason 3. If the
relay has nothing left to send but some batches are not confirmed yet, it asks with `GET /v1/batches/{sender}` every two
seconds. After a restart, the server reads the last sequence from disk, so no event is stored twice.
