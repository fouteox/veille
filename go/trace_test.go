package veille_test

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/auth"
	"go.laravel.com/config"
	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/routing"
	"go.laravel.com/schedule"
	"go.laravel.com/tracing"
	"go.laravel.com/web"
	"go.opentelemetry.io/otel"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/codes"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"
	"go.opentelemetry.io/otel/trace"
	"go.opentelemetry.io/otel/trace/noop"

	"github.com/fouteox/veille/go/internal/testsocket"
)

type customer struct{ id string }

func (c customer) AuthIdentifier() string  { return c.id }
func (customer) AuthPassword() string      { return "" }
func (customer) AuthRememberToken() string { return "" }

func TestTheUserIsAFingerprintThatFollowsTheJobs(t *testing.T) {
	app := monitor(t, dispatching(sendInvoice{}), nil)
	app.ActingAs(&customer{"7"}).Get("/orders").AssertNoContent()
	app.ActingAs(&customer{"7"}).Get("/orders").AssertNoContent()
	app.ActingAs(&customer{"8"}).Get("/orders").AssertNoContent()
	app.Get("/orders").AssertNoContent()
	app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()

	frames := app.received()
	var users []uint64
	for _, request := range entries(frames, "request") {
		users = append(users, request.number("user"))
	}
	if len(users) != 4 || users[0] != users[1] || users[0] == users[2] || users[0] <= 1<<16 || users[3] != 0 {
		t.Errorf("got %v", users)
	}
	for i, job := range entries(frames, "job") {
		if job.number("user") != users[i] {
			t.Errorf("job %d is for %d, want %d", i, job.number("user"), users[i])
		}
	}
}

func TestSamplingKeepsTheErrorsAndCountsTheRest(t *testing.T) {
	count := func(status int) web.Handler {
		return func(r *web.Request) *web.Response {
			if _, err := db.Table("orders").Count(r); err != nil {
				return web.Fail(err)
			}

			return web.Abort(status)
		}
	}
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/light", count(404))
		route.Get("/failed", count(503))
	}), map[string]string{"VEILLE_SAMPLE_PERCENT": "0"})
	app.Get("/light").AssertNotFound()
	app.Get("/failed").AssertStatus(503)

	frames := app.received()
	requests := entries(frames, "request")
	if len(requests) != 2 || len(entries(frames, "query")) != 1 {
		t.Fatalf("got %v", frames)
	}
	if light := requests[0]; light.has("kept") || light.number("sample_percent") != 0 || light.number("query_count") != 1 || light.has("missing_details") {
		t.Errorf("got %v", light)
	}
	if failed := requests[1]; !failed.has("kept") || failed.number("sample_percent") != 100 {
		t.Errorf("got %v", failed)
	}
}

func TestACommandStartedByATaskBelongsToIt(t *testing.T) {
	file := filepath.Join(t.TempDir(), "trace")
	app := monitor(t, laravel.Options{
		Commands: []laravel.Command{&importOrders{}},
		Schedule: func(_ context.Context, s *schedule.Schedule) {
			s.Shell(`printf '%s\n%s' "$TRACEPARENT" "$TRACESTATE" > ` + file).Name("import").EveryMinute()
		},
	}, nil)
	app.Command("schedule:run").AssertSuccessful()
	contents, err := os.ReadFile(file)
	if err != nil {
		t.Fatal(err)
	}
	parent, state, _ := strings.Cut(string(contents), "\n")
	t.Setenv("TRACEPARENT", parent)
	t.Setenv("TRACESTATE", state)
	app.Command("orders:import").AssertSuccessful()

	frames := app.received()
	task, command := only(t, frames, "task"), only(t, frames, "command")
	if command.number("trace_id") != task.number("trace_id") || !command.has("counted") || task.has("counted") {
		t.Errorf("got %v after %v", command, task)
	}
}

func TestACommandOfADeploymentIsSentOnlyWhenItFails(t *testing.T) {
	app := monitor(t, laravel.Options{}, nil)
	app.Command("cache:clear").AssertSuccessful()
	app.Command("db:seed missing").AssertFailed()

	if command := only(t, app.received(), "command"); command.text("label") != "db:seed" || command.number("status") != 500 {
		t.Errorf("got %v", command)
	}
}

