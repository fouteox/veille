package veille_test

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"log/slog"
	"net"
	"runtime"
	"slices"
	"strings"
	"testing"

	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/fouteox/veille/go/internal/testsocket"
)

// running serves one request that runs these queries, and returns the frames that Veille gets.
func running(t *testing.T, queries []string) []frame {
	t.Helper()
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			for _, query := range queries {
				if _, err := db.Exec(r, query); err != nil {
					return web.Fail(err)
				}
			}

			return web.NoContent()
		})
	}), nil)
	app.Get("/orders").AssertNoContent()

	return app.received()
}

func TestTheDetailsOfALargeEntryAreLimited(t *testing.T) {
	manyNames := make([]string, 20)
	for i := range manyNames {
		manyNames[i] = fmt.Sprintf("select 1 as %s%d", strings.Repeat("a", 10_000), i)
	}
	longComments := make([]string, 70)
	for i := range longComments {
		longComments[i] = fmt.Sprintf("select 1 as a%d /* %s */", i, strings.Repeat("a", 20_000))
	}
	for name, test := range map[string]struct {
		queries   []string
		sent      int
		isMissing bool
	}{
		"in number":           {repeated("select 1", 1001), 1000, true},
		"at the limit":        {repeated("select 1", 1000), 1000, false},
		"in bytes":            {manyNames, 11, true},
		"in bytes of queries": {longComments, 63, true},
		"after a huge query":  {[]string{"select 1 as " + strings.Repeat("a", 1_100_000), "select 1"}, 2, false},
	} {
		frames := running(t, test.queries)
		request := only(t, frames, "request")
		if got := request.number("query_count"); got != uint64(len(test.queries)) {
			t.Errorf("%s: %d queries counted, want %d", name, got, len(test.queries))
		}
		if sent := len(entries(frames, "query")); sent != test.sent || !request.has("kept") || request.has("missing_details") != test.isMissing {
			t.Errorf("%s: %d queries sent, missing_details is %v", name, sent, request.has("missing_details"))
		}
	}
}

func TestTheLinesOfTheLogTakeTheirPlaceBeforeTheQueries(t *testing.T) {
	const queries = 11
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		for i := range 20 {
			slog.InfoContext(r, fmt.Sprintf("%d %s", i, strings.Repeat("word ", 1000)))
		}
		for i := range queries {
			// Alone, they would just fit.
			_, _ = db.Exec(r, fmt.Sprintf("select 1 as %s%d", strings.Repeat("a", 10_000), i))
		}

		return web.NoContent().WithStatus(503)
	}), nil)
	app.Get("/orders")

	frames := app.received()
	lines, sent := len(entries(frames, "log")), len(entries(frames, "query"))
	if lines != 20 || sent != queries-2 || !only(t, frames, "request").has("missing_details") {
		t.Errorf("%d lines and %d queries sent", lines, sent)
	}
}

func TestAQueryTooLongToBeReadSaysSo(t *testing.T) {
	for length, isCut := range map[int]bool{16_384: false, 16_385: true} {
		text := "select 1 /* */"
		text = strings.Replace(text, " */", strings.Repeat("a", length-len(text))+" */", 1)
		query := only(t, running(t, []string{text}), "query")
		if query.text("label") != "select ?" || query.has("cut_text") != isCut {
			t.Errorf("%d bytes give %v", length, query)
		}
	}
}

func repeated(query string, times int) []string { return slices.Repeat([]string{query}, times) }

func TestQueriesThatOnlyDifferByTheLengthOfAListAreRepeated(t *testing.T) {
	short, long := "select * from orders where id in (1, 2)", "select * from orders where id in (1, 2, 3)"
	request := only(t, running(t, append(repeated(short, 5), long, long)), "request")

	if request.number("repeat_max") != 7 || !strings.HasPrefix(request.text("repeat_location"), "limits_test.go:") {
		t.Errorf("got %v", request)
	}
}

func TestTheRepeatedQueryIsAlwaysTheSameAmongEquals(t *testing.T) {
	queries := []string{"select 1 as a", "select 1 as b", "select 1 as c", "select 1 as d"}
	for range 5 {
		frames := running(t, queries)
		smallest := entries(frames, "query")[0].number("key")
		for _, query := range entries(frames, "query") {
			smallest = min(smallest, query.number("key"))
		}
		if got := only(t, frames, "request").number("repeat_key"); got != smallest {
			t.Fatalf("got %d, want %d", got, smallest)
		}
	}
}

func TestALateLoopOfErrorsIsLimited(t *testing.T) {
	var answered *web.Request
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			answered = r

			return web.NoContent()
		})
	}), map[string]string{"VEILLE_SAMPLE_PERCENT": "0"})
	app.Get("/orders").AssertNoContent()
	for i := range 20 {
		laravel.Report(answered, fmt.Errorf("late %d", i))
	}

	requests := entries(app.received(), "request")
	if len(requests) != 11 {
		t.Fatalf("%d entries, want the request and 10 errors", len(requests))
	}
	// Veille refuses an error that is not kept.
	if late := requests[1]; !late.has("kept") || late.number("sample_percent") != 100 {
		t.Errorf("got %v", late)
	}
}

func TestErrorsLoggedAfterARequestThatFailedAreSentToo(t *testing.T) {
	var answered *web.Request
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		answered = r

		return web.Fail(errors.New("no stock"))
	}), nil)
	app.Get("/orders")
	for i := range 20 {
		slog.ErrorContext(answered, fmt.Sprintf("late %d", i))
	}

	requests := entries(app.received(), "request")
	if len(requests) != 11 || requests[1].text("message") != "late 0" {
		t.Fatalf("got %v, want the request and 10 errors", requests)
	}
}

