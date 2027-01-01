package veille_test

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"maps"
	"net"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/google/go-cmp/cmp"
	laravel "go.laravel.com"
	"go.laravel.com/auth/social"
	"go.laravel.com/config"
	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/routing"
	"go.laravel.com/schedule"
	"go.laravel.com/web"

	veille "github.com/fouteox/veille/go"
	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/testsocket"
)

// logging answers requests to /orders with handler, in an application that writes the lines of this level to its log.
func logging(t *testing.T, level slog.Level, handler func(r *web.Request) *web.Response) laravel.Options {
	t.Helper()
	options := routes(func(route *routing.Router) { route.Get("/orders", handler) })
	options.Logger = slog.New(slog.NewTextHandler(io.Discard, &slog.HandlerOptions{Level: level}))

	return writingTheLogs(t, options)
}

// linesOf returns the level and the text of the lines sent with this entry.
func linesOf(frames []frame, entry frame) (lines []string) {
	names := map[uint64]string{}
	for _, line := range entries(frames, "log") {
		if line.number("entry_id") != entry.number("entry_id") {
			continue
		}
		if text := line.text("label"); text != "" {
			names[line.number("key")] = text
		}
		lines = append(lines, fmt.Sprintf("%d %s", line.number("status"), names[line.number("key")]))
	}

	return lines
}

func equal(t *testing.T, got, want []string) {
	t.Helper()
	if diff := cmp.Diff(want, got); diff != "" {
		t.Errorf("-want +got:\n%s", diff)
	}
}

func TestAnErrorComesWithTheLinesThatPrecedeIt(t *testing.T) {
	before := []string{"100 Order received from [email]", "200 Stock is low, one left", "300 Payment: refused by ?"}
	for name, test := range map[string]struct {
		end  func(r *web.Request) *web.Response
		want []string
	}{
		"success":  {func(*web.Request) *web.Response { return web.NoContent() }, nil},
		"refusal":  {func(*web.Request) *web.Response { return web.NoContent().WithStatus(422) }, nil},
		"failure":  {func(*web.Request) *web.Response { return web.NoContent().WithStatus(503) }, before},
		"returned": {func(*web.Request) *web.Response { return web.Fail(errors.New("no stock")) }, before},
		"panic":    {func(*web.Request) *web.Response { panic("no stock") }, before},
		"logged": {func(r *web.Request) *web.Response {
			chargeCard(r)
			slog.InfoContext(r, "Too late")

			return web.NoContent()
		}, before},
	} {
		t.Run(name, func(t *testing.T) {
			app := monitor(t, logging(t, slog.LevelDebug, func(r *web.Request) *web.Response {
				// Laravel writes a line of its own for this query.
				if _, err := db.Exec(r, "select 'secret-canary'"); err != nil {
					t.Error(err)
				}
				slog.DebugContext(r, "Order received from ada@example.test", "customer", "secret-canary")
				slog.InfoContext(r, "Stock is low, one left")
				slog.WarnContext(r, "Payment", "error", errors.New("refused by 'secret-canary'"))

				return test.end(r)
			}), nil)
			app.Get("/orders")

			frames := app.received()
			request := only(t, frames, "request")
			equal(t, linesOf(frames, request), test.want)
			if request.has("missing_details") {
				t.Error("the lines are counted as queries")
			}
			if strings.Contains(fmt.Sprint(frames), "canary") {
				t.Errorf("a value was sent: %v", frames)
			}
		})
	}
}