func TestTheSpansStillReachTheProviderOfTheApplication(t *testing.T) {
	var received http.Header
	server := httptest.NewServer(http.HandlerFunc(func(_ http.ResponseWriter, r *http.Request) { received = r.Header.Clone() }))
	defer server.Close()
	exporter := tracetest.NewInMemoryExporter()
	options := routes(func(route *routing.Router) { route.Get("/orders", callThenQuery(server.URL)) })
	options.TracerProvider = sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	app := monitor(t, options, nil)
	exporter.Reset()
	app.Get("/orders").AssertNoContent()

	spans := exporter.GetSpans()
	var names []string
	for _, span := range spans {
		names = append(names, span.Name)
	}
	if strings.Join(names, ", ") != "GET, SELECT orders, GET /orders" {
		t.Fatalf("got the spans %q", names)
	}
	if request := spans[2]; spans[0].Parent.SpanID() != request.SpanContext.SpanID() || spans[1].Parent.SpanID() != request.SpanContext.SpanID() {
		t.Error("the spans lost their parent")
	}
	if !strings.Contains(received.Get("Traceparent"), spans[0].SpanContext.SpanID().String()) || received.Get("Tracestate") != "" {
		t.Errorf("the other service received %v", received)
	}
	if request := only(t, app.received(), "request"); request.number("query_count") != 1 || request.number("http_count") != 1 {
		t.Errorf("got %v", request)
	}
}

func TestAQueryInsideASpanOfTheApplicationBelongsToTheRequest(t *testing.T) {
	options := routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			ctx, span := tracing.Start(r, "count")
			defer span.End()
			if _, err := db.Table("orders").Count(ctx); err != nil {
				return web.Fail(err)
			}

			return web.NoContent()
		})
	})
	options.TracerProvider = sdktrace.NewTracerProvider()
	app := monitor(t, options, nil)
	app.Get("/orders").AssertNoContent()

	if request := only(t, app.received(), "request"); request.number("query_count") != 1 {
		t.Errorf("got %v", request)
	}
}

func TestTheUserThatARouteAuthenticatesIsKnownWithItsQueries(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			if err := auth.Login(r, &customer{"7"}, false); err != nil {
				return web.Fail(err)
			}
			if _, err := db.Table("orders").Count(r); err != nil {
				return web.Fail(err)
			}

			return web.NoContent()
		}).Middleware(auth.Session[customer]{})
	}), nil)
	app.Get("/orders").AssertNoContent()

	if request := only(t, app.received(), "request"); request.number("user") == 0 {
		t.Errorf("got %v", request)
	}
}

func TestARequestAfterTheResponseTellsNothingEither(t *testing.T) {
	for name, provider := range map[string]trace.TracerProvider{"alone": nil, "beside another provider": sdktrace.NewTracerProvider()} {
		t.Run(name, func(t *testing.T) {
			var state string
			server := httptest.NewServer(http.HandlerFunc(func(_ http.ResponseWriter, r *http.Request) { state = r.Header.Get("Tracestate") }))
			defer server.Close()
			var answered *web.Request
			options := routes(func(route *routing.Router) {
				route.Get("/orders", func(r *web.Request) *web.Response {
					answered = r

					return web.NoContent()
				})
			})
			options.TracerProvider = provider
			app := monitor(t, options, nil)
			app.Get("/orders").AssertNoContent()
			if _, err := httpclient.Get(context.WithoutCancel(answered), server.URL); err != nil {
				t.Fatal(err)
			}

			if state != "" {
				t.Errorf("the other service received %q", state)
			}
		})
	}
}

func callThenQuery(url string) web.Handler {
	return func(r *web.Request) *web.Response {
		if _, err := httpclient.Get(r, url); err != nil {
			return web.Fail(err)
		}
		if _, err := db.Table("orders").Count(r); err != nil {
			return web.Fail(err)
		}

		return web.NoContent()
	}
}

