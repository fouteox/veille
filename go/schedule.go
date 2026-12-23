package veille

import (
	"context"
	"path"
	"regexp"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"go.laravel.com/schedule"
	"go.opentelemetry.io/otel/trace"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/transport"
)

// maxListing is how long the application may take to list its tasks.
const maxListing = 5 * time.Second

// announcements tell Veille when each task must run next, so that it notices the one that does not come.
type announcements struct {
	schedule *schedule.Schedule
	// announced is the last minute announced, in Unix minutes.
	announced atomic.Int64
	running   sync.WaitGroup
}

func (r *recorder) keepSchedule(_ context.Context, s *schedule.Schedule) {
	r.schedule = s
}

func (r *recorder) taskStarting(ctx context.Context, event schedule.TaskStarting) error {
	r.beginTask(ctx, event.Task)

	return nil
}

func (r *recorder) taskSkipped(ctx context.Context, _ schedule.TaskSkipped) error {
	r.announce(ctx)

	return nil
}

// taskFailed is the only event of a task whose locks could not be read.
func (r *recorder) taskFailed(ctx context.Context, event schedule.TaskFailed) error {
	r.beginTask(ctx, event.Result.Task)

	return nil
}

// beginTask says that the entry that Laravel has just opened is a task.
func (r *recorder) beginTask(ctx context.Context, task schedule.TaskInfo) {
	r.announce(ctx)
	if e := entryOf(ctx); e != nil {
		e.mu.Lock()
		defer e.mu.Unlock()
		e.kind, e.label, e.onlyFailure, e.carried = protocol.Task, taskName(task), false, nil
	}
}

// announce sends the next dates once a minute, with the first task that is due. A minute without any announces nothing,
// but nothing changes either.
func (r *recorder) announce(ctx context.Context) {
	now := time.Now()
	minute := now.Unix() / 60
	if last := r.announced.Load(); r.schedule == nil || last == minute || !r.announced.CompareAndSwap(last, minute) {
		return
	}
	// Out of the entry of the task: these cache operations are not its own.
	ctx = trace.ContextWithSpanContext(context.WithoutCancel(ctx), trace.SpanContext{})
	r.running.Go(func() {
		ctx, cancel := context.WithTimeout(ctx, maxListing)
		defer cancel()
		listed, err := r.schedule.List(ctx, now)
		if err != nil {
			return
		}
		var tasks []protocol.ScheduledTask
		for _, task := range listed {
			// Laravel will not run the others: nobody must wait for them.
			if len(task.Environments) > 0 && !slices.Contains(task.Environments, r.environment) || task.Next.IsZero() {
				continue
			}
			name, _ := mask.Line(taskName(task.TaskInfo), protocol.MaxShortText)
			tasks = append(tasks, protocol.ScheduledTask{Name: name, Next: uint32(task.Next.Unix())})
		}
		r.transport.Send(transport.Message{Events: 1, Encode: func() []byte {
			return protocol.AppendSchedule(nil, uint64(now.UnixMicro()), tasks)
		}})
	})
}

func (r *recorder) waitForAnnouncements(ctx context.Context) {
	done := make(chan struct{})
	go func() {
		defer close(done)
		r.running.Wait()
	}()
	select {
	case <-done:
	case <-ctx.Done():
	}
}

// commandName is the first word of a command line.
var commandName = regexp.MustCompile(`^[\w:./-]+(?:\s|$)`)

// taskName returns the name given by the application, masked as it may come from a loop on its customers. Otherwise it
// is the command without its arguments: a password may be among them.
func taskName(task schedule.TaskInfo) string {
	if task.Command == "" || !strings.HasPrefix(strings.TrimLeft(task.Name, `'"`), task.Command) {
		return mask.Free(task.Name)
	}
	if name := commandName.FindString(task.Command); name != "" {
		return path.Base(strings.TrimSpace(name))
	}

	return "system command"
}
