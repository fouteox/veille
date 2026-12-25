package veille

import (
	"cmp"
	"context"
	"errors"
	"fmt"
	"log/slog"
	"slices"
	"strings"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/queue"
	"go.laravel.com/schedule"
	"go.laravel.com/web"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/stack"
)

// loggedError is the class of an error that the application logs without reporting it, whatever the language.
const loggedError = "Log::error"

// framework is the module of Laravel.
const framework = "go.laravel.com"

// A report is an error of an entry. It is masked only when it is sent.
type report struct {
	at      time.Time
	err     error // nil for a logged one
	class   string
	message string
	frames  []stack.Frame
	// lines are what the application logged before it.
	lines []line
}

// same tells an error that comes again: alone, inside another one, or with the same calls as in a loop.
func (r *report) same(other *report) bool {
	return r.err != nil && other.err != nil && contains(r.err, other.err) ||
		r.class == other.class && slices.Equal(r.frames, other.frames)
}

// contains is [errors.Is] for any error of the application. Comparing two errors panics when they hold a map or a slice in
// an interface.
func contains(err, target error) (found bool) {
	defer func() { _ = recover() }()

	return errors.Is(err, target)
}

// report adds an error to the entry. The last one is its own, and the others are sent apart.
func (e *entry) report(r *report) {
	e.mu.Lock()
	defer e.mu.Unlock()
	r.lines = slices.Clip(e.log)
	if e.finished {
		// What the application still does after its response.
		e.sendAlone(r)
		return
	}
	e.errors = slices.DeleteFunc(e.errors, func(known *report) bool {
		if !r.same(known) {
			return known.err == nil
		}
		if len(known.frames) > len(r.frames) {
			r.frames = known.frames
		}
		if contains(r.err, known.err) {
			// It is the same one, which went on its way since then.
			r.lines = known.lines
		}

		return true
	})
	if len(e.errors) > maxFollowUps {
		e.errors = e.errors[:maxFollowUps]
	}
	e.errors = append(e.errors, r)
}

// logError adds an error logged without being reported. Only the first is kept, so that a loop costs nothing, and a
// reported error replaces it: it is often the same one.
func (e *entry) logError(message string, frames func() []stack.Frame) {
	e.mu.Lock()
	known := len(e.errors) > 0 || e.finished && e.followUps >= maxFollowUps
	e.mu.Unlock()
	if !known {
		e.report(&report{at: time.Now(), class: loggedError, message: message, frames: frames()})
	}
}

// locate keeps the line that Laravel gives to the error that it reports next.
func (e *entry) locate(message, location string) {
	e.mu.Lock()
	defer e.mu.Unlock()
	e.locations = map[string]string{message: location}
}

// report receives the errors that Laravel reports: those that fail a request, a job, a command or a task, and those that
// the application gives to laravel.Report.
func (r *recorder) report(ctx context.Context, err error) {
	e := entryOf(ctx)
	if e == nil {
		return
	}
	if request, ok := ctx.(*web.Request); ok {
		// The error may come from a middleware that runs before that of Veille.
		e.handledBy(request)
	}
	reported := e.describe(err)
	e.report(reported)
	r.remember(e, protocol.Error, reported.message)
}

// describe finds where an error comes from. An error of Go does not know it: the calls are those of a panic, of the query
// or request that failed, or of the function that reports it. Otherwise, only the line that Laravel knows is left.
// The error of a query also gives its SQL as written, which tells whether Laravel misread it.
func (e *entry) describe(err error) *report {
	if failed, ok := errors.AsType[*db.QueryError](err); ok {
		e.hideQueries(func(c *call) bool { return c.status == failedQuery && mask.Misread(failed.SQL, c.query.dialect) })
	}
	r := &report{at: time.Now(), err: err, class: errorType(err), message: err.Error()}
	e.mu.Lock()
	failure := e.failure.Frames()
	returned := stack.At(e.locations[r.message], cmp.Or(e.handler, e.label))
	if e.kind == protocol.Job {
		// Laravel tells the line of a job only for its last attempt: all of them must be one problem.
		returned = cmp.Or(e.recorder.handlers[e.label], stack.Frame{Function: e.label + ".Handle"})
	}
	e.mu.Unlock()
	switch calls := reporter(stack.Callers().Frames()); {
	case panicStack(err) != nil:
		r.frames = stack.ParsePanic(string(panicStack(err)))
	case len(failure) > 0 && comesFromCall(err):
		r.frames = failure
	case calls != nil:
		r.frames = calls
	default:
		r.frames = []stack.Frame{returned}
	}

	return r
}

func panicStack(err error) []byte {
	if p, ok := errors.AsType[*web.PanicError](err); ok {
		return p.Stack
	}
	if p, ok := errors.AsType[*queue.PanicError](err); ok {
		return p.Stack
	}
	if p, ok := errors.AsType[*schedule.PanicError](err); ok {
		return p.Stack
	}

	return nil
}

func comesFromCall(err error) bool {
	if _, ok := errors.AsType[*db.QueryError](err); ok {
		return true
	}
	if _, ok := errors.AsType[*httpclient.StatusError](err); ok {
		return true
	}
	_, ok := errors.AsType[*httpclient.ConnectionError](err)

	return ok
}

