# Laravel for Go

The package needs Laravel for Go 0.5 or later.

## Install

Start Veille in [Docker](docker.md) or [Kubernetes](kubernetes.md), then add the package to the application:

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
of them, as shown for [Docker](docker.md#an-application-in-a-container) and [Kubernetes](kubernetes.md).

If you already export traces with the `OTEL_*` variables, they still reach your exporter.

## Settings

The package reads the [settings common to all packages](configuration.md#packages) from the environment, with two
differences:

- To stop the package, set `VEILLE_SOCKET=none`. Laravel for Go cannot tell an empty variable from a missing one.
- `VEILLE_RELEASE` defaults to the commit that `go build` writes in the program. An image built without the `.git`
  folder has none, so set it there.
