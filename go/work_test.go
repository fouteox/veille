package veille_test

import (
	"cmp"
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/cache"
	"go.laravel.com/config"
	"go.laravel.com/console"
	"go.laravel.com/event"
	"go.laravel.com/queue"
	"go.laravel.com/routing"
	"go.laravel.com/schedule"
	"go.laravel.com/web"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

type sendInvoice struct{ Failures int }

func (sendInvoice) JobOptions() queue.Options { return queue.Options{Queue: "mail", Tries: 2} }

func (j sendInvoice) Handle(ctx context.Context) error {
	if queue.AttemptOf(ctx).Number() <= j.Failures {
		return errors.New("the mail server is busy")
	}

	return nil
}

func dispatching(job any) laravel.Options {
	return laravel.Options{
		Jobs: []any{sendInvoice{}},
		Routes: laravel.Routes{Web: func(route *routing.Router, _ *config.Config) {
			route.Get("/orders", func(r *web.Request) *web.Response {
				if _, err := queue.Dispatch(r, job); err != nil {
					return web.Fail(err)
				}

				return web.NoContent()
			})
		}},
	}
}

func TestAJobContinuesTheTraceOfItsRequest(t *testing.T) {
	app := monitor(t, dispatching(sendInvoice{}), nil)
	app.Get("/orders").AssertNoContent()
	time.Sleep(2 * time.Millisecond)
	app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()

	frames := app.received()
	request, job := only(t, frames, "request"), only(t, frames, "job")
	if job.number("trace_id") != request.number("trace_id") || job.number("entry_id") == request.number("entry_id") {
		t.Errorf("got %v after %v", job, request)
	}
	if !strings.HasSuffix(job.text("label"), "_test.sendInvoice") || job.text("queue") != "mail" || job.number("status") != 200 || job.number("attempt") != 1 {
		t.Errorf("got %v", job)
	}
	if waited := job.number("waited_us"); waited < 1000 || waited > 10_000_000 {
		t.Errorf("the job waited %d µs", waited)
	}
}

func TestEveryAttemptOfAJobHasItsNumberAndItsError(t *testing.T) {
	app := monitor(t, dispatching(sendInvoice{Failures: 2}), nil)
	app.Get("/orders").AssertNoContent()
	app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()

	jobs := entries(app.received(), "job")
	if len(jobs) != 2 {
		t.Fatalf("got %v, want 2 attempts", jobs)
	}
	for i, job := range jobs {
		if job.number("attempt") != uint64(i+1) || job.number("status") != 500 || job.has("requeued") != (i == 0) {
			t.Errorf("got %v", job)
		}
		if job.text("exception_class") != "*errors.errorString" || job.text("message") != "the mail server is busy" {
			t.Errorf("got %v", job)
		}
	}
	if !strings.HasPrefix(jobs[0].text("stack"), "work_test.go:") || !strings.HasSuffix(jobs[0].text("stack"), " go_test.sendInvoice.Handle") {
		t.Errorf("the stack is %q", jobs[0].text("stack"))
	}
	if jobs[0].text("stack") != jobs[1].text("stack") {
		t.Errorf("two attempts give two problems: %q and %q", jobs[0].text("stack"), jobs[1].text("stack"))
	}
	if jobs[1].number("waited_us") != 0 {
		t.Error("the wait before a second attempt is not known")
	}
}

type panicking struct{}

func (panicking) JobName() string              { return "invoices:send" }
func (panicking) JobOptions() queue.Options    { return queue.Options{Queue: "mail", Tries: 1} }
func (panicking) Handle(context.Context) error { panic("no paper") }

type refusing struct{}

func (*refusing) JobName() string              { return "invoices:refuse" }
func (*refusing) JobOptions() queue.Options    { return queue.Options{Queue: "mail", Tries: 1} }
func (*refusing) Handle(context.Context) error { return errors.New("refused") }

func TestAJobThatNamesItselfFailsWhereItsHandleMethodIs(t *testing.T) {
	for want, job := range map[string]any{"invoices:send": panicking{}, "invoices:refuse": &refusing{}} {
		t.Run(want, func(t *testing.T) {
			options := dispatching(job)
			options.Jobs = []any{job}
			app := monitor(t, options, nil)
			app.Get("/orders").AssertNoContent()
			app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()

			failed := only(t, app.received(), "job")
			if failed.text("label") != want || failed.number("status") != 500 {
				t.Errorf("got %v", failed)
			}
			if stack := failed.text("stack"); !strings.Contains(stack, "work_test.go:") || !strings.Contains(stack, "Handle") {
				t.Errorf("the stack is %q", stack)
			}
		})
	}
}

type releasedOnce struct{}

func (releasedOnce) JobOptions() queue.Options { return queue.Options{Queue: "mail", Tries: 2} }

func (releasedOnce) Handle(ctx context.Context) error {
	if queue.AttemptOf(ctx).Number() == 1 {
		return queue.Release(0)
	}

	return nil
}

func TestAReleasedJobIsASuccessThatComesBack(t *testing.T) {
	options := dispatching(releasedOnce{})
	options.Jobs = []any{releasedOnce{}}
	app := monitor(t, options, nil)
	app.Get("/orders").AssertNoContent()
	app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()

	jobs := entries(app.received(), "job")
	if len(jobs) != 2 {
		t.Fatalf("got %v, want 2 attempts", jobs)
	}
	for i, job := range jobs {
		if job.number("status") != 200 || job.has("requeued") != (i == 0) || job.has("exception") {
			t.Errorf("got %v", job)
		}
	}
}

func TestTwoAttemptsOfAJobThatEndTogetherKeepTheirOwnResults(t *testing.T) {
	for _, order := range [][]int{{0, 1}, {1, 0}} {
		t.Run(fmt.Sprint(order), func(t *testing.T) { testResultsInOrder(t, order) })
	}
}

func testResultsInOrder(t *testing.T, order []int) {
	t.Helper()
	var app *monitored
	// What two workers do, when the second one takes at once the job that the first one released.
	retry := commandFunc(func(ctx context.Context) error {
		var started []time.Time
		for range 2 {
			started = append(started, time.Now())
			_, attempt := app.provider.Tracer("test").Start(ctx, "invoices:send", trace.WithSpanKind(trace.SpanKindConsumer),
				trace.WithAttributes(attribute.String("messaging.system", "database"), attribute.String("messaging.message.id", "1")))
			attempt.End()
			time.Sleep(20 * time.Millisecond)
		}
		outcomes := []queue.Outcome{queue.Released, queue.Succeeded}
		for _, i := range order {
			result := queue.JobProcessed{Job: queue.JobInfo{ID: "1", Attempt: i + 1}, Outcome: outcomes[i], Duration: time.Since(started[i])}
			if err := event.Dispatch(ctx, result); err != nil {
				return err
			}
		}

		return nil
	})
	app = monitor(t, laravel.Options{Commands: []laravel.Command{retry}}, nil)
	app.Command("test:run").AssertSuccessful()

	jobs := entries(app.received(), "job")
	if len(jobs) != 2 {
		t.Fatalf("got %v, want 2 attempts", jobs)
	}
	slices.SortFunc(jobs, func(a, b frame) int { return cmp.Compare(a.number("start_us"), b.number("start_us")) })
	for i, job := range jobs {
		if job.number("attempt") != uint64(i+1) || job.has("requeued") != (i == 0) {
			t.Errorf("got %v", job)
		}
	}
}

type commandFunc func(ctx context.Context) error

func (commandFunc) Name() string                                          { return "test:run" }
func (commandFunc) Description() string                                   { return "Run a function" }
func (run commandFunc) Run(ctx context.Context, _ *console.Console) error { return run(ctx) }

func TestASyncJobHasNoQueue(t *testing.T) {
	app := monitor(t, dispatching(sendInvoice{}), map[string]string{"QUEUE_CONNECTION": "sync"})
	app.Get("/orders").AssertNoContent()

	job := only(t, app.received(), "job")
	if job.number("attempt") != 1 || job.text("queue") != "" || job.number("waited_us") != 0 || job.number("status") != 200 {
		t.Errorf("got %v", job)
	}
}

type importOrders struct{ err error }

func (importOrders) Name() string                                  { return "orders:import" }
func (importOrders) Description() string                           { return "Import the orders" }
func (c importOrders) Run(context.Context, *console.Console) error { return c.err }

func TestACommandIsAnEntry(t *testing.T) {
	app := monitor(t, laravel.Options{Commands: []laravel.Command{&importOrders{errors.New("no file")}}}, nil)
	app.Command("orders:import").AssertFailed()

	command := only(t, app.received(), "command")
	if command.text("label") != "orders:import" || command.number("status") != 500 || command.text("message") != "no file" || command.has("counted") {
		t.Errorf("got %v", command)
	}
}

// brokenCache is a cache whose locks panic when Veille lists the tasks.
type brokenCache struct{ cache.Store }

func (brokenCache) LockOwner(context.Context, string) (string, error) { panic("the cache is broken") }

func TestAScheduleThatCannotBeListedStopsNothing(t *testing.T) {
	app := monitor(t, laravel.Options{
		Cache: brokenCache{cache.NewMemoryStore()},
		Schedule: func(_ context.Context, s *schedule.Schedule) {
			s.Call("cleanup", func(context.Context) error { return nil }).EveryMinute().WithoutOverlapping()
		},
	}, nil)
	app.Command("schedule:run").AssertSuccessful()

	if task := only(t, app.received(), "task"); task.text("label") != "cleanup" || task.number("status") != 200 {
		t.Errorf("got %v", task)
	}
}

func TestScheduledTasksAreEntriesAndTheirNextDatesAreAnnounced(t *testing.T) {
	app := monitor(t, laravel.Options{
		Commands: []laravel.Command{&importOrders{}},
		Schedule: func(_ context.Context, s *schedule.Schedule) {
			s.Command("orders:import").EveryMinute()
			s.Call("cleanup", func(context.Context) error { return errors.New("cleanup failed") }).EveryMinute()
			s.Exec("/usr/bin/true", "secret-canary").EveryMinute()
			s.Shell("echo secret-canary").EveryMinute()
			s.Call("elsewhere", func(context.Context) error { return nil }).EveryMinute().Environments("production")
		},
	}, nil)
	app.Command("schedule:run").AssertFailed()

	frames := app.received()
	statuses := map[string]uint64{}
	for _, task := range entries(frames, "task") {
		statuses[task.text("label")] = task.number("status")
	}
	if len(statuses) != 4 || statuses["echo"] != 200 || statuses["orders:import"] != 200 || statuses["cleanup"] != 500 || statuses["true"] != 200 {
		t.Errorf("got %v", statuses)
	}
	if commands := entries(frames, "command"); len(commands) != 0 {
		t.Errorf("the scheduler and its commands are counted twice: %v", commands)
	}
	var announced []any
	for _, f := range frames {
		if tasks, ok := f["tasks"].([]any); ok {
			announced = append(announced, tasks...)
		}
	}
	if len(announced) != 4 {
		t.Fatalf("announced %v, want 4 tasks", announced)
	}
	for _, task := range announced {
		next := frame{"next": task.([]any)[1]}.number("next")
		if wait := time.Until(time.Unix(int64(next), 0)); wait < 0 || wait > time.Minute {
			t.Errorf("%v comes in %s", task, wait)
		}
	}
}