// outgoing describes the span of an outgoing request, as Laravel does.
var outgoing = []trace.SpanStartOption{
	trace.WithSpanKind(trace.SpanKindClient),
	trace.WithAttributes(attribute.String("http.request.method", "GET"), attribute.String("url.full", "https://example.com")),
}

func TestASpanChangesNothingOnceItHasEnded(t *testing.T) {
	var app *monitored
	var request trace.Span
	app = monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			request = trace.SpanFromContext(r)
			_, call := app.provider.Tracer("test").Start(r, "GET", outgoing...)
			call.End()
			time.Sleep(20 * time.Millisecond)
			call.End()

			return web.NoContent()
		})
	}), nil)
	app.Get("/orders").AssertNoContent()
	request.SetName("renamed")
	request.SetStatus(codes.Error, "")
	request.SetAttributes(attribute.Int("http.response.status_code", 500))
	request.End()

	got := only(t, app.received(), "request")
	if got.number("http_count") != 1 || got.number("http_us") >= 20_000 {
		t.Errorf("the outgoing request was counted twice: %v", got)
	}
	if got.text("label") != "GET /orders" || got.number("status") != 204 {
		t.Errorf("got %v", got)
	}
}

func TestTheWorkInsideTheSpanOfALibraryBelongsToTheRequest(t *testing.T) {
	never := sdktrace.NewTracerProvider(sdktrace.WithSampler(sdktrace.NeverSample()))
	for name, providers := range map[string]struct{ application, library trace.TracerProvider }{
		"unused":                      {nil, otel.GetTracerProvider()},
		"its own":                     {nil, sdktrace.NewTracerProvider()},
		"disabled":                    {nil, noop.NewTracerProvider()},
		"disabled in the application": {noop.NewTracerProvider(), sdktrace.NewTracerProvider()},
		"disabled beside another one": {never, noop.NewTracerProvider()},
		"that of the request":         {nil, nil},
	} {
		options := routes(func(route *routing.Router) {
			route.Get("/orders", func(r *web.Request) *web.Response {
				if providers.library == nil {
					providers.library = trace.SpanFromContext(r).TracerProvider()
				}
				ctx, outer := providers.library.Tracer("library").Start(r, "outer")
				defer outer.End()
				outer.SetStatus(codes.Error, "retried")
				ctx, inner := tracing.Start(ctx, "inner")
				inner.End()
				if _, err := db.Table("orders").Count(ctx); err != nil {
					return web.Fail(err)
				}
				laravel.Report(ctx, errors.New("no stock"))

				return web.NoContent()
			})
		})
		options.TracerProvider = providers.application
		app := monitor(t, options, nil)
		app.Get("/orders").AssertNoContent()

		frames := app.received()
		request := only(t, frames, "request")
		if request.number("query_count") != 1 || request.text("message") != "no stock" {
			t.Errorf("%s: got %v", name, request)
		}
		// The end of these spans is not that of the request.
		if request.text("label") != "GET /orders" || request.number("status") != 204 {
			t.Errorf("%s: got %v", name, request)
		}
		if commands := entries(frames, "command"); len(commands) != 0 {
			t.Errorf("%s: got %v", name, commands)
		}
	}
}

func TestAnErrorOfAMiddlewareNamesTheHandlerOfItsRoute(t *testing.T) {
	options := routes(func(route *routing.Router) {
		route.Get("/orders", listOrders)
	})
	options.Middleware = func(m *laravel.Middleware, _ *config.Config) {
		m.Web.Append(web.MiddlewareFunc(func(*web.Request, web.Next) *web.Response { return web.Fail(errors.New("closed")) }))
	}
	app := monitor(t, options, nil)
	app.Get("/orders").AssertInternalServerError()

	if request := only(t, app.received(), "request"); !strings.Contains(request.text("stack"), "listOrders") {
		t.Errorf("got %v", request)
	}
}

func listOrders(*web.Request) *web.Response { return web.NoContent() }

