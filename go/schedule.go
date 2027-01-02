package veille

import (
	"cmp"
	"context"
	"path"
	"regexp"
	"slices"
	"strings"
	"sync"
	"time"

	"go.laravel.com/schedule"
	"go.opentelemetry.io/otel/trace"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/transport"
)

// maxListing is how long the application may take to list its tasks. The entries wait in the meantime, also when the
// application stops: Laravel leaves five seconds to send them.
const maxListing = 2 * time.Second

// announcements tell Veille when each task must run next, so that it notices the one that does not come.
type announcements struct {
	schedule *schedule.Schedule
	// announcing makes the tasks that start together wait until the announcement is on its way: their names depend on it.
	announcing sync.Mutex
	// announced is the last minute announced, in Unix minutes.
	announced int64
	// taskNames are those of the last announcement. Only the goroutine that sends uses them.
	taskNames taskNames
}

// taskNames are the schedules of each name. One that has several takes that of each task, which could hide another.
type taskNames map[string]map[string]bool

func (n taskNames) add(name, schedule string) {
	if n[name] == nil {
		n[name] = map[string]bool{}
	}
	n[name][schedule] = true
}

// of leaves the name of an entry that is not a task, which has no schedule.
func (n taskNames) of(name, schedule string) string {
	if schedule != "" && len(n[name]) > 1 {
		return name + " (" + schedule + ")"
	}

	return name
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
		e.update(func() {
			e.kind, e.label, e.schedule, e.onlyFailure, e.carried = protocol.Task, taskName(task), task.Expression, false, nil
		})
	}
}

// announce sends the next dates once a minute, with the first task that is due. A minute without any announces nothing,
// but nothing changes either.
func (r *recorder) announce(ctx context.Context) {
	now := time.Now()
	minute := now.Unix() / 60
	r.announcing.Lock()
	defer r.announcing.Unlock()
	if r.schedule == nil || r.announced == minute {
		return
	}
	r.announced = minute
	// Out of the entry of the task: these cache operations are not its own.
	ctx = trace.ContextWithSpanContext(context.WithoutCancel(ctx), trace.SpanContext{})
	r.transport.Send(transport.Message{Events: 1, Encode: func() []byte { return r.nextDates(ctx, now) }})
}

// nextDates returns the frame of the announcement, or nothing when the application cannot list its tasks. It runs in the
// goroutine that sends: the command may end before.
func (r *recorder) nextDates(ctx context.Context, now time.Time) []byte {
	ctx, cancel := context.WithTimeout(ctx, maxListing)
	defer cancel()
	listed, err := r.schedule.List(ctx, now)
	if err != nil {
		return nil
	}
	// Laravel will not run the others: nobody must wait for them.
	listed = slices.DeleteFunc(listed, func(task schedule.Listed) bool {
		return len(task.Environments) > 0 && !slices.Contains(task.Environments, r.environment) || task.Next.IsZero()
	})
	r.taskNames = taskNames{}
	for _, task := range listed {
		r.taskNames.add(taskName(task.TaskInfo), task.Expression)
	}
	var tasks []protocol.ScheduledTask
	for _, task := range listed {
		name, _ := mask.Line(r.taskNames.of(taskName(task.TaskInfo), task.Expression), protocol.MaxShortText)
		tasks = append(tasks, protocol.ScheduledTask{Name: name, Next: uint32(task.Next.Unix())})
	}

	return protocol.AppendSchedule(nil, uint64(now.UnixMicro()), tasks)
}

// commandName is the first word of a command line.
var commandName = regexp.MustCompile(`^[\w:./-]+(?:\s|$)`)

// taskName returns the name given by the application, masked as it may come from a loop on its customers. Otherwise it
// is the command without its arguments: a password may be among them.
func taskName(task schedule.TaskInfo) string {
	// Without a name, a task has that of its command, then its arguments. Laravel puts quotes around both if needed.
	arguments, ok := strings.CutPrefix(strings.TrimLeft(task.Name, `'"`), task.Command)
	if task.Command == "" || !ok || arguments != "" && !strings.ContainsAny(arguments[:1], " \t\n'\"") {
		return cmp.Or(mask.Free(task.Name), "unnamed task")
	}
	if name := commandName.FindString(task.Command); name != "" {
		return path.Base(strings.TrimSpace(name))
	}

	return "system command"
}