// reporter returns the calls that led the application to report an error itself, or nil when Laravel does it.
func reporter(frames []stack.Frame) []stack.Frame {
	for i, frame := range frames[:max(len(frames)-1, 0)] {
		reports := fromFramework(frame.Function) && strings.HasSuffix(frame.Function, ".Report")
		if reports && !fromFramework(frames[i+1].Function) {
			return frames[i+1:]
		}
	}

	return nil
}

// fromFramework tells a function of Laravel.
func fromFramework(function string) bool {
	pkg := stack.Package(function)

	return pkg == framework || strings.HasPrefix(pkg, framework+"/")
}

// errorType returns the type of an error, beneath the context that fmt.Errorf adds.
func errorType(err error) string {
	for {
		name := fmt.Sprintf("%T", err)
		next := errors.Unwrap(err)
		if name != "*fmt.wrapError" || next == nil {
			return name
		}
		err = next
	}
}

func (r *recorder) maskReport(report *report) (class, message, calls string, cut bool) {
	class, cutClass := mask.Line(report.class, protocol.MaxShortText)
	message, cutMessage := mask.Masked, false
	if !r.maskMessages {
		message, cutMessage = mask.Message(report.message, r.root)
	}
	calls, cutCalls := r.stacks.Format(report.frames)

	return class, message, calls, cutClass || cutMessage || cutCalls
}

// logHandler sees what the application logs, before next writes it.
func (r *recorder) logHandler(next slog.Handler) slog.Handler {
	return logHandler{next, r}
}

type logHandler struct {
	slog.Handler
	recorder *recorder
}

// Enabled does not let the level of the logs hide an error.
func (h logHandler) Enabled(ctx context.Context, level slog.Level) bool {
	return level >= slog.LevelError || h.Handler.Enabled(ctx, level)
}

func (h logHandler) Handle(ctx context.Context, record slog.Record) error {
	if e := entryOf(ctx); e != nil {
		h.recorder.handle(e, record)
	}
	if !h.Handler.Enabled(ctx, record.Level) {
		return nil
	}

	return h.Handler.Handle(ctx, record)
}

func (h logHandler) WithAttrs(attributes []slog.Attr) slog.Handler {
	return logHandler{h.Handler.WithAttrs(attributes), h.recorder}
}

func (h logHandler) WithGroup(name string) slog.Handler {
	return logHandler{h.Handler.WithGroup(name), h.recorder}
}

// handle keeps an error that is only logged, and the lines that will tell what precedes the next one. Laravel also logs
// what it is about to report, with the line that failed, which it tells nowhere else.
func (r *recorder) handle(e *entry, record slog.Record) {
	function := ""
	if source := record.Source(); source != nil {
		function = source.Function
	}
	isOwn := fromFramework(function)
	if isOwn && record.Level < slog.LevelWarn {
		// Each query and request that it runs, with addresses that may hold a secret.
		return
	}
	reported, location, message := false, "", record.Message
	record.Attrs(func(a slog.Attr) bool {
		switch a.Key {
		case "type":
			reported = true
		case "location":
			location = a.Value.String()
		}
		if cause, ok := a.Value.Resolve().Any().(error); ok {
			// Unlike its Error method, it accepts a nil pointer, as the logs do.
			message += ": " + fmt.Sprint(cause)
		}

		return true
	})
	if record.Level >= slog.LevelError {
		switch {
		case !isOwn:
			e.logError(message, func() []stack.Frame { return since(function, stack.Callers().Frames()) })
		case reported:
			// The report that follows adds its line.
			e.locate(record.Message, location)
			return
		case stack.Package(function) == framework+"/schedule":
			// The scheduler logs the command that failed, which its task already tells.
			return
		default:
			e.logError(message, func() []stack.Frame { return nil })
		}
	}
	r.remember(e, levelOf(record.Level), message)
}

// levelOf returns the level of the protocol for a level of Go, or the nearest one below.
func levelOf(level slog.Level) int {
	switch {
	case level < slog.LevelInfo:
		return protocol.Debug
	case level < slog.LevelWarn:
		return protocol.Info
	case level < slog.LevelError:
		return protocol.Warning
	}

	return protocol.Error
}

// remember keeps a line of the log for the next error of the entry. After its own error, which it does not precede.
// Masked entirely, it would say nothing.
func (r *recorder) remember(e *entry, level int, message string) {
	if r.maskMessages {
		return
	}
	if len(message) > mask.MaxMessageRead {
		// One byte more says that it is cut. The copy lets the rest of the text go.
		message = strings.Clone(message[:mask.MaxMessageRead+1])
	}
	e.mu.Lock()
	defer e.mu.Unlock()
	// A line never changes once written: the errors share those that they have in common.
	e.log = append(e.log, line{at: time.Now(), level: level, message: message})
	e.log = e.log[max(len(e.log)-protocol.MaxLogLines, 0):]
}

// since returns the calls from function, which wrote to the log.
func since(function string, frames []stack.Frame) []stack.Frame {
	i := slices.IndexFunc(frames, func(f stack.Frame) bool { return f.Function == function })

	return frames[max(i, 0):]
}
