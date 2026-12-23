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

You also need a running Veille: see the [installation
guide](https://github.com/fouteox/veille/blob/main/docs/laravel-go.md). The
[settings](https://github.com/fouteox/veille/blob/main/docs/configuration.md#packages) are all optional.

Veille is an independent project, not affiliated with or endorsed by Laravel. Laravel is a trademark of Laravel
Holdings, Inc.
