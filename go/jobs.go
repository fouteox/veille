package veille

import (
	"context"
	"maps"
	"reflect"
	"slices"
	"sync"
	"time"

	"github.com/google/uuid"
	"go.laravel.com/queue"
	"go.opentelemetry.io/otel/attribute"

	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/stack"
)

// maxResultDelay is how long an attempt waits for its result once its span has ended. Laravel gives it at once, except
// when it could not delete or release the job.
const maxResultDelay = time.Second

// job is what an entry knows of the attempt of a job.
type job struct {
	// id is empty when Laravel will not tell the result apart: the job runs inside what dispatches it.
	id      string
	queue   string
	attempt uint16
	// waited is the time spent in the queue, 0 when it is not known.
	waited time.Duration
}

// pendingJobs are the attempts that are over, but whose result is not known yet.
type pendingJobs struct {
	jobsMu sync.Mutex
	jobs   map[string]*entry
}

// A handlers map gives the Handle method of each job of the application, by the name of the job: the only line known when
// a job returns an error.
type handlers map[string]stack.Frame

func newHandlers(jobs []any) handlers {
	known := handlers{}
	for _, job := range jobs {
		typ := reflect.TypeOf(job)
		if typ == nil {
			// Laravel refuses it.
			continue
		}
		if typ.Kind() == reflect.Pointer {
			typ = typ.Elem()
		}
		handle, ok := typ.MethodByName("Handle")
		if !ok {
			// Its receiver is a pointer.
			if handle, ok = reflect.PointerTo(typ).MethodByName("Handle"); !ok {
				continue
			}
		}
		name := typ.PkgPath() + "." + typ.Name()
		if named, ok := job.(interface{ JobName() string }); ok {
			name = named.JobName()
		}
		known[name] = stack.Declared(handle.Func.Pointer())
	}

	return known
}

func (r *recorder) beginJob(name string, trace traceContext, attributes []attribute.KeyValue) *entry {
	e := r.begin(protocol.Job, name, trace)
	e.job.attempt = 1
	if text(attributes, "messaging.system") != "sync" {
		e.job.id = text(attributes, "messaging.message.id")
		e.job.queue = text(attributes, "messaging.destination.name")
	}

	return e
}

// waitForResult keeps the entry until [recorder.jobProcessed].
func (r *recorder) waitForResult(e *entry) {
	r.jobsMu.Lock()
	defer r.jobsMu.Unlock()
	r.jobs[e.job.id] = e
	time.AfterFunc(maxResultDelay, func() { r.giveUp(e) })
}

// giveUp sends an attempt without its result, if it still waits for it.
func (r *recorder) giveUp(e *entry) {
	r.jobsMu.Lock()
	waits := r.jobs[e.job.id] == e
	if waits {
		delete(r.jobs, e.job.id)
	}
	r.jobsMu.Unlock()
	if waits {
		e.finish()
	}
}

func (r *recorder) finishPendingJobs() {
	r.jobsMu.Lock()
	pending := slices.Collect(maps.Values(r.jobs))
	r.jobsMu.Unlock()
	for _, e := range pending {
		r.giveUp(e)
	}
}

// jobProcessed gives an attempt its number and its result, which its span does not have.
func (r *recorder) jobProcessed(_ context.Context, event queue.JobProcessed) error {
	id := string(event.Job.ID)
	r.jobsMu.Lock()
	e := r.jobs[id]
	delete(r.jobs, id)
	r.jobsMu.Unlock()
	if e == nil {
		return nil
	}
	e.mu.Lock()
	e.job.attempt = uint16(min(max(event.Job.Attempt, 1), 1<<16-1))
	if dispatched, err := uuid.Parse(id); err == nil && event.Job.Attempt == 1 {
		// The identifier starts with the date of the dispatch. Two machines never have exactly the same time.
		seconds, nanoseconds := dispatched.Time().UnixTime()
		e.job.waited = max(e.startedAt.Sub(time.Unix(seconds, nanoseconds)), time.Microsecond)
	}
	if event.Outcome == queue.Released || event.Outcome == queue.Retrying {
		e.flags |= protocol.Requeued
	}
	e.mu.Unlock()
	if event.Outcome == queue.Retrying {
		// Laravel reports only the failure of the last attempt.
		e.report(e.describe(event.Err, ""))
	}
	e.finish()

	return nil
}