func TestEachErrorHasItsOwnLines(t *testing.T) {
	refused := "400 order ? refused"
	for name, test := range map[string]struct {
		end  func(r *web.Request) *web.Response
		want map[string][]string
	}{
		"returned": {
			func(*web.Request) *web.Response { return web.Fail(fmt.Errorf("checkout: %w", errors.New("no stock"))) },
			map[string][]string{
				"order ? refused":    {"200 First"},
				"checkout: no stock": {"200 First", refused, "200 Second"},
			},
		},
		"in the background": {
			func(r *web.Request) *web.Response {
				r.Background(func(ctx context.Context) error {
					slog.InfoContext(ctx, "Later")
					laravel.Report(ctx, errors.New("mail refused"))

					return nil
				})

				return web.NoContent()
			},
			map[string][]string{
				"order ? refused": {"200 First"},
				"mail refused":    {"200 First", refused, "200 Second", "200 Later"},
			},
		},
	} {
		t.Run(name, func(t *testing.T) {
			app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
				slog.InfoContext(r, "First")
				slog.DebugContext(r, "Not written to the log")
				laravel.Report(r, &orderRefused{"a"})
				slog.InfoContext(r, "Second")

				return test.end(r)
			}), nil)
			app.Get("/orders")

			frames := app.received()
			got := map[string][]string{}
			for _, request := range entries(frames, "request") {
				got[request.text("message")] = linesOf(frames, request)
			}
			if diff := cmp.Diff(test.want, got); diff != "" {
				t.Errorf("-want +got:\n%s", diff)
			}
		})
	}
}

func TestTheLinesOfAnErrorThatComesAgainPrecedeItsLastTime(t *testing.T) {
	// The same one each time, as a package declares them.
	refused := errors.New("refused")
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		for _, line := range []string{"First", "Second"} {
			slog.InfoContext(r, line)
			laravel.Report(r, refused)
		}
		slog.InfoContext(r, "Too late")

		return web.NoContent()
	}), nil)
	app.Get("/orders")

	frames := app.received()
	equal(t, linesOf(frames, only(t, frames, "request")), []string{"200 First", "400 refused", "200 Second"})
}

func TestTheWarningsOfLaravelAreLinesToo(t *testing.T) {
	root, err := os.Getwd()
	if err != nil {
		t.Fatal(err)
	}
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, "Read "+root+"/data/a.json")
		// Laravel warns that nothing configures it.
		_ = social.Redirect(r, social.GitHub)

		return web.NoContent().WithStatus(503)
	}), nil)
	app.Get("/orders")

	frames := app.received()
	lines := linesOf(frames, only(t, frames, "request"))
	if len(lines) != 2 || lines[0] != "200 Read data/a.json" || !strings.HasPrefix(lines[1], "300 ") {
		t.Errorf("got %q", lines)
	}
}

func TestATaskThatFailsHasOnlyTheLinesOfTheApplication(t *testing.T) {
	options := laravel.Options{
		Schedule: func(_ context.Context, s *schedule.Schedule) {
			s.Call("cleanup", func(ctx context.Context) error {
				slog.InfoContext(ctx, "Nothing to clean")

				return errors.New("cleanup failed")
			}).EveryMinute()
			s.Exec("false").EveryMinute()
		},
	}
	options.Logger = slog.New(slog.NewTextHandler(io.Discard, nil))
	app := monitor(t, writingTheLogs(t, options), nil)
	app.Command("schedule:run").AssertFailed()

	frames := app.received()
	for _, task := range entries(frames, "task") {
		// The scheduler writes a line for the command that failed, which would only repeat its task.
		want := map[string][]string{"cleanup": {"200 Nothing to clean"}, "false": nil}
		equal(t, linesOf(frames, task), want[task.text("label")])
	}
}

func TestOnlyTheLastLinesAreKeptAndEachTextIsSentOnce(t *testing.T) {
	long := strings.Repeat("word ", 4000)
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, "Too old")
		for range 18 {
			slog.InfoContext(r, "Retry")
		}
		slog.InfoContext(r, "Refused '"+long+"'")
		slog.InfoContext(r, long)

		return web.Fail(errors.New("no stock"))
	}), nil)
	app.Get("/orders")

	lines := entries(app.received(), "log")
	if len(lines) != 20 {
		t.Fatalf("got %d lines", len(lines))
	}
	if first, second := lines[0], lines[1]; first.text("label") != "Retry" || second.text("label") != "" || first.number("key") != second.number("key") {
		t.Errorf("got %v and %v", first, second)
	}
	if last := lines[19]; !last.has("cut_text") || len(last.text("label")) > mask.MaxMessage {
		t.Errorf("got %v", last)
	}
	// Short once masked, it is cut all the same.
	if masked := lines[18]; !masked.has("cut_text") || masked.text("label") != "Refused ?" {
		t.Errorf("got %v", masked)
	}
}