func TestDifferentErrorsAreApartAndTheSameOneKeepsItsCalls(t *testing.T) {
	refused := &orderRefused{"secret-canary"}
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/different", func(r *web.Request) *web.Response {
			for i := range 20 {
				// Each has its own type or its own line.
				laravel.Report(r, []error{errors.New("first"), refused, &fs.PathError{Op: "open", Err: fs.ErrNotExist}}[i%3])
			}
			laravel.Report(r, errors.New("another line"))

			return web.NoContent()
		})
		route.Get("/same", func(r *web.Request) *web.Response {
			reportOrder(r, refused)

			return web.Fail(fmt.Errorf("checkout: %w", refused))
		})
	}), nil)
	app.Get("/different").AssertNoContent()
	app.Get("/same").AssertStatus(500)

	var different []string
	var same []frame
	for _, request := range entries(app.received(), "request") {
		if request.text("label") == "GET /same" {
			same = append(same, request)
		} else {
			different = append(different, request.text("exception_class"))
		}
	}
	if len(different) != 4 || !strings.Contains(strings.Join(different, " "), "*fs.PathError") {
		t.Errorf("got %q", different)
	}
	if len(same) != 1 || !strings.Contains(same[0].text("stack"), "reportOrder") {
		t.Errorf("got %v", same)
	}
}

func reportOrder(r *web.Request, err error) { laravel.Report(r, err) }

func TestACutMessageSaysSo(t *testing.T) {
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/short", func(*web.Request) *web.Response { return web.Fail(errors.New("no stock")) })
		route.Get("/long", func(*web.Request) *web.Response { return web.Fail(errors.New(strings.Repeat("no stock ", 200))) })
	}), nil)
	app.Get("/short").AssertStatus(500)
	app.Get("/long").AssertStatus(500)

	requests := entries(app.received(), "request")
	if len(requests) != 2 || requests[0].has("cut_text") || !requests[1].has("cut_text") || !requests[1].has("kept") {
		t.Errorf("got %v", requests)
	}
}

func TestAnErrorThatFindsNoRoomIsForgotten(t *testing.T) {
	const requests, size = 32, 1 << 20
	socket := testsocket.New(t)
	listener, err := net.Listen("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	// It never reads.
	defer func() { _ = listener.Close() }()
	options := routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			laravel.Report(r, largeError(size))
			laravel.Report(r, errors.New("no stock"))

			return web.NoContent()
		})
	})
	// The log of a test is kept until its end.
	options.Logger = slog.New(slog.DiscardHandler)
	app := monitor(t, options, map[string]string{"VEILLE_SOCKET": socket})

	before := usedMemory()
	for range requests {
		app.Get("/orders").AssertNoContent()
	}
	if used := usedMemory() - before; used > requests*size/2 {
		t.Errorf("%d bytes wait", used)
	}
}

func TestTheLinesOfTheLogThatWaitHaveALimit(t *testing.T) {
	const limit = 8 << 20
	for name, test := range map[string]struct{ requests, size int }{
		"many": {200, 8 << 10},
		"long": {4, 1 << 20},
	} {
		t.Run(name, func(t *testing.T) {
			socket := testsocket.New(t)
			listener, err := net.Listen("unix", socket)
			if err != nil {
				t.Fatal(err)
			}
			// It never reads.
			defer func() { _ = listener.Close() }()
			app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
				for i := range 20 {
					slog.InfoContext(r, strings.Repeat(string(rune('a'+i)), test.size))
				}

				return web.NoContent().WithStatus(503)
			}), map[string]string{"VEILLE_SOCKET": socket})

			before := usedMemory()
			for range test.requests {
				app.Get("/orders")
			}
			if used := usedMemory() - before; used > 2*limit {
				t.Errorf("%d bytes wait", used)
			}
		})
	}
}

func TestTheMaskedQueriesThatAreKeptHaveALimit(t *testing.T) {
	const requests, queries, limit = 16, 60, 8 << 20
	socket := testsocket.New(t)
	listener, err := net.Listen("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = listener.Close() }()
	go func() {
		for {
			conn, err := listener.Accept()
			if err != nil {
				return
			}
			_, _ = io.Copy(io.Discard, conn)
		}
	}()
	app := monitor(t, routes(func(route *routing.Router) {
		route.Get("/orders/{number}", func(r *web.Request) *web.Response {
			for i := range queries {
				_, _ = db.Exec(r, fmt.Sprintf("select 1 as c%s_%d_%s", r.PathValue("number"), i, strings.Repeat("a", 16_000)))
			}

			return web.NoContent()
		})
	}), map[string]string{"VEILLE_SOCKET": socket})
	before := usedMemory()
	for i := range requests {
		app.Get(fmt.Sprintf("/orders/%d", i)).AssertNoContent()
	}
	if err := app.shutdown(t.Context()); err != nil {
		t.Fatal(err)
	}
	if used := usedMemory() - before; used > limit {
		t.Errorf("%d bytes are kept", used)
	}
	runtime.KeepAlive(app)
}

// largeError makes its text each time: what keeps the error does not keep the text.
type largeError int

func (size largeError) Error() string { return strings.Repeat("a", int(size)) }

func usedMemory() int64 {
	runtime.GC()
	var stats runtime.MemStats
	runtime.ReadMemStats(&stats)

	return int64(stats.HeapAlloc)
}