func TestAResponseStillReadAfterItsEntryHasTheDurationOfItsStart(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_ = http.NewResponseController(w).Flush()
		<-r.Context().Done()
	}))
	t.Cleanup(server.Close)
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			response, err := httpclient.Stream(context.WithoutCancel(r), http.MethodGet, server.URL)
			if err != nil {
				return web.Fail(err)
			}
			t.Cleanup(func() { _ = response.Body.Close() })

			return web.NoContent()
		})
	}), nil)
	app.Get("/orders").AssertNoContent()

	if call := only(t, app.received(), "http"); call.number("status") != 200 || call.number("duration_us") == 0 {
		t.Errorf("got %v", call)
	}
}

func TestAnOutgoingRequestThatOutlivesItsEntryIsNotAFailure(t *testing.T) {
	var app *monitored
	app = monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			_, call := app.provider.Tracer("test").Start(r, "GET", outgoing...)
			t.Cleanup(func() { call.End() })
			if _, err := db.Table("orders").Count(r); err != nil {
				return web.Fail(err)
			}

			return web.NoContent()
		})
	}), nil)
	app.Get("/orders").AssertNoContent()

	frames := app.received()
	if request := only(t, frames, "request"); request.number("http_count") != 1 || !request.has("missing_details") {
		t.Errorf("got %v", request)
	}
	if calls := entries(frames, "http"); len(calls) != 0 {
		t.Errorf("got %v before its end", calls)
	}
}

// slowlyStopped is a provider that tells whether it had time left to send its own spans.
type slowlyStopped struct {
	trace.TracerProvider
	left error
}

func (p *slowlyStopped) Shutdown(ctx context.Context) error {
	p.left = ctx.Err()

	return errors.New("the collector is away")
}

func TestAStuckVeilleLeavesItsTimeToTheProviderOfTheApplication(t *testing.T) {
	socket := testsocket.New(t)
	listener, err := net.Listen("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = listener.Close() }()
	provider := &slowlyStopped{TracerProvider: sdktrace.NewTracerProvider()}
	options := logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, "Stock is low")
		for i := range 20 {
			_, _ = db.Exec(r, fmt.Sprintf("select 1 as %s%d", strings.Repeat("a", 10_000), i))
		}

		return web.NoContent().WithStatus(503)
	})
	options.TracerProvider = provider
	app := monitor(t, options, map[string]string{"VEILLE_SOCKET": socket})
	// More than the kernel keeps for a reader.
	for range 5 {
		app.Get("/orders").AssertStatus(503)
	}

	ctx, cancel := context.WithTimeout(t.Context(), 100*time.Millisecond)
	defer cancel()
	err = app.shutdown(ctx)
	if provider.left != nil {
		t.Errorf("no time left: %v", provider.left)
	}
	if !errors.Is(err, context.DeadlineExceeded) || !strings.Contains(err.Error(), "the collector is away") {
		t.Errorf("got %v, want both errors", err)
	}
	// What is left behind is counted: each request comes with a line of the log and 20 queries.
	report, err := os.ReadFile(socket + ".lost")
	if err != nil || len(report) != 4 {
		t.Fatalf("got the losses %v, %v", report, err)
	}
	if lost := binary.BigEndian.Uint32(report); lost == 0 || lost%22 != 0 {
		t.Errorf("%d events are lost", lost)
	}
}

func TestAProviderThatDropsTheSpansHidesNothing(t *testing.T) {
	options := routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			if _, err := db.Table("orders").Count(r); err != nil {
				return web.Fail(err)
			}

			return web.NoContent()
		})
	})
	options.TracerProvider = noop.NewTracerProvider()
	app := monitor(t, options, nil)
	app.Get("/orders").AssertNoContent()

	if request := only(t, app.received(), "request"); request.number("query_count") != 1 {
		t.Errorf("got %v", request)
	}
}

func TestWorkWithoutANameIsSentAsUnknown(t *testing.T) {
	app := monitor(t, laravel.Options{}, nil)
	_, work := app.provider.Tracer("test").Start(t.Context(), "")
	work.End()

	if command := only(t, app.received(), "command"); command.text("label") != "[unknown]" {
		t.Errorf("got %v", command)
	}
}

