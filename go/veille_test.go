package veille_test

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/routing"
	"go.laravel.com/web"
)

func routes(register func(route *routing.Router)) laravel.Options {
	return laravel.Options{Routes: laravel.Routes{Web: func(route *routing.Router, _ *config.Config) { register(route) }}}
}

func TestARequestIsNamedAfterItsRoute(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders/{order}", func(*web.Request) *web.Response { return web.NoContent() })
	}), nil)
	app.Get("/orders/42").AssertNoContent()
	app.Get("/wp-admin").AssertNotFound()

	requests := entries(app.received(), "request")
	if len(requests) != 2 {
		t.Fatalf("%d requests, want 2", len(requests))
	}
	found, unknown := requests[0], requests[1]
	if found.text("label") != "GET /orders/{order}" || found.number("status") != 204 {
		t.Errorf("got %v", found)
	}
	if unknown.text("label") != "HTTP (unmatched route)" || unknown.number("status") != 404 {
		t.Errorf("got %v", unknown)
	}
	for _, request := range requests {
		if request.text("server") != "web-1" || request.text("release") != "4f1c2a9" || request.number("sample_percent") != 100 {
			t.Errorf("got %v", request)
		}
		if request.number("attempt") != 0 || request.number("duration_us") == 0 {
			t.Errorf("got %v", request)
		}
	}
	if found.number("trace_id") == unknown.number("trace_id") {
		t.Error("two requests share a trace")
	}
}

func TestAnApplicationSaysItsName(t *testing.T) {
	for want, settings := range map[string]map[string]string{
		"Shop":           {"APP_NAME": "Shop"},
		"Shop (staging)": {"APP_NAME": "Shop", "VEILLE_APP_NAME": "Shop (staging)"},
	} {
		t.Run(want, func(t *testing.T) {
			app := monitor(t, laravel.Options{}, settings)

			for _, event := range app.received() {
				if event.text("application") != want {
					t.Errorf("got %v", event)
				}
			}
		})
	}
}

func TestQueriesAreMaskedAndTheMostRepeatedOneIsLocated(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			for range 6 {
				if _, err := db.Table("orders").Where("reference", "=", "secret-canary").Count(r); err != nil {
					return web.Fail(err)
				}
			}
			err := db.Transaction(r, func(ctx context.Context) error {
				_, err := db.Exec(ctx, "insert into orders (reference) values ('secret-canary')")

				return err
			})
			if err != nil {
				return web.Fail(err)
			}

			return web.NoContent()
		})
	}), nil)
	before := uint64(time.Now().UnixMicro())
	app.Get("/orders").AssertNoContent()
	after := uint64(time.Now().UnixMicro())

	frames := app.received()
	request := only(t, frames, "request")
	queries := entries(frames, "query")
	if request.number("query_count") != 7 || len(queries) != 7 || request.number("query_us") == 0 {
		t.Fatalf("got %v with %d queries, want 7", request, len(queries))
	}
	if request.number("repeat_max") != 6 || request.number("repeat_key") != queries[0].number("key") {
		t.Errorf("got %v", request)
	}
	if !strings.HasPrefix(request.text("repeat_location"), "veille_test.go:") {
		t.Errorf("the repeated query comes from %q", request.text("repeat_location"))
	}
	if queries[0].text("label") == "" || queries[1].text("label") != "" {
		t.Error("a label must be sent once")
	}
	if request.number("start_us") < before || request.number("start_us")+request.number("duration_us") > after {
		t.Errorf("got %v, between %d and %d", request, before, after)
	}
	start, total := request.number("start_us"), uint64(0)
	for _, query := range queries {
		if query.number("start_us") < start || query.number("start_us") > after {
			t.Errorf("got %v after %d", query, start)
		}
		start = query.number("start_us")
		total += query.number("duration_us")
		if strings.Contains(query.text("label"), "canary") || query.number("entry_id") != request.number("entry_id") {
			t.Errorf("got %v", query)
		}
		if query.number("status") != 200 || !query.has("detail") {
			t.Errorf("got %v", query)
		}
	}
	// Each duration of a query loses less than a microsecond.
	if sum := request.number("query_us"); sum < total || sum > total+7 {
		t.Errorf("%d µs of queries, want %d", sum, total)
	}
	if request.has("missing_details") {
		t.Error("no detail is missing")
	}
}

func TestAValueAfterABackslashIsMasked(t *testing.T) {
	heard := []string{}
	options := routes(func(route *routing.Router) {
		route.Get("/files", func(r *web.Request) *web.Response {
			for _, query := range []string{
				"select 1",
				// The backslash ends the string, but Laravel reads the quote after it as a part of the string.
				`select 'C:\' || ' secret-canary ' -- '`,
				`select 'C:\', ' secret-canary -- '`,
			} {
				if _, err := db.Exec(r, query); err != nil {
					return web.Fail(err)
				}
			}

			// Laravel announces only the queries that succeed.
			_, err := db.Exec(r, `insert into missing select 'C:\' || ' secret-canary ' -- '`)

			return web.Fail(err)
		})
	})
	options.QueryListener = func(_ context.Context, q db.ExecutedQuery) { heard = append(heard, q.SQL) }
	app := monitor(t, options, nil)

	app.Get("/files").AssertInternalServerError()

	queries := []string{}
	for _, query := range entries(app.received(), "query") {
		queries = append(queries, query.text("label"))
	}
	// A label is sent once.
	if want := []string{"select ?", "[masked SQL]", "", ""}; !slices.Equal(queries, want) {
		t.Errorf("got %q, want %q", queries, want)
	}
	if !slices.Contains(heard, "select 1") {
		t.Errorf("the listener of the application only heard of %q", heard)
	}
}

