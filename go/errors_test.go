package veille_test

import (
	"context"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/routing"
	"go.laravel.com/web"
)

func TestAReportedErrorKeepsItsCallsWithoutFailingTheRequest(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			reportRefusal(r)

			return web.NoContent()
		})
	}), nil)
	app.Get("/orders").AssertNoContent()

	request := only(t, app.received(), "request")
	if request.number("status") != 204 || !request.has("exception") || !strings.Contains(request.text("stack"), "reportRefusal") {
		t.Errorf("got %v", request)
	}
}

func reportRefusal(r *web.Request) {
	laravel.Report(r, fmt.Errorf("checkout: %w", &orderRefused{"secret-canary"}))
}

func TestAnErrorIsNotLocatedAtAQueryThatFailedBeforeIt(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			if readMissingTable(r) == nil {
				t.Error("the query did not fail")
			}

			return web.Fail(errors.New("no stock"))
		})
	}), nil)
	app.Get("/orders").AssertStatus(500)

	request := only(t, app.received(), "request")
	if request.text("message") != "no stock" || strings.Contains(request.text("stack"), "readMissingTable") {
		t.Errorf("got %v", request)
	}
}

func TestEarlierErrorsAreSentApartAndALoopIsOneError(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			time.Sleep(time.Millisecond)
			for i := range 100 {
				laravel.Report(r, &orderRefused{strconv.Itoa(i)})
			}

			return web.Fail(errors.New("no stock"))
		})
	}), nil)
	app.Get("/orders").AssertStatus(500)

	requests := entries(app.received(), "request")
	if len(requests) != 2 {
		t.Fatalf("got %d entries, want 2: %v", len(requests), requests)
	}
	last, earlier := requests[0], requests[1]
	if last.text("message") != "no stock" || last.number("status") != 500 || last.has("counted") {
		t.Errorf("got %v", last)
	}
	if earlier.text("exception_class") != "*veille_test.orderRefused" || earlier.number("status") != 100 || !earlier.has("counted") {
		t.Errorf("got %v", earlier)
	}
	if earlier.number("start_us") < last.number("start_us")+1000 || earlier.number("start_us") > last.number("start_us")+last.number("duration_us") {
		t.Errorf("got %v, which is not during %v", earlier, last)
	}
	if earlier.number("trace_id") != last.number("trace_id") || earlier.text("label") != last.text("label") {
		t.Errorf("got %v after %v", earlier, last)
	}
}

func TestALoggedErrorIsKeptUnlessAnotherOneIsReported(t *testing.T) {
	options := routes(func(route *routing.Router) {
		route.Get("/logged", func(r *web.Request) *web.Response {
			for range 3 {
				chargeCard(r)
			}

			return web.NoContent()
		})
		route.Get("/reported", func(r *web.Request) *web.Response {
			chargeCard(r)

			return web.Fail(errors.New("no stock"))
		})
		route.Get("/warned", func(r *web.Request) *web.Response {
			slog.WarnContext(r, "the stock is low")

			return web.NoContent()
		})
	})
	// The level of the logs must not hide an error.
	options.Logger = slog.New(slog.NewTextHandler(io.Discard, &slog.HandlerOptions{Level: slog.LevelError + 1}))
	app := monitor(t, writingTheLogs(t, options), nil)
	app.Get("/logged").AssertNoContent()
	app.Get("/reported").AssertStatus(500)
	app.Get("/warned").AssertNoContent()

	requests := entries(app.received(), "request")
	if len(requests) != 3 {
		t.Fatalf("got %v", requests)
	}
	logged, reported, warned := requests[0], requests[1], requests[2]
	if logged.text("exception_class") != "Log::error" || logged.text("message") != "card ? refused" || logged.number("status") != 204 {
		t.Errorf("got %v", logged)
	}
	if !strings.Contains(strings.SplitN(logged.text("stack"), "\n", 2)[0], "errors_test.go:") || !strings.Contains(logged.text("stack"), "chargeCard") {
		t.Errorf("the stack is %q", logged.text("stack"))
	}
	if reported.text("message") != "no stock" || warned.has("exception") {
		t.Errorf("got %v and %v", reported, warned)
	}
}

// writingTheLogs lets the application write what goes to the default logger, until the end of the test.
func writingTheLogs(tb testing.TB, options laravel.Options) laravel.Options {
	tb.Helper()
	previous := slog.Default()
	tb.Cleanup(func() { slog.SetDefault(previous) })
	options.LogHandler = func(next slog.Handler, _ *config.Env) (slog.Handler, error) {
		slog.SetDefault(slog.New(next))

		return next, nil
	}

	return options
}

func chargeCard(r *web.Request) {
	slog.ErrorContext(r, "card '4242424242424242' refused", slog.String("customer", "secret-canary"))
}

// secret is an error that the application hides from its logs.
type secret struct{ error }

func (secret) LogValue() slog.Value { return slog.StringValue("[hidden]") }

func TestAnErrorReportedInTheBackgroundReadsNothingThatLaravelChanges(t *testing.T) {
	// Only the race detector sees it, with enough requests.
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			r.Background(func(ctx context.Context) error {
				for range 20 {
					laravel.Report(ctx, errors.New("no stock"))
				}

				return nil
			})

			return web.NoContent()
		})
	}), nil)
	var all sync.WaitGroup
	for range 40 {
		all.Go(func() { app.Get("/orders").AssertNoContent() })
	}
	all.Wait()
	if requests := entries(app.received(), "request"); len(requests) < 40 {
		t.Errorf("got %d requests", len(requests))
	}
}

func TestALoggedErrorTellsItsCause(t *testing.T) {
	for want, cause := range map[string]error{
		"import stopped: no such customer: ?": errors.New("no such customer: 'canary'"),
		"import stopped: <nil>":               (*orderRefused)(nil),
		"import stopped":                      secret{errors.New("canary")},
	} {
		options := routes(func(route *routing.Router) {
			route.Get("/orders", func(r *web.Request) *web.Response {
				slog.With("order", 7).WithGroup("import").ErrorContext(r, "import stopped", "file", "secret-canary", "error", cause)

				return web.NoContent()
			})
		})
		app := monitor(t, writingTheLogs(t, options), nil)
		app.Get("/orders").AssertNoContent()

		if request := only(t, app.received(), "request"); request.text("message") != want {
			t.Errorf("the message is %q, want %q", request.text("message"), want)
		}
	}
}

func TestMessagesCanBeMaskedEntirely(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(*web.Request) *web.Response { return web.Fail(errors.New("a customer called Martin")) })
	}), map[string]string{"VEILLE_MASK_MESSAGES": "true"})
	app.Get("/orders").AssertStatus(500)

	if request := only(t, app.received(), "request"); request.text("message") != "[masked]" {
		t.Errorf("the message is %q", request.text("message"))
	}
}