func TestNoLineIsSentWhenMessagesAreMaskedEntirely(t *testing.T) {
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, "A customer called Martin")

		return web.Fail(errors.New("no stock"))
	}), map[string]string{"VEILLE_MASK_MESSAGES": "true"})
	app.Get("/orders")

	if lines := entries(app.received(), "log"); lines != nil {
		t.Errorf("got %v", lines)
	}
}

// withLogs is the setting that sends the whole log.
var withLogs = map[string]string{"VEILLE_LOGS": "true"}

// journalOf returns the lines of the whole log, with the entry that each one belongs to.
func journalOf(frames []frame, entry frame) (lines []string) {
	for _, line := range entries(frames, "line") {
		if line.number("trace_id") == entry.number("trace_id") && line.number("entry_id") == entry.number("entry_id") {
			lines = append(lines, fmt.Sprintf("%d %s", line.number("status"), line.text("label")))
		}
	}

	return lines
}

func TestTheWholeLogIsSentWithItsData(t *testing.T) {
	order := struct{ Customer string }{"Smith"}
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.DebugContext(r, "Not written to the log")
		slog.InfoContext(r, "Order 290255 paid by ada@example.test", "id", 7, "customer", "Smith", "total", 40.04, "paid", true)
		logger := slog.With("shop", 3).WithGroup("order").With("id", 290255)
		logger.WarnContext(r, "Late", slog.Group("card", "number", 4242), "password", "hunter2", "error", errors.New("refused for 'Smith'"))
		slog.InfoContext(r, "Read", "ids", []int{3, 4}, "by", map[string]any{"name": "Smith", "id": int64(5)}, "order", &order, "none", nil,
			"took", 1500*time.Millisecond, "at", time.Date(2026, 12, 25, 19, 41, 22, 0, time.UTC), "raw", []byte("Smith"), "list", []string{})
		slog.InfoContext(r, "Shipped", slog.Attr{}, slog.Group("", "seats", 2))
		slog.With(slog.Group("customer", slog.Attr{})).InfoContext(r, " ", slog.Attr{})

		return web.NoContent()
	}), withLogs)
	app.Get("/orders")

	frames := app.received()
	equal(t, journalOf(frames, only(t, frames, "request")), []string{
		"200 Order 290255 paid by [email] id=7 customer=? total=40.04 paid=true",
		"300 Late: refused for ? shop=3 order.id=290255 order.card=? order.password=?",
		"200 Read ids.0=3 ids.1=4 by.id=5 by.name=? order=? none=null took=1.5s at=2026-12-25T19:41:22Z raw=? list=[]",
		"200 Shipped seats=2",
	})
	for _, line := range entries(frames, "line") {
		if !line.has("kept") || !line.has("detail") || line.number("sample_percent") != 100 {
			t.Errorf("got %v", line)
		}
	}
	if lines := entries(frames, "log"); lines != nil {
		t.Errorf("got %v without any error", lines)
	}
}

func TestTheWholeLogIsKeptWhateverTheSampling(t *testing.T) {
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, "Order paid")

		return web.NoContent()
	}), map[string]string{"VEILLE_LOGS": "true", "VEILLE_SAMPLE_PERCENT": "0"})
	app.Get("/orders")

	frames := app.received()
	equal(t, journalOf(frames, only(t, frames, "request")), []string{"200 Order paid"})
}