func TestTheConfiguredExporterStillWorks(t *testing.T) {
	var mu sync.Mutex
	var paths []string
	collector := httptest.NewServer(http.HandlerFunc(func(_ http.ResponseWriter, r *http.Request) {
		_, _ = io.Copy(io.Discard, r.Body)
		mu.Lock()
		defer mu.Unlock()
		paths = append(paths, r.URL.Path+" "+r.Header.Get("X-Api-Key"))
	}))
	defer collector.Close()
	for _, socket := range []string{"none", ""} {
		settings := map[string]string{"OTEL_SDK_DISABLED": "false", "OTEL_EXPORTER_OTLP_ENDPOINT": collector.URL, "OTEL_EXPORTER_OTLP_HEADERS": "x-api-key=key"}
		if socket != "" {
			settings["VEILLE_SOCKET"] = socket
		}
		app := monitor(t, routes(func(route *routing.Router) {
			route.Get("/orders", func(*web.Request) *web.Response { return web.NoContent() })
		}), settings)
		app.Get("/orders").AssertNoContent()
		app.received()
	}

	mu.Lock()
	defer mu.Unlock()
	if len(paths) != 2 || paths[0] != "/v1/traces key" || paths[1] != paths[0] {
		t.Errorf("the collector received %v", paths)
	}
}

func TestAFailedExportIsLoggedAsLaravelDoes(t *testing.T) {
	collector := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusBadRequest)
	}))
	defer collector.Close()
	defer slog.SetDefault(slog.Default())
	var logged bytes.Buffer
	slog.SetDefault(slog.New(slog.NewTextHandler(&logged, nil)))
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(*web.Request) *web.Response { return web.NoContent() })
	}), map[string]string{"OTEL_SDK_DISABLED": "false", "OTEL_EXPORTER_OTLP_ENDPOINT": collector.URL})
	app.Get("/orders").AssertNoContent()
	app.received()

	if !strings.Contains(logged.String(), `level=WARN msg="tracing spans couldn't be exported"`) {
		t.Errorf("logged %q", logged.String())
	}
}

func TestQueriesOfSeveralGoroutinesBelongToTheirRequest(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			var group sync.WaitGroup
			for range 50 {
				group.Go(func() { _, _ = db.Table("orders").Count(r) })
			}
			group.Wait()

			return web.NoContent()
		})
	}), nil)
	var group sync.WaitGroup
	for range 4 {
		group.Go(func() { app.Get("/orders").AssertNoContent() })
	}
	group.Wait()

	frames := app.received()
	for _, request := range entries(frames, "request") {
		if request.number("query_count") != 50 || request.number("repeat_max") != 50 {
			t.Errorf("got %v", request)
		}
	}
	if queries := entries(frames, "query"); len(queries) != 200 {
		t.Errorf("got %d queries, want 200", len(queries))
	}
}

func TestASlowRequestKeepsItsDetails(t *testing.T) {
	app := monitor(t, laravel.Options{Routes: laravel.Routes{API: func(route *routing.Router, _ *config.Config) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			if _, err := db.Table("orders").Count(r); err != nil {
				return web.Fail(err)
			}
			time.Sleep(1010 * time.Millisecond)

			return web.NoContent()
		})
	}}}, map[string]string{"VEILLE_SAMPLE_PERCENT": "0"})
	app.ActingAs(&customer{"7"}).Get("/api/orders").AssertNoContent()

	frames := app.received()
	if request := only(t, frames, "request"); !request.has("kept") || request.number("sample_percent") != 100 || request.number("user") == 0 {
		t.Errorf("got %v", request)
	}
	if queries := entries(frames, "query"); len(queries) != 1 {
		t.Errorf("got %v", queries)
	}
}

func TestTheUserWhoLogsInIsKnown(t *testing.T) {
	options := routes(func(route *routing.Router) {
		route.Get("/login", func(r *web.Request) *web.Response {
			if err := auth.Login(r, &customer{"7"}, false); err != nil {
				return web.Fail(err)
			}

			return web.NoContent()
		})
	})
	options.Middleware = func(m *laravel.Middleware, _ *config.Config) { m.Web.Append(auth.Session[customer]{}) }
	app := monitor(t, options, nil)
	app.Get("/login").AssertNoContent()

	if request := only(t, app.received(), "request"); request.number("user") == 0 {
		t.Errorf("got %v", request)
	}
}
