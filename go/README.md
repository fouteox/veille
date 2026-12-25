# Veille for Laravel for Go

This package sends the requests, jobs, commands and scheduled tasks of a [Laravel for
Go](https://github.com/laravel/go-framework) application to [Veille](https://github.com/fouteox/veille), a self-hosted
monitoring tool. Queries, outgoing requests and errors are included, linked by trace.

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

The package sends from a goroutine of its own, and no request waits for it. SQL values are masked before they leave the
process. A name without quotes in an error message, or in the lines of the log before it, is not:
`VEILLE_MASK_MESSAGES=true` masks the whole message and sends no line.

You also need a running Veille: see the [installation guide](https://veille.fadogen.app/docs/laravel-go/). The
[settings](https://veille.fadogen.app/docs/configuration/#packages) are all optional.

Veille is an independent project, not affiliated with or endorsed by Laravel. Laravel is a trademark of Laravel
Holdings, Inc.
