# Known limits

The pages of [Laravel for PHP](laravel.md#what-is-not-recorded), [Laravel for Go](laravel-go.md#what-is-not-recorded)
and [Laravel for Rust](laravel-rust.md#what-is-not-recorded) say what each package does not record.

## What no package records

- What runs after the response, except its errors.
- An error logged after the first one, or in addition to a reported error.
- In a request, job, command or scheduled task with more than ten errors, those between the tenth and the last. Laravel
  for PHP counts errors with the same class and stack trace once.

## Capacity

One Veille monitors at most 50 applications, with at most 256 active relays. Its data needs a local disk or a block
volume. The lost events are counted for all the applications together.

## Lost events

- If Veille is killed, the last second of events is lost, or up to four minutes if its disk was refusing writes. A relay
  that is killed loses what it holds in memory.
- Some losses are not counted: before the first start of Veille, after 262,144 failures in a row and, on macOS, at the
  moment when Veille stops.
- Veille stops writing events when less than 5% of its volume is free, or less than 1 GiB on a large one. The dashboard
  still answers. If the disk is completely full, Veille does not start.
- If the clock of the machine is ahead, Veille deletes the days that look too old, one every 30 seconds. Beyond 90 days,
  it also deletes the hourly totals and the issues.
- If the file of a day is damaged, the traces and errors of this day disappear from the dashboard. Its hourly totals and
  its issues remain. The file stays in the data folder, and its name ends in `.damaged`.

## Dashboard

- It needs a browser from May 2024 or later.
- With a sampling rate below 100%, the p95 of queries and outgoing requests (95% are faster) is too high, because slow
  traces are always kept. The totals, the errors and the means are corrected.
- The wait of a queue covers all servers together.
- With too many different routes, jobs or queries, a list takes over five seconds and shows an error until they expire.
  This happens when names contain a variable value.
