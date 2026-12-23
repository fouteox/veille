# Veille for Laravel for Go

Shows in [Veille](https://github.com/fouteox/veille) what a [Laravel for Go](https://github.com/laravel/go-framework) application does: its
requests, jobs, commands and scheduled tasks, with their queries, outgoing requests and errors, linked by trace.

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

[Installation](https://github.com/fouteox/veille/blob/main/docs/installation.md#laravel-for-go) starts Veille itself, and
[Configuration](https://github.com/fouteox/veille/blob/main/docs/configuration.md#laravel-for-go) lists the settings.
None is required.

Veille is an independent project, neither affiliated with Laravel nor approved by it. Laravel is a trademark of Laravel
Holdings, Inc.
