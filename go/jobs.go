package veille

import (
	"context"
	"encoding/binary"
	"reflect"
	"slices"
	"sync"
	"time"
	"uuid"

	"go.laravel.com/queue"
	"go.opentelemetry.io/otel/attribute"

	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/stack"
)

// advance is the job that advances a workflow, whichever it is.
const advance = "laravel.workflow.advance"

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
	// expiry ends the wait for the result.
	expiry *time.Timer
}

// pendingJobs are the attempts that are over, but whose result is not known yet: about as many as this process has
// workers. There may be two of a job: Laravel releases it before the end of its attempt, and another worker may already
// have run it again.
type pendingJobs struct {
	jobsMu sync.Mutex
	jobs   []*entry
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

// advances names the job that advances a workflow after this workflow, which is known only once it is read.
func (e *entry) advances(workflow string) {
	e.update(func() {
		if e.kind == protocol.Job && e.label == advance {
			e.label = workflow
		}
	})
}

// waitForResult keeps the entry until [recorder.jobProcessed].
func (r *recorder) waitForResult(e *entry) {
	r.jobsMu.Lock()
	defer r.jobsMu.Unlock()
	r.jobs = append(r.jobs, e)
	e.job.expiry = time.AfterFunc(maxResultDelay, func() { r.giveUp(e) })
}

// takeResult returns the attempt of a job that started the closest to a time, which does not wait any more, or nil.
func (r *recorder) takeResult(id string, startedAt time.Time) *entry {
	r.jobsMu.Lock()
	defer r.jobsMu.Unlock()
	distance := func(e *entry) time.Duration { return e.startedAt.Sub(startedAt).Abs() }
	var closest *entry
	for _, e := range r.jobs {
		if e.job.id == id && (closest == nil || distance(e) < distance(closest)) {
			closest = e
		}
	}
	if closest != nil {
		r.stopWaiting(closest)
	}

	return closest
}

// giveUp sends an attempt without its result, if it still waits for it.
func (r *recorder) giveUp(e *entry) {
	r.jobsMu.Lock()
	waited := r.stopWaiting(e)
	r.jobsMu.Unlock()
	if waited {
		e.finish()
	}
}

// stopWaiting says whether the entry was waiting. It is called with the lock.
func (r *recorder) stopWaiting(e *entry) bool {
	i := slices.Index(r.jobs, e)
	if i < 0 {
		return false
	}
	e.job.expiry.Stop()
	r.jobs = slices.Delete(r.jobs, i, i+1)

	return true
}

func (r *recorder) finishPendingJobs() {
	r.jobsMu.Lock()
	pending := slices.Clone(r.jobs)
	r.jobsMu.Unlock()
	for _, e := range pending {
		r.giveUp(e)
	}
}

// jobProcessed gives an attempt its number and its result, which its span does not have.
func (r *recorder) jobProcessed(_ context.Context, event queue.JobProcessed) error {
	id := string(event.Job.ID)
	// Two attempts that end together may give their results in any order: their start tells them apart.
	e := r.takeResult(id, time.Now().Add(-event.Duration))
	if e == nil {
		return nil
	}
	e.mu.Lock()
	e.job.attempt = uint16(min(max(event.Job.Attempt, 1), 1<<16-1))
	if dispatched, err := uuid.Parse(id); err == nil && event.Job.Attempt == 1 {
		// The identifier starts with the date of the dispatch, in milliseconds on 48 bits. Two machines never have exactly
		// the same time.
		milliseconds := binary.BigEndian.Uint64(dispatched[:]) >> 16
		e.job.waited = max(e.startedAt.Sub(time.UnixMilli(int64(milliseconds))), time.Microsecond)
	}
	if event.Outcome == queue.Released || event.Outcome == queue.Retrying {
		e.flags |= protocol.Requeued
	}
	e.mu.Unlock()
	if event.Outcome == queue.Retrying {
		// Laravel reports only the failure of the last attempt.
		e.report(e.describe(event.Err))
	}
	e.finish()

	return nil
}