func TestTheWholeLogHoldsAReportedErrorOnceAndTheLineThatPrecedesIt(t *testing.T) {
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, "First")
		laravel.Report(r, errors.New("no stock"))
		slog.ErrorContext(r, "Order lost")

		return web.NoContent()
	}), withLogs)
	app.Get("/orders")
	laravel.Report(app.Context(), errors.New("mail refused"))

	frames := app.received()
	request := only(t, frames, "request")
	equal(t, journalOf(frames, request), []string{"200 First", "400 no stock", "400 Order lost"})
	// Veille knows by its time that a line comes twice.
	before, lines := entries(frames, "log"), entries(frames, "line")
	if len(before) == 0 || before[0].number("start_us") != lines[0].number("start_us") {
		t.Errorf("got %v, then %v", before, lines)
	}
	if outside := lines[len(lines)-1]; outside.text("label") != "mail refused" || outside.number("trace_id") == request.number("trace_id") {
		t.Errorf("got %v", outside)
	}
}

func TestTheLinesOutsideAnyEntryAreReadTogether(t *testing.T) {
	app := monitor(t, logging(t, slog.LevelInfo, func(*web.Request) *web.Response {
		slog.Info("First")
		slog.Info("Second")

		return web.NoContent()
	}), withLogs)
	app.Get("/orders")

	frames := app.received()
	lines := entries(frames, "line")
	if len(lines) != 2 || lines[0].number("entry_id") != lines[1].number("entry_id") {
		t.Fatalf("got %v", lines)
	}
	if lines[0].number("trace_id") == only(t, frames, "request").number("trace_id") {
		t.Error("a line without its context is taken for one of the request")
	}
}

func TestTheWholeLogIsOffUnlessAskedAndWhenMessagesAreMaskedEntirely(t *testing.T) {
	for name, settings := range map[string]map[string]string{
		"by default": nil,
		"masked":     {"VEILLE_LOGS": "true", "VEILLE_MASK_MESSAGES": "true"},
	} {
		t.Run(name, func(t *testing.T) {
			app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
				slog.InfoContext(r, "A customer called Martin")

				return web.NoContent()
			}), settings)
			app.Get("/orders")

			if lines := entries(app.received(), "line"); lines != nil {
				t.Errorf("got %v", lines)
			}
		})
	}
}

func TestALogOfManyLinesIsSentWhole(t *testing.T) {
	const count = 3000
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		for i := range count {
			slog.InfoContext(r, "Row", "n", i)
		}

		return web.NoContent()
	}), withLogs)
	app.Get("/orders")

	lines := entries(app.received(), "line")
	if len(lines) != count || lines[count-1].text("label") != fmt.Sprintf("Row n=%d", count-1) {
		t.Errorf("got %d lines, the last one %v", len(lines), lines[len(lines)-1])
	}
}

func TestDataThatLeadsToItselfIsRead(t *testing.T) {
	var loop any
	loop = &loop
	list := []any{1}
	for range 6 {
		list = []any{1, list}
	}
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, "Loop", "loop", loop, "list", list)

		return web.NoContent()
	}), withLogs)
	app.Get("/orders")

	want := "Loop loop=? list.0=1 list.1.0=1 list.1.1.0=1 list.1.1.1.0=1 list.1.1.1.1=?"
	if line := only(t, app.received(), "line"); line.text("label") != want {
		t.Errorf("got %q", line.text("label"))
	}
}

// A pin writes itself as one that hides what it holds.
type pin int

func (pin) String() string { return "hidden" }

// A code hides itself in JSON, through its pointer.
type code int

func (*code) MarshalJSON() ([]byte, error) { return []byte(`"hidden"`), nil }

// The other ways to choose how a number is written.
type (
	formatted int
	quoted    int
	marshaled int
	logged    int
)

func (formatted) Format(state fmt.State, _ rune)      { _, _ = io.WriteString(state, "hidden") }
func (quoted) GoString() string                       { return "hidden" }
func (marshaled) MarshalText() (text []byte, _ error) { return []byte("hidden"), nil }
func (*logged) LogValue() slog.Value                  { return slog.StringValue("hidden") }

// An account chooses its data.
type account struct{ id int }

