package veille_test

import (
	"cmp"
	"context"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"maps"
	"slices"
	"strings"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/cache"
	"go.laravel.com/config"
	"go.laravel.com/console"
	"go.laravel.com/db"
	"go.laravel.com/event"
	"go.laravel.com/queue"
	"go.laravel.com/routing"
	"go.laravel.com/schedule"
	"go.laravel.com/web"
	"go.laravel.com/workflow"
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

type importing struct{}

func (importing) JobOptions() queue.Options { return queue.Options{Queue: "mail", Tries: 2} }

func (importing) Handle(ctx context.Context) error {
	_, err := db.Exec(ctx, `insert into missing select 'C:\' || ' secret-canary ' -- '`)

	return err
}

func TestEveryAttemptHidesAFailedQueryThatLaravelMisreads(t *testing.T) {
	options := dispatching(importing{})
	options.Jobs = []any{importing{}}
	app := monitor(t, options, nil)
	app.Get("/orders").AssertNoContent()
	app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()

	queries := []string{}
	for _, query := range entries(app.received(), "query") {
		if query.number("status") == 500 {
			queries = append(queries, query.text("label"))
		}
	}
	if want := []string{"[masked SQL]", "[masked SQL]"}; !slices.Equal(queries, want) {
		t.Errorf("got %q, want %q", queries, want)
	}
}

type panicking struct{}

func (panicking) JobName() string              { return "invoices:send" }
func (panicking) JobOptions() queue.Options    { return queue.Options{Queue: "mail", Tries: 1} }
func (panicking) Handle(context.Context) error { return printInvoice() }

func printInvoice() error { panic("no paper") }

type refusing struct{}

func (*refusing) JobName() string              { return "invoices:refuse" }
func (*refusing) JobOptions() queue.Options    { return queue.Options{Queue: "mail", Tries: 1} }
func (*refusing) Handle(context.Context) error { return errors.New("refused") }

func TestAJobThatNamesItselfFailsWhereItsHandleMethodIs(t *testing.T) {
	for want, test := range map[string]struct {
		job   any
		stack []string
	}{
		"invoices:send":   {panicking{}, []string{"work_test.go:", "go_test.printInvoice"}},
		"invoices:refuse": {&refusing{}, []string{"work_test.go:", "Handle"}},
	} {
		t.Run(want, func(t *testing.T) {
			options := dispatching(test.job)
			options.Jobs = []any{test.job}
			app := monitor(t, options, nil)
			app.Get("/orders").AssertNoContent()
			app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()

			failed := only(t, app.received(), "job")
			if failed.text("label") != want || failed.number("status") != 500 {
				t.Errorf("got %v", failed)
			}
			stack := failed.text("stack")
			for _, part := range test.stack {
				if !strings.Contains(stack, part) {
					t.Errorf("the stack is %q, without %q", stack, part)
				}
			}
		})
	}
}

// incomparable panics when it is compared to itself.
type incomparable struct{ fields any }

func (incomparable) Error() string { return "invalid order" }

type reporting struct{}

func (reporting) JobOptions() queue.Options { return queue.Options{Queue: "mail", Tries: 1} }

func (reporting) Handle(ctx context.Context) error {
	err := incomparable{map[string]string{"reference": "missing"}}
	laravel.Report(ctx, err)

	return err
}

func TestAnErrorThatCannotBeComparedDoesNotStopTheWorker(t *testing.T) {
	options := dispatching(reporting{})
	options.Jobs = []any{reporting{}}
	app := monitor(t, options, nil)
	app.Get("/orders").AssertNoContent()
	app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()

	jobs := entries(app.received(), "job")
	if len(jobs) != 2 || jobs[0].number("status") != 500 || jobs[0].text("message") != "invalid order" || !jobs[1].has("counted") {
		t.Errorf("got %v", jobs)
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
		for _, id := range []string{"1", "1", "2"} {
			started = append(started, time.Now())
			attempted(ctx, app, id)
			time.Sleep(100 * time.Millisecond)
		}
		// Another job is never taken for one of them, even if its date is wrong.
		other := queue.JobProcessed{Job: queue.JobInfo{ID: "2", Attempt: 3}, Duration: time.Since(started[0])}
		if err := event.Dispatch(ctx, other); err != nil {
			return err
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
	if len(jobs) != 3 {
		t.Fatalf("got %v, want 3 attempts", jobs)
	}
	slices.SortFunc(jobs, func(a, b frame) int { return cmp.Compare(a.number("start_us"), b.number("start_us")) })
	for i, job := range jobs {
		if job.number("attempt") != uint64(i+1) || job.has("requeued") != (i == 0) {
			t.Errorf("got %v", job)
		}
	}
}

func TestAnAttemptIsSentWithoutTheResultThatDoesNotCome(t *testing.T) {
	var app *monitored
	late := commandFunc(func(ctx context.Context) error {
		started := time.Now()
		attempted(ctx, app, "1")
		time.Sleep(1100 * time.Millisecond)

		return event.Dispatch(ctx, queue.JobProcessed{Job: queue.JobInfo{ID: "1", Attempt: 2}, Duration: time.Since(started)})
	})
	app = monitor(t, laravel.Options{Commands: []laravel.Command{late}}, nil)
	app.Command("test:run").AssertSuccessful()

	if job := only(t, app.received(), "job"); job.number("attempt") != 1 {
		t.Errorf("got %v, which waited for its result", job)
	}
}

// attempted runs an attempt of a job, whose result is not known yet.
func attempted(ctx context.Context, app *monitored, id string) {
	_, attempt := app.provider.Tracer("test").Start(ctx, "invoices:send", trace.WithSpanKind(trace.SpanKindConsumer),
		trace.WithAttributes(attribute.String("messaging.system", "database"), attribute.String("messaging.message.id", id)))
	attempt.End()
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

// brokenCache is a cache whose locks fail when Veille lists the tasks.
type brokenCache struct {
	cache.Store
	fail func() error
}

func (c brokenCache) LockOwner(context.Context, string) (string, error) { return "", c.fail() }

func TestAScheduleThatCannotBeListedStopsNothing(t *testing.T) {
	for name, fail := range map[string]func() error{
		"error": func() error { return errors.New("the cache is broken") },
		"panic": func() error { panic("the cache is broken") },
	} {
		t.Run(name, func(t *testing.T) {
			app := monitor(t, laravel.Options{
				Cache: brokenCache{cache.NewMemoryStore(), fail},
				Schedule: func(_ context.Context, s *schedule.Schedule) {
					s.Call("cleanup", func(context.Context) error { return nil }).EveryMinute().WithoutOverlapping()
				},
			}, nil)
			app.Command("schedule:run").AssertSuccessful()

			frames := app.received()
			if task := only(t, frames, "task"); task.text("label") != "cleanup" || task.number("status") != 200 {
				t.Errorf("got %v", task)
			}
			if tasks, ok := announced(frames); ok {
				t.Errorf("announced %v", tasks)
			}
		})
	}
}

// lockless is a cache that gives no lock.
type lockless struct{ cache.Store }

func (lockless) AcquireLock(context.Context, string, string, time.Duration) (bool, error) {
	return false, errors.New("the cache is away")
}

func TestATaskWhoseLockCannotBeReadIsAFailure(t *testing.T) {
	app := monitor(t, laravel.Options{
		Cache: lockless{cache.NewMemoryStore()},
		Schedule: func(_ context.Context, s *schedule.Schedule) {
			s.Call("cleanup", func(context.Context) error { return nil }).EveryMinute().WithoutOverlapping()
		},
	}, nil)
	app.Command("schedule:run").AssertFailed()

	if task := only(t, app.received(), "task"); task.number("status") != 500 || !strings.Contains(task.text("message"), "the cache is away") {
		t.Errorf("got %v", task)
	}
}

func TestATaskThatIsSkippedIsAnnounced(t *testing.T) {
	app := monitor(t, laravel.Options{
		Schedule: func(_ context.Context, s *schedule.Schedule) {
			s.Call("cleanup", func(context.Context) error { return nil }).EveryMinute().
				Skip(func(context.Context) (bool, error) { return true, nil })
		},
	}, nil)
	app.Command("schedule:run").AssertSuccessful()

	if tasks, _ := announced(app.received()); len(tasks) != 1 {
		t.Errorf("announced %v, want 1 task", tasks)
	}
}

// announced returns the tasks of the schedule, and whether there is one.
func announced(frames []frame) (tasks []any, ok bool) {
	for _, f := range frames {
		if tasks, ok = f["tasks"].([]any); ok {
			return tasks, true
		}
	}

	return nil, false
}

func TestAJobThatARequestTakesFromAQueueContinuesItsOwnTrace(t *testing.T) {
	const id = 0x4f1c2a9
	var app *monitored
	app = monitor(t, routes(func(route *routing.Router) {
		route.Get("/work", func(r *web.Request) *web.Response {
			state, err := trace.ParseTraceState(fmt.Sprintf("veille=%016x-100-true-false-%016x", id, 0))
			if err != nil {
				return web.Fail(err)
			}
			dispatcher := trace.NewSpanContext(trace.SpanContextConfig{TraceID: [16]byte{1}, SpanID: [8]byte{1}, TraceState: state})
			attempted(trace.ContextWithRemoteSpanContext(r, dispatcher), app, "1")

			return web.NoContent()
		})
	}), nil)
	app.Get("/work").AssertNoContent()

	if job := only(t, app.received(), "job"); job.number("trace_id") != id {
		t.Errorf("got %v", job)
	}
}

func TestTheTasksThatARequestRunsAreEntriesToo(t *testing.T) {
	var program *laravel.App
	options := routes(func(route *routing.Router) {
		route.Get("/cron", func(r *web.Request) *web.Response {
			if err := program.Call(r, console.New(nil, io.Discard, io.Discard), "schedule:run"); err != nil {
				return web.Fail(err)
			}

			return web.NoContent()
		})
	})
	options.Services = func(_ *config.Env, app *laravel.App) any {
		program = app

		return nil
	}
	options.Schedule = func(_ context.Context, s *schedule.Schedule) {
		s.Call("cleanup", func(context.Context) error { return nil }).EveryMinute()
		s.Call("prune", func(context.Context) error { return nil }).EveryMinute()
	}
	app := monitor(t, options, nil)
	app.Get("/cron").AssertNoContent()

	frames := app.received()
	if request := only(t, frames, "request"); request.text("label") != "GET /cron" {
		t.Errorf("got %v", request)
	}
	if tasks := entries(frames, "task"); len(tasks) != 2 {
		t.Errorf("got %v, want 2 tasks", tasks)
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
			// The protocol refuses a task without a name, and the others with it.
			s.Exec("true").Name("").EveryMinute()
			s.Exec("/usr/bin/true").Name("/usr/bin/true-again").EveryMinute()
			s.Call("invoices", func(context.Context) error { return printInvoice() }).EveryMinute()
			s.Exec("false").EveryMinute()
			s.Shell("KEY=secret-canary true").EveryMinute()
			// A success of the same command, typed by a person, is not sent.
			s.Command("cache:prune").EveryMinute()
			s.Call("never", func(context.Context) error { return nil }).Cron("0 0 31 2 *")
			s.Call("elsewhere", func(context.Context) error { return nil }).EveryMinute().Environments("production")
		},
	}, nil)
	app.Command("schedule:run").AssertFailed()

	frames := app.received()
	statuses := map[string]uint64{}
	for _, task := range entries(frames, "task") {
		statuses[task.text("label")] = task.number("status")
		switch task.text("label") {
		case "cleanup":
			if !task.has("exception") {
				t.Errorf("got %v", task)
			}
		case "invoices":
			if !strings.Contains(task.text("stack"), "printInvoice") {
				t.Errorf("got %v", task)
			}
		default:
			// The status of a command is enough.
			if task.has("exception") {
				t.Errorf("got %v", task)
			}
		}
	}
	want := map[string]uint64{
		"echo": 200, "orders:import": 200, "cleanup": 500, "true": 200, "/usr/bin/true-again": 200, "system command": 200,
		"cache:prune": 200, "false": 500, "invoices": 500, "unnamed task": 200,
	}
	if !maps.Equal(statuses, want) {
		t.Errorf("got %v, want %v", statuses, want)
	}
	if commands := entries(frames, "command"); len(commands) != 0 {
		t.Errorf("the scheduler and its commands are counted twice: %v", commands)
	}
	tasks, _ := announced(frames)
	if len(tasks) != len(want) {
		t.Fatalf("announced %v, want %d tasks", tasks, len(want))
	}
	for _, task := range tasks {
		if name := task.([]any)[0]; name == "" {
			t.Error("a task is announced without a name")
		}
		next := frame{"next": task.([]any)[1]}.number("next")
		if wait := time.Until(time.Unix(int64(next), 0)); wait < 0 || wait > time.Minute {
			t.Errorf("%v comes in %s", task, wait)
		}
	}
}

func TestTheTasksThatHaveTheSameNameTakeTheirSchedule(t *testing.T) {
	// It is always due, unlike the others.
	const due = "* * * * *"
	app := monitor(t, laravel.Options{
		Commands: []laravel.Command{&importOrders{}},
		Schedule: func(_ context.Context, s *schedule.Schedule) {
			s.Command("orders:import").EveryMinute()
			s.Command("orders:import").Cron("0 0 1 1 *")
			s.Call("export", func(ctx context.Context) error {
				laravel.Report(ctx, errors.New("first"))
				laravel.Report(ctx, io.ErrUnexpectedEOF)

				return nil
			}).EveryMinute()
			s.Call("export", func(context.Context) error { return nil }).Yearly()
			s.Call("cleanup", func(context.Context) error { return nil }).EveryMinute()
			s.Call("cleanup", func(context.Context) error { return nil }).EveryMinute()
			s.Call("prune", func(context.Context) error { return nil }).EveryMinute()
			s.Call("prune", func(context.Context) error { return nil }).Yearly().Environments("production")
		},
	}, nil)
	app.Command("schedule:run").AssertSuccessful()

	frames := app.received()
	var names, labels []string
	tasks, _ := announced(frames)
	for _, task := range tasks {
		names = append(names, task.([]any)[0].(string))
	}
	if want := []string{"orders:import (" + due + ")", "orders:import (0 0 1 1 *)", "export (" + due + ")", "export (0 0 1 1 *)", "cleanup", "cleanup", "prune"}; !slices.Equal(names, want) {
		t.Errorf("announced %q, want %q", names, want)
	}
	for _, task := range entries(frames, "task") {
		labels = append(labels, task.text("label"))
	}
	slices.Sort(labels)
	if want := []string{"cleanup", "cleanup", "export (" + due + ")", "export (" + due + ")", "orders:import (" + due + ")", "prune"}; !slices.Equal(labels, want) {
		t.Errorf("got the tasks %q, want %q", labels, want)
	}
}

type (
	importCatalog struct{}
	exportCatalog struct{}
)

func (importCatalog) Handle(run *workflow.Run) error { return readCatalog(run) }
func (exportCatalog) Handle(run *workflow.Run) error { return readCatalog(run) }

// readCatalog fails at each of its two attempts.
func readCatalog(run *workflow.Run) error {
	_, err := run.Step("read", func(ctx context.Context) (int, error) {
		slog.WarnContext(ctx, "Reading the catalog")
		if _, err := db.Exec(ctx, "delete from orders"); err != nil {
			return 0, err
		}

		return 0, errors.New("no catalog")
	}, workflow.Tries(2), workflow.Backoff(0))

	return err
}

func TestTheJobThatAdvancesAWorkflowHasItsName(t *testing.T) {
	options := writingTheLogs(t, laravel.Options{
		Workflows: []any{importCatalog{}, exportCatalog{}},
		Routes: laravel.Routes{Web: func(route *routing.Router, _ *config.Config) {
			route.Get("/catalogs", func(r *web.Request) *web.Response {
				for _, started := range []any{importCatalog{}, exportCatalog{}} {
					if _, err := workflow.Start(r, started); err != nil {
						return web.Fail(err)
					}
				}

				return web.NoContent()
			})
		}},
	})
	for connection, queue := range map[string]string{"database": "default", "sync": ""} {
		t.Run(connection, func(t *testing.T) {
			app := monitor(t, options, map[string]string{"QUEUE_CONNECTION": connection})
			app.Get("/catalogs").AssertNoContent()
			app.Command("queue:work --stop-when-empty").AssertSuccessful()

			frames := app.received()
			request := only(t, frames, "request")
			tries, stacks := map[string]int{}, map[string]bool{}
			for _, job := range entries(frames, "job") {
				name, ok := strings.CutPrefix(job.text("label"), "workflow github.com/fouteox/veille/go_test.")
				// Each job runs one attempt of the step, with its query.
				if !ok || job.number("trace_id") != request.number("trace_id") || job.text("queue") != queue || job.number("query_count") == 0 {
					t.Errorf("got %v", job)
				}
				tries[name]++
				if job.text("message") == "" {
					continue
				}
				stacks[job.text("stack")] = true
				equal(t, linesOf(frames, job), []string{"300 Reading the catalog"})
			}
			if want := map[string]int{"importCatalog": 2, "exportCatalog": 2}; !maps.Equal(tries, want) {
				t.Errorf("got %v tries, want %v", tries, want)
			}
			// Veille gathers the errors by their class and their function.
			if len(stacks) != 2 {
				t.Errorf("two workflows do not give two problems: %v", stacks)
			}
		})
	}
}
