package veille

import (
	"cmp"
	"net/url"
	"slices"
	"strings"
	"sync"
	"time"

	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/stack"
	"github.com/fouteox/veille/go/internal/transport"
)

const (
	// maxSQLBytes is the size of the queries held until the end of an entry.
	maxSQLBytes = 1 << 20
	// maxLocated is how many repeated queries of an entry say which line runs them.
	maxLocated = 16
	// maxFollowUps is how many errors are sent on their own for one entry. A loop must not send thousands.
	maxFollowUps = 10
	// entryBytes, callBytes, reportBytes and lineBytes are about the memory of an entry alone, of a call, of an error and
	// of a line of the log.
	entryBytes  = 1024
	callBytes   = 128
	reportBytes = 8 << 10
	lineBytes   = 48
)

// An entry is a request, job, command or scheduled task in progress, with its queries and outgoing requests. Several
// goroutines may work for it. Once finished, nothing that the goroutine that sends reads changes any more.
type entry struct {
	recorder  *recorder
	id        uint64
	startedAt time.Time

	mu    sync.Mutex
	trace traceContext
	// userID is the user of the trace, to compute its fingerprint only once.
	userID string
	// carried is the trace as spanContext gives it, or nil when it has changed.
	carried *trace.TraceState
	kind    protocol.Kind
	label   string
	// schedule is when a task runs, as a cron expression.
	schedule string
	flags    protocol.Flags
	job      job
	// onlyFailure says that a success teaches nothing and is not worth sending.
	onlyFailure bool
	matched     bool
	// handler is the function of the route.
	handler  string
	status   int
	failed   bool
	duration time.Duration
	finished bool

	queryCount, httpCount uint64
	queryTime, httpTime   time.Duration
	queries               map[queryText]*query
	calls                 []*call
	sqlBytes, located     int
	// failure is where the last query or outgoing request that failed comes from.
	failure   stack.Calls
	locations map[string]string
	errors    []*report
	followUps int
	// log is the last lines of the log, which also precede what fails after the entry, and lines those that are sent with
	// it.
	log, lines []line
}

// A line is what the application wrote to its log, without its attributes.
type line struct {
	at      time.Time
	level   int
	message string
}

// failedQuery is the status of a query that failed.
const failedQuery = protocol.Failed

type queryText struct{ dialect, sql string }

// A query is a text that an entry ran, whatever its values.
type query struct {
	queryText
	count uint64
	// callers led to the fifth execution. They tell which line of the application repeats this query.
	callers stack.Calls
}

// A call is one execution of a query, or an outgoing request when query is nil.
type call struct {
	query     *query
	host      string
	startedAt time.Time
	duration  time.Duration
	// status is 0 for an outgoing request still in progress.
	status uint16
}

func (r *recorder) begin(kind protocol.Kind, label string, trace traceContext) *entry {
	return &entry{recorder: r, id: newID(), startedAt: time.Now(), kind: kind, label: label, trace: trace}
}

// update changes the entry, unless it is finished.
func (e *entry) update(change func()) {
	e.mu.Lock()
	defer e.mu.Unlock()
	if !e.finished {
		change()
	}
}

// rename names a request after its route, which is known only at its end.
func (e *entry) rename(name string) {
	e.update(func() {
		if e.kind == protocol.Request {
			e.label = name
		}
	})
}

func (e *entry) matchRoute() {
	e.update(func() { e.matched = true })
}

func (e *entry) setStatus(status int) {
	e.update(func() { e.status = status })
}

func (e *entry) fail() {
	e.update(func() { e.failed = true })
}

func (e *entry) setUser(id string) {
	e.update(func() {
		if e.kind == protocol.Request && id != e.userID {
			e.userID, e.trace.user, e.carried = id, e.recorder.fingerprint(id), nil
		}
	})
}

// context is what the jobs and commands started by this entry must know.
func (e *entry) context() traceContext {
	e.mu.Lock()
	defer e.mu.Unlock()

	return e.lockedContext()
}

func (e *entry) lockedContext() traceContext {
	c := e.trace
	c.scheduled = e.kind == protocol.Task

	return c
}

// spanContext adds this context to the trace state of own. Laravel asks for it before each query.
func (e *entry) spanContext(own trace.SpanContext) trace.SpanContext {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.carried == nil {
		state, err := own.TraceState().Insert(vendor, e.lockedContext().String())
		if err != nil {
			return own
		}
		e.carried = &state
	}

	return own.WithTraceState(*e.carried)
}

// transactions are the statements that only surround the queries of the application.
var transactions = []string{"BEGIN", "START", "COMMIT", "ROLLBACK", "SAVEPOINT", "RELEASE"}

// startCall counts a query or an outgoing request. It returns nil for anything else, such as a cache operation.
func (e *entry) startCall(attributes []attribute.KeyValue, startedAt time.Time) *call {
	if startedAt.IsZero() {
		startedAt = time.Now()
	}
	switch dialect := text(attributes, "db.system.name"); dialect {
	case "postgresql", "mysql", "mariadb", "sqlite":
		if slices.Contains(transactions, text(attributes, "db.operation.name")) {
			return nil
		}

		return e.startQuery(queryText{dialect, text(attributes, "db.query.text")}, startedAt)
	}
	if _, request := find(attributes, "http.request.method"); request {
		if address, err := url.Parse(text(attributes, "url.full")); err == nil {
			return e.startRequest(strings.ToLower(address.Host), startedAt)
		}
	}

	return nil
}

