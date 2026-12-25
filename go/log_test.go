package veille_test

import (
	"context"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"os"
	"strings"
	"testing"

	"github.com/google/go-cmp/cmp"
	laravel "go.laravel.com"
	"go.laravel.com/auth/social"
	"go.laravel.com/db"
	"go.laravel.com/routing"
	"go.laravel.com/schedule"
	"go.laravel.com/web"

	"github.com/fouteox/veille/go/internal/mask"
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