func (a account) LogValue() slog.Value {
	return slog.GroupValue(slog.Int("id", a.id), slog.String("name", "secret-canary"))
}

func TestDataNeverSaysMoreThanTheApplicationWrites(t *testing.T) {
	numbers := make([]int, 60)
	for name, test := range map[string]struct {
		value any
		want  string
	}{
		"error":            {errors.New("4242"), "v=?"},
		"writes itself":    {pin(4242), "v=?"},
		"list of them":     {[]any{pin(4242), formatted(4242), quoted(4242), marshaled(4242), logged(4242)}, "v.0=? v.1=? v.2=? v.3=? v.4=?"},
		"key of them":      {map[pin]int{4242: 1}, "v.?=1"},
		"through pointer":  {[]code{4242}, "v.0=?"},
		"chooses its data": {[]any{account{7}}, "v.0.id=7 v.0.name=?"},
		"behind pointers":  {new(&account{4242}), "v=?"},
		"characters":       {[]rune("4242"), "v=?"},
		"UTF-16":           {[]uint16{4242}, "v=?"},
		"structure":        {struct{ Number int }{4242}, "v=?"},
		"pointer":          {new(7), "v=7"},
		"pointers":         {[]any{new(true), new(uint(7)), new(1.5), new("7"), new("Smith"), new(any(7)), (*url.URL)(nil)}, "v.0=true v.1=7 v.2=1.5 v.3=7 v.4=? v.5=7 v.6=null"},
		"keys":             {map[any]int{1: 1, uint(2): 2, "status": 3, 1.5: 4}, "v.?=4 v.1=1 v.2=2 v.status=3"},
		"address":          {map[string]int{"ada@example.test": 1}, "v.?=1"},
		"long":             {[]any{numbers, 7}, strings.Join(first(mask.MaxFields-2), " ")},
	} {
		t.Run(name, func(t *testing.T) {
			app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
				slog.With("v", test.value).InfoContext(r, "")
				slog.InfoContext(r, "", "v", test.value)

				return web.NoContent()
			}), withLogs)
			app.Get("/orders")

			lines := entries(app.received(), "line")
			if len(lines) != 2 {
				t.Fatalf("got %v", lines)
			}
			// An error that comes with a line ends its text.
			for _, line := range lines {
				if got := line.text("label"); got != test.want && got != ": 4242" {
					t.Errorf("got %q, want %q", got, test.want)
				}
			}
		})
	}
}

// A counted value tells how many times it is read.
type counted struct{ reads *int }

func (c counted) LogValue() slog.Value {
	*c.reads++

	return slog.IntValue(1)
}

func TestOnlyTheStartOfLongDataIsRead(t *testing.T) {
	reads := 0
	rows, list := map[int]counted{}, make([]counted, 1000)
	for i := range list {
		rows[i], list[i] = counted{&reads}, counted{&reads}
	}
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, "", "rows", rows)
		slog.InfoContext(r, "", "list", list)

		return web.NoContent()
	}), withLogs)
	app.Get("/orders")

	if lines := entries(app.received(), "line"); len(lines) != 2 || reads > 2*mask.MaxFields {
		t.Errorf("%d values are read for %v", reads, lines)
	}
}

// first returns what a line says of a list of zeros in another one. The two lists count among its values.
func first(count int) (pairs []string) {
	for i := range count {
		pairs = append(pairs, fmt.Sprintf("v.0.%d=0", i))
	}

	return pairs
}