func (e *entry) startQuery(text queryText, startedAt time.Time) *call {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.finished {
		return nil
	}
	e.queryCount++
	if len(text.sql) > mask.MaxSQL {
		// One byte more says that it is cut. The copy lets the rest of the text go.
		text.sql = strings.Clone(text.sql[:mask.MaxSQL+1])
	}
	q := e.queries[text]
	if q == nil {
		if e.sqlBytes+len(text.sql) > maxSQLBytes {
			return &call{query: &query{}, startedAt: startedAt}
		}
		e.sqlBytes += len(text.sql)
		if e.queries == nil {
			e.queries = map[queryText]*query{}
		}
		q = &query{queryText: text}
		e.queries[text] = q
	}
	q.count++
	if q.count == protocol.Repeats && e.located < maxLocated {
		e.located++
		q.callers = stack.Callers()
	}

	return e.addCall(&call{query: q, startedAt: startedAt, status: 200})
}

func (e *entry) startRequest(host string, startedAt time.Time) *call {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.finished {
		// Nobody counts it, but its span must still hide Veille from the other service.
		return &call{}
	}
	e.httpCount++

	return e.addCall(&call{host: host, startedAt: startedAt})
}

func (e *entry) addCall(c *call) *call {
	if len(e.calls) < protocol.MaxDetails {
		e.calls = append(e.calls, c)
	}

	return c
}

// answer keeps the status of a request, and its duration so far: the application may read the response after the entry.
func (e *entry) answer(c *call, status int) {
	e.update(func() { c.status, c.duration = uint16(status), time.Since(c.startedAt) })
}

// failCall keeps the calls that led to a query or a request that failed: the error of Go will not tell them.
func (e *entry) failCall(c *call) {
	callers := stack.Callers()
	e.update(func() {
		e.failure = callers
		if c.query != nil {
			c.status = failedQuery
		}
	})
}

// hideQueries masks as a whole the queries that may be the one that Laravel misread. Nothing tells which one it is.
func (e *entry) hideQueries(isCandidate func(*call) bool) {
	e.update(func() {
		for _, c := range e.calls {
			if c.query != nil && isCandidate(c) {
				c.query.sql = ""
			}
		}
	})
}

func (e *entry) endCall(c *call) {
	e.update(func() {
		c.duration = time.Since(c.startedAt)
		if c.query != nil {
			e.queryTime += c.duration
		} else {
			c.status = cmp.Or(c.status, protocol.NoAnswer)
			e.httpTime += c.duration
		}
	})
}

// end is called when the span of the entry ends. The result of a job comes right after.
func (e *entry) end() {
	e.update(func() { e.duration = time.Since(e.startedAt) })
	if e.job.id != "" {
		e.recorder.waitForResult(e)
		return
	}
	e.finish()
}

// finish sends the entry, then the errors that it reported before the last one.
func (e *entry) finish() {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.finished {
		return
	}
	e.finished = true
	if e.kind == protocol.Request && !e.matched {
		e.label = protocol.UnmatchedRoute
	}
	if e.status == 0 {
		e.status = 200
		if e.failed {
			e.status = protocol.Failed
		}
	}
	if e.onlyFailure && e.status < protocol.Failed && len(e.errors) == 0 {
		return
	}
	if len(e.errors) > 0 || e.status >= protocol.Failed || e.duration > protocol.SlowUS*time.Microsecond {
		e.trace.samplePercent, e.trace.kept = 100, true
	}
	if len(e.errors) > 0 {
		e.lines = e.errors[len(e.errors)-1].lines
	} else if e.status >= protocol.Failed {
		e.lines = e.log
	}
	last := max(len(e.errors)-1, 0)
	others := e.errors[:last]
	// What waits holds only what it counts: its own error, whose text the locations repeat.
	e.errors, e.locations = slices.Clone(e.errors[last:]), nil
	e.recorder.send(e)
	for _, other := range others {
		e.sendAlone(other)
	}
}

// sendAlone sends an error in another entry of the same trace, with the same name, that is already counted.
func (e *entry) sendAlone(r *report) {
	if e.followUps++; e.followUps > maxFollowUps {
		return
	}
	trace := e.trace
	trace.samplePercent, trace.kept = 100, true
	e.recorder.send(&entry{
		recorder: e.recorder, id: newID(), startedAt: r.at, trace: trace, kind: e.kind, label: e.label, schedule: e.schedule, job: e.job,
		flags: e.flags | protocol.Counted, status: protocol.ErrorOnly, errors: []*report{r}, lines: r.lines, finished: true,
	})
}

func (r *recorder) send(e *entry) {
	events := 1 + len(e.lines)
	if e.trace.kept {
		events += len(e.calls)
	}
	size := entryBytes + e.sqlBytes + cap(e.calls)*callBytes
	for _, r := range e.errors {
		// It may hold the whole response of another service.
		r.err = nil
		size += reportBytes + len(r.message)
	}
	// Those in both count twice, which only makes the limit safer.
	for _, line := range slices.Concat(e.log, e.lines) {
		size += lineBytes + len(line.message)
	}
	r.transport.Send(transport.Message{Events: events, Bytes: size, Encode: e.encode})
}
