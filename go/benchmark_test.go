package veille_test

import (
	"context"
	"fmt"
	"io"
	"log/slog"
	"net"
	"net/http"
	"net/http/httptest"
	"strconv"
	"syscall"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/db/sqlite"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	veille "github.com/fouteox/veille/go"
	"github.com/fouteox/veille/go/internal/testsocket"
)

// BenchmarkRequest compares a request without Veille, with it, and with the whole log. The time of an operation is what
// the user waits, and cpu-ns/op adds what the background does.
func BenchmarkRequest(b *testing.B) {
	for _, work := range []struct{ queries, lines int }{{}, {queries: 10}, {lines: 10}} {
		for _, veille := range []string{"none", "default", "logs"} {
			b.Run(fmt.Sprintf("queries=%d/lines=%d/veille=%s", work.queries, work.lines, veille), func(b *testing.B) {
				app := benchmarked(b, work.queries, work.lines, veille)
				request := httptest.NewRequest(http.MethodGet, "http://localhost/api/orders", nil)
				app.ServeHTTP(httptest.NewRecorder(), request)
				before := cpuTime(b)
				for b.Loop() {
					app.ServeHTTP(httptest.NewRecorder(), request)
				}
				b.ReportMetric(float64(cpuTime(b)-before)/float64(b.N), "cpu-ns/op")
			})
		}
	}
}

func benchmarked(b *testing.B, queries, lines int, settings string) *laravel.App {
	b.Helper()
	socket := testsocket.New(b)
	listener, err := net.Listen("unix", socket)
	if err != nil {
		b.Fatal(err)
	}
	b.Cleanup(func() { _ = listener.Close() })
	go func() {
		for {
			conn, err := listener.Accept()
			if err != nil {
				return
			}
			_, _ = io.Copy(io.Discard, conn)
		}
	}()
	options := laravel.Options{
		Drivers: []db.Driver{sqlite.Driver},
		Logger:  slog.New(slog.NewJSONHandler(io.Discard, nil)),
		Env: config.NewEnv(map[string]string{
			"APP_ENV": "production", "APP_KEY": crypt.GenerateKey(crypt.AES256CBC), "APP_URL": "http://localhost",
			"DATABASE_URL": "sqlite::memory:", "SESSION_DRIVER": "cookie", "CACHE_STORE": "memory", "VEILLE_SOCKET": socket,
			"VEILLE_LOGS": strconv.FormatBool(settings == "logs"),
		}),
		Routes: laravel.Routes{API: func(route *routing.Router, _ *config.Config) {
			route.Get("/orders", func(r *web.Request) *web.Response {
				for range queries {
					if _, err := db.Select[int](r, "select 1 where 'reference' = ? and 2 in (1, 2, 3)", "reference"); err != nil {
						return web.Fail(err)
					}
				}

				for i := range lines {
					slog.InfoContext(r, "Order paid by ada@example.test", "id", i, "customer", "Smith")
				}

				return web.NoContent()
			})
		}},
	}
	options = writingTheLogs(b, options)
	if settings != "none" {
		options = veille.Monitor(options)
	}
	app, err := laravel.New(options)
	if err != nil {
		b.Fatal(err)
	}
	b.Cleanup(func() {
		ctx, cancel := context.WithTimeout(context.Background(), time.Second)
		defer cancel()
		_ = app.WaitBackground(ctx)
		_ = app.Close()
	})

	return app
}

func cpuTime(b *testing.B) time.Duration {
	b.Helper()
	var usage syscall.Rusage
	if err := syscall.Getrusage(syscall.RUSAGE_SELF, &usage); err != nil {
		b.Fatal(err)
	}

	return time.Duration(usage.Utime.Nano() + usage.Stime.Nano())
}
