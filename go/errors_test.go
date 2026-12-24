package veille_test

import (
	"errors"
	"fmt"
	"io"
	"log/slog"
	"strconv"
	"strings"
	"testing"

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
	previous := slog.Default()
	defer slog.SetDefault(previous)
	options.LogHandler = func(next slog.Handler, _ *config.Env) (slog.Handler, error) {
		slog.SetDefault(slog.New(next))

		return next, nil
	}
	app := monitor(t, options, nil)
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

func chargeCard(r *web.Request) {
	slog.ErrorContext(r, "card '4242424242424242' refused", slog.String("customer", "secret-canary"))
}

func TestALoggedErrorTellsItsCause(t *testing.T) {
	options := routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			slog.ErrorContext(r, "import stopped", "file", "secret-canary", "error", errors.New("no such customer: 'canary'"))

			return web.NoContent()
		})
	})
	previous := slog.Default()
	defer slog.SetDefault(previous)
	options.LogHandler = func(next slog.Handler, _ *config.Env) (slog.Handler, error) {
		slog.SetDefault(slog.New(next))

		return next, nil
	}
	app := monitor(t, options, nil)
	app.Get("/orders").AssertNoContent()

	if request := only(t, app.received(), "request"); request.text("message") != "import stopped: no such customer: ?" {
		t.Errorf("the message is %q", request.text("message"))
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