func TestOnlyWhatTheLogWritesLeaves(t *testing.T) {
	discard := slog.New(slog.NewTextHandler(io.Discard, nil))
	for name, test := range map[string]struct {
		levels string
		logger *slog.Logger
		want   []string
	}{
		"as the others":    {"info", nil, []string{"200 Order paid", "400 Order lost"}},
		"less of a part":   {"info,go_test=error", nil, []string{"400 Order lost"}},
		"more of a part":   {"error,go_test=info", nil, []string{"200 Order paid", "400 Order lost"}},
		"to its own place": {"info,go_test=error", discard, []string{"200 Order paid", "400 Order lost"}},
	} {
		t.Run(name, func(t *testing.T) {
			options := logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
				slog.InfoContext(r, "Order paid")
				slog.ErrorContext(r, "Order lost")

				return web.NoContent()
			})
			options.Logger = test.logger
			app := monitor(t, options, map[string]string{"VEILLE_LOGS": "true", "LOG_LEVEL": test.levels})
			app.Get("/orders")

			frames := app.received()
			request := only(t, frames, "request")
			equal(t, journalOf(frames, request), test.want)
			if request.text("message") != "Order lost" {
				t.Errorf("the error is missing: %v", request)
			}
		})
	}
}

func TestTheQueriesThatLaravelLogsNeverLeave(t *testing.T) {
	app := monitor(t, logging(t, slog.LevelDebug, func(*web.Request) *web.Response { return web.NoContent() }), withLogs)
	if _, err := db.Exec(app.Context(), "select 1"); err != nil {
		t.Fatal(err)
	}
	slog.Info("Done")

	for _, line := range entries(app.received(), "line") {
		if line.text("label") != "Done" {
			t.Errorf("got %v", line)
		}
	}
}

func TestTwoLoggersOfOneGroupKeepTheirOwnNames(t *testing.T) {
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		shared := slog.Default().WithGroup("a").WithGroup("b").WithGroup("c")
		first, second := shared.WithGroup("first"), shared.WithGroup("second")
		first.InfoContext(r, "", "id", 1)
		second.InfoContext(r, "", "id", 2)

		return web.NoContent()
	}), withLogs)
	app.Get("/orders")

	frames := app.received()
	equal(t, journalOf(frames, only(t, frames, "request")), []string{"200 a.b.c.first.id=1", "200 a.b.c.second.id=2"})
}

func TestALineSaysThatItIsCutOrEntirelyMasked(t *testing.T) {
	app := monitor(t, logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.InfoContext(r, strings.Repeat("word ", 4000))
		slog.InfoContext(r, "\nOutput:\nSmith")

		return web.NoContent()
	}), withLogs)
	app.Get("/orders")

	lines := entries(app.received(), "line")
	if len(lines) != 2 || !lines[0].has("cut_text") || lines[1].has("cut_text") || lines[1].text("label") != mask.Masked {
		t.Errorf("got %v", lines)
	}
}

func TestTheLinesThatVeilleDoesNotReceiveAreCounted(t *testing.T) {
	socket := testsocket.New(t)
	app := monitor(t, logging(t, slog.LevelInfo, func(*web.Request) *web.Response { return web.NoContent() }), map[string]string{"VEILLE_LOGS": "true", "VEILLE_SOCKET": socket})
	for range 1000 {
		slog.Info("Order paid")
	}
	// Without any time left, some are not even masked.
	ended, cancel := context.WithCancel(t.Context())
	cancel()
	_ = app.shutdown(ended)
	losses, err := os.ReadFile(socket + ".lost")
	if err != nil {
		t.Fatal(err)
	}
	total := uint32(0)
	for count := range slices.Chunk(losses, 4) {
		total += binary.BigEndian.Uint32(count)
	}
	if total != 1000 {
		t.Errorf("%d lost lines", total)
	}
}

func TestALineLeavesWithoutWaitingForTheEndOfTheApplication(t *testing.T) {
	socket := testsocket.New(t)
	listener, err := net.Listen("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = listener.Close() }()
	handler := func(*web.Request) *web.Response { return web.NoContent() }
	monitor(t, logging(t, slog.LevelInfo, handler), map[string]string{"VEILLE_LOGS": "true", "VEILLE_SOCKET": socket})
	slog.Info("Order paid")

	conn, err := listener.Accept()
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = conn.Close() }()
	_ = conn.SetReadDeadline(time.Now().Add(5 * time.Second))
	var read []byte
	for buffer := make([]byte, 4096); !bytes.Contains(read, []byte("Order paid")); {
		n, err := conn.Read(buffer)
		if err != nil {
			t.Fatal(err)
		}
		read = append(read, buffer[:n]...)
	}
}

