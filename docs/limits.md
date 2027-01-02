# Known limits

The pages of [Laravel for PHP](laravel.md#what-is-not-recorded), [Laravel for Go](laravel-go.md#what-is-not-recorded),
[Laravel for Rust](laravel-rust.md#what-is-not-recorded) and [Symfony](symfony.md#what-is-not-recorded) say what each
package does not record.

## What no package records

- Mails, notifications, the cache and Redis. A mail or a notification sent through a queue is only seen as a job.
- What runs after the response, except its errors.
- An error logged after the first one, or in addition to a reported error.
- The log of the application, except [its last lines before an error](configuration.md#log-before-an-error). You can ask
  for [all of it](configuration.md#the-whole-log).
- In a request, job, command or scheduled task with more than ten errors, those between the tenth and the last. Errors
  with the same class and stack trace count once.

## Capacity

- One Veille monitors at most 50 applications: [remove one](maintenance.md#uninstall) to make room. It accepts at most
  256 active relays.
- Its data needs a local disk or a block volume, with about 100 MB for each million events. A request with ten queries
  makes eleven events. An error that comes with 20 lines of the log makes 21, and takes about 3.5 KB when these lines
  are all different.

## Lost events

- If Veille is killed, the last second of events is lost, or up to four minutes if its disk was refusing writes. A relay
  that is killed loses what it holds in memory.
- The losses are counted for all the applications together. Some are not counted: when Veille is killed, before its
  first start, after 262,144 failures in a row, when the disk is completely full and, on macOS, at the moment when
  Veille stops.
- Veille stops writing events when less than 5% of its volume is free, or less than 1 GiB on a large one. The dashboard
  still answers. If its own data takes the room, lower `VEILLE_RETENTION_DAYS` and restart Veille. If the disk is
  completely full, Veille does not start: free some space first.
- [The whole log](configuration.md#the-whole-log) gives way to the rest: Veille refuses its lines when less than 25% of
  its volume is free, or less than 5 GiB on a large one, and when they arrive faster than it can write them. The lines
  that it already has stay until their day expires: if it often refuses new ones, lower `VEILLE_RETENTION_DAYS` or give
  it a larger volume. A relay refuses them when half of its memory is taken.
- If the clock of the machine is ahead, Veille deletes the days that look too old, one every 30 seconds. Beyond 90 days,
  it also deletes the hourly totals and the issues.
- If the file of a day is damaged, the traces and errors of this day disappear from the dashboard. Its hourly totals and
  its issues remain. The file stays in the data folder, and its name ends in `.damaged`: delete it yourself.
- If a `veille.db` file is damaged, Veille does not start, and its error says which one. Stop it, then
  [restore a backup](maintenance.md#back-up). Without a backup, move the damaged files out of the data folder. With
  Docker, this takes [another image](maintenance.md#uninstall).
  - `./veille.db` is that of the first application, often the only one. Move this file, with `veille.db-wal` and
    `veille.db-shm` if they exist, and nothing else. Veille draws the issues and the hourly totals again from the days
    that `VEILLE_RETENTION_DAYS` keeps. The older ones are lost, and so are your choices on the issues: the issues of
    the last 24 hours send their alert again, even those that you ignored.
  - `./applications/<number>` is another application. Move this whole folder: the application starts again without its
    history.

## Dashboard

- It needs a browser from May 2024 or later.
- A trace shows its first 2,000 events. Beyond, it first leaves out the lines of the log of a lower level than a
  warning, which the Log screen also has.
- The Log screen searches a number as a whole: `290` does not find `290255`. It ignores the case, but not the accents.
- With a sampling rate below 100%, the p95 of queries and outgoing requests (95% are faster) is too high, because slow
  traces are always kept. The totals, the errors and the means are corrected.
- A p95 is accurate to 1%: a route whose p95 is between 1 and 1.01 seconds may not become an issue.
- A package measures 71 minutes at most. A job, command or task that takes longer shows "1h 11m or more". The means, the
  p95 and the totals count it for 71 minutes, without saying so.
- The wait of a queue covers all servers together.
- With too many different routes, jobs or queries, a list takes over five seconds and shows an error until they expire.
  This happens when names contain a variable value.