func TestAStatusThatHTTPDoesNotDefineIsAFailure(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) { w.WriteHeader(999) }))
	defer server.Close()
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/call", func(r *web.Request) *web.Response {
			_, _ = httpclient.Get(r, server.URL)

			return web.NoContent()
		})
	}), nil)
	app.Get("/call").AssertNoContent()

	if call := only(t, app.received(), "http"); call.number("status") != 500 {
		t.Errorf("got %v", call)
	}
}

func TestAFailedQueryThatLaravelReadsWellIsShown(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/files", func(r *web.Request) *web.Response {
			_, err := db.Exec(r, "insert into missing values (1)")

			return web.Fail(err)
		})
	}), nil)
	app.Get("/files").AssertInternalServerError()

	if query := only(t, app.received(), "query"); query.text("label") != "insert into missing values (?)" {
		t.Errorf("got %v", query)
	}
}

func TestAnOutgoingRequestShowsItsHostOnlyAndGetsNoHeader(t *testing.T) {
	var headers http.Header
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		headers = r.Header.Clone()
		w.WriteHeader(http.StatusTeapot)
	}))
	defer server.Close()
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/call", func(r *web.Request) *web.Response {
			_, _ = httpclient.Get(r, server.URL+"/customers/secret-canary?token=canary")
			_, _ = httpclient.Get(r, "http://127.0.0.1:1/")

			return web.NoContent()
		})
	}), nil)
	app.Get("/call").AssertNoContent()

	frames := app.received()
	request := only(t, frames, "request")
	calls := entries(frames, "http")
	if request.number("http_count") != 2 || len(calls) != 2 {
		t.Fatalf("got %v with %v", request, calls)
	}
	if sum, total := request.number("http_us"), calls[0].number("duration_us")+calls[1].number("duration_us"); total == 0 || sum < total || sum > total+2 {
		t.Errorf("%d µs of outgoing requests, want %d", sum, total)
	}
	if calls[0].number("status") != http.StatusTeapot || calls[1].number("status") != 599 {
		t.Errorf("got %v", calls)
	}
	if strings.Contains(calls[0].text("label"), "canary") || calls[0].text("label") == "" {
		t.Errorf("got %v", calls[0])
	}
	for _, name := range []string{"Traceparent", "Tracestate"} {
		if headers.Get(name) != "" {
			t.Errorf("%s: %s", name, headers.Get(name))
		}
	}
}

type orderRefused struct{ reference string }

func (e *orderRefused) Error() string { return "order '" + e.reference + "' refused" }

func TestAReturnedErrorHasItsTypeAndTheLineThatFailed(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(*web.Request) *web.Response {
			return web.Fail(&orderRefused{"secret-canary"})
		})
	}), nil)
	app.Get("/orders").AssertStatus(500)

	request := only(t, app.received(), "request")
	if request.number("status") != 500 || !request.has("exception") || request.text("exception_class") != "*veille_test.orderRefused" {
		t.Errorf("got %v", request)
	}
	if request.text("message") != "order ? refused" {
		t.Errorf("the message is %q", request.text("message"))
	}
	if !strings.HasPrefix(request.text("stack"), "veille_test.go:") {
		t.Errorf("the stack is %q", request.text("stack"))
	}
}

func TestAPanicAndAFailedQueryKeepTheirCalls(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/panic", func(*web.Request) *web.Response {
			refuseOrder()

			return nil
		})
		route.Get("/query", func(r *web.Request) *web.Response {
			return web.Fail(readMissingTable(r))
		})
	}), nil)
	app.Get("/panic").AssertStatus(500)
	app.Get("/query").AssertStatus(500)

	requests := entries(app.received(), "request")
	if len(requests) != 2 {
		t.Fatalf("got %v", requests)
	}
	for i, function := range []string{"refuseOrder", "readMissingTable"} {
		if !strings.Contains(requests[i].text("stack"), function) {
			t.Errorf("the stack is %q, want %s in it", requests[i].text("stack"), function)
		}
		if strings.Contains(requests[i].text("message"), "canary") {
			t.Errorf("the message is %q", requests[i].text("message"))
		}
	}
}

func refuseOrder() { panic(errors.New("no such order: 'secret-canary'")) }

func readMissingTable(ctx context.Context) error {
	_, err := db.Table("missing").Where("reference", "=", "secret-canary").Count(ctx)

	return err
}

func TestNothingIsRecordedInTestsUnlessAskedNorWithoutASocket(t *testing.T) {
	// Laravel takes an empty variable for a missing one.
	for _, socket := range []string{"none", ""} {
		app := monitor(t, laravel.Options{}, map[string]string{"VEILLE_SOCKET": socket})

		if tracer := app.provider.Tracer("go.laravel.com"); tracer != nil {
			t.Errorf("with the socket %q, Veille asks for the spans", socket)
		}
		if frames := app.received(); len(frames) != 0 {
			t.Errorf("with the socket %q, got %v", socket, frames)
		}
	}
}