func TestAnErrorThatTheLogLeavesOutIsNotOneOfItsLines(t *testing.T) {
	options := logging(t, slog.LevelInfo, func(r *web.Request) *web.Response {
		slog.ErrorContext(r, "Order lost")

		return web.Fail(errors.New("no stock"))
	})
	var written bytes.Buffer
	options.Logger = slog.New(slog.NewTextHandler(&written, &slog.HandlerOptions{Level: slog.LevelError + 1}))
	app := monitor(t, options, withLogs)
	app.Get("/orders")
	if written.Len() > 0 {
		t.Errorf("the log has %s", &written)
	}

	frames := app.received()
	for _, line := range slices.Concat(entries(frames, "log"), entries(frames, "line")) {
		if strings.Contains(line.text("label"), "Order lost") {
			t.Errorf("got %v", line)
		}
	}
}

// The levels are those of the files that Laravel writes, whatever the channels.
func TestWhatLeavesIsWhatLaravelWrites(t *testing.T) {
	for _, levels := range []map[string]string{
		{"LOG_CHANNEL": "stderr,daily", "LOG_STDERR_LEVEL": "error", "LOG_DAILY_LEVEL": "debug", "LOG_LEVEL": "error,sms=info"},
		{"LOG_CHANNEL": "daily,stderr", "LOG_DAILY_LEVEL": "error", "LOG_STDERR_LEVEL": "error", "LOG_LEVEL": "debug,sms=info"},
		{"LOG_CHANNEL": "daily", "LOG_LEVEL": "info,go_test=error,veille/go_test=debug"},
		{"LOG_CHANNEL": "daily", "LOG_LEVEL": "info,o_test=error"},
	} {
		t.Run(fmt.Sprint(levels), func(t *testing.T) {
			folder, socket := t.TempDir(), testsocket.New(t)
			listener, err := net.Listen("unix", socket)
			if err != nil {
				t.Fatal(err)
			}
			defer func() { _ = listener.Close() }()
			sent := make(chan string, 1)
			go func() {
				conn, err := listener.Accept()
				if err != nil {
					return
				}
				contents, _ := io.ReadAll(conn)
				sent <- string(contents)
			}()
			env := map[string]string{
				"APP_ENV": "production", "APP_KEY": crypt.GenerateKey(crypt.AES256CBC), "APP_URL": "http://localhost",
				"CACHE_STORE": "memory", "VEILLE_LOGS": "true", "VEILLE_SOCKET": socket,
			}
			maps.Copy(env, levels)
			options := veille.Monitor(writingTheLogs(t, laravel.Options{
				Env:       config.NewEnv(env),
				Configure: func(cfg *config.Config, _ *config.Env) { cfg.App.BasePath = folder },
			}))
			app, err := laravel.New(options)
			if err != nil {
				t.Fatal(err)
			}
			for _, level := range []slog.Level{slog.LevelDebug, slog.LevelInfo, slog.LevelError} {
				slog.Log(t.Context(), level, "Written as "+level.String())
			}
			if err := options.TracerProvider.(interface{ Shutdown(context.Context) error }).Shutdown(t.Context()); err != nil {
				t.Fatal(err)
			}
			_ = app.Close()

			var written strings.Builder
			files, _ := filepath.Glob(filepath.Join(folder, "storage/logs/*"))
			for _, file := range files {
				contents, err := os.ReadFile(file)
				if err != nil {
					t.Fatal(err)
				}
				written.Write(contents)
			}
			lines := regexp.MustCompile(`Written as [A-Z]+`)
			want := lines.FindAllString(written.String(), -1)
			if len(want) == 0 {
				t.Fatal("Laravel wrote nothing")
			}
			equal(t, lines.FindAllString(<-sent, -1), want)
		})
	}
}
