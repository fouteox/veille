# Laravel for Go

The package needs Laravel for Go 0.5 or later.

## Install

Start Veille in [Docker](docker.md), in [Kubernetes](kubernetes.md) or [on its own](installation.md#the-program-alone),
then add the package to the application:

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

This covers the web server, the queue workers and the scheduler. If they run in containers, mount `/run/veille` in each
of them, as shown for [Docker](docker.md#with-compose) and [Kubernetes](kubernetes.md).

Build the application again, with its image if it has one. Restart it and open one of its pages: its route appears in
the dashboard within seconds.

Traces that you export with the `OTEL_*` variables still reach your exporter.

## Check the connection

The package logs nothing when it cannot reach Veille. If no route appears, check that Veille runs and that the
application finds `/run/veille/events.sock`, or the socket that you set in `VEILLE_SOCKET`, in its container if it has
one.

## Settings

The package reads the [settings common to all packages](configuration.md#packages), with two differences:

- To turn the package off, set `VEILLE_SOCKET=none`. Laravel for Go cannot tell an empty variable from a missing one.
- `VEILLE_RELEASE` defaults to the commit that `go build` writes in the program. In an image built without the `.git`
  folder or without `git`, such as `golang:alpine`, set it yourself.

## What is not recorded

Besides [what no package records](limits.md#what-no-package-records):

- The line that returned an error, because an error in Go has no stack trace. The issue shows the line that Laravel
  reports, or where the job is declared. A panic, a query and an outgoing request do have their line.
- What uses `net/http` or `database/sql` directly.
- What is logged without the context of the request, job, command or task: use `slog.InfoContext`, not `slog.Info`.
  [The whole log](configuration.md#the-whole-log) has these lines too, but without a link to their request.
- The work of a command that never ends. If it declares `LongRunning`, the spans that it opens with `tracing.Start` are
  recorded.
- How long a job waited after its first attempt. The first wait includes the delay that the application chose, and the
  jobs before it in a chain. After `queue:retry`, it is counted from the first dispatch.
- A deployment command that succeeds, such as `migrate`.

If several scheduled tasks have the same name but not the same schedule, each also takes its own, such as
`reports:send (0 2 * * *)`. Name those that share a schedule too with `.Name()`.
