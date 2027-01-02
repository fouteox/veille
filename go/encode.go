package veille

import (
	"cmp"
	"net/http"
	"slices"
	"time"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
)

// maxCachedQueries is how many masked queries a process keeps, and maxCachedBytes the size of their texts.
const (
	maxCachedQueries = 1024
	maxCachedBytes   = 4 << 20
)

// unknown names what the application left without a name. The protocol refuses an empty one.
const unknown = "[unknown]"

// encode masks a finished entry and writes its frames, then those of its queries and outgoing requests. It runs in the
// goroutine that sends.
func (e *entry) encode() []byte {
	log := e.encodeLog()
	calls, sent := e.encodeCalls(protocol.MaxEntryBytes - protocol.MaxFrameBytes - len(log))
	frame := protocol.Entry{
		Header:     e.header(e.kind, protocol.NewLabel(cmp.Or(e.recorder.taskNames.of(e.label, e.schedule), unknown), protocol.MaxLabel), e.status, e.startedAt, e.duration, e.flags),
		QueryCount: e.queryCount, QueryUS: microseconds(e.queryTime),
		HTTPCount: e.httpCount, HTTPUS: microseconds(e.httpTime),
		Attempt: e.job.attempt, WaitedUS: microseconds(e.job.waited), User: e.trace.user,
		Server: e.recorder.server, Release: e.recorder.release,
	}
	frame.Queue, _ = mask.Line(mask.Queue(e.job.queue), protocol.MaxShortText)
	frame.RepeatKey, frame.RepeatMax, frame.RepeatLocation = e.mostRepeated()
	frame.RepeatLocation, _ = mask.Line(frame.RepeatLocation, protocol.MaxShortText)
	if e.trace.kept && sent < e.queryCount+e.httpCount {
		frame.Flags |= protocol.MissingDetails
	}
	for _, r := range e.errors {
		var cut bool
		if frame.Class, frame.Message, frame.Stack, cut = e.recorder.maskReport(r); cut {
			frame.Flags |= protocol.CutText
		}
		frame.Flags |= protocol.Exception
	}

	return slices.Concat(frame.Append(nil), log, calls)
}

// labels are those already sent in the entry: after that, their key is enough.
type labels map[uint64]bool

func (l labels) once(label protocol.Label) protocol.Label {
	if l[label.Key] {
		label.Text = ""
	}
	l[label.Key] = true

	return label
}

// encodeLog returns the frames of the lines that precede the error. They come before those of the calls, which can fill
// the entry.
func (e *entry) encodeLog() (frames []byte) {
	known := labels{}
	for _, line := range e.lines {
		text, cut := mask.Message(line.message, e.recorder.root)
		label := protocol.NewLabel(text, mask.MaxMessage)
		label.Cut = cut
		frames = protocol.Detail(e.header(protocol.Log, known.once(label), line.level, line.at, 0, protocol.IsDetail)).Append(frames)
	}

	return frames
}

// encodeCalls returns the frames of the calls that fit in maxBytes, and how many there are.
func (e *entry) encodeCalls(maxBytes int) (frames []byte, sent uint64) {
	if !e.trace.kept {
		return nil, 0
	}
	known := labels{}
	for _, c := range e.calls {
		if c.status == 0 {
			// It has not ended yet.
			continue
		}
		kind, label := protocol.HTTP, protocol.NewLabel(mask.Host(c.host), protocol.MaxShortText)
		if c.query != nil {
			kind, label = protocol.Query, e.recorder.queryLabel(c.query.queryText)
		}
		size := len(frames)
		frames = protocol.Detail(e.header(kind, known.once(label), int(c.status), c.startedAt, c.duration, protocol.IsDetail)).Append(frames)
		if len(frames) > maxBytes {
			return frames[:size], sent
		}
		sent++
	}

	return frames, sent
}

func (e *entry) header(kind protocol.Kind, label protocol.Label, status int, startedAt time.Time, duration time.Duration, flags protocol.Flags) protocol.Header {
	if e.trace.kept {
		flags |= protocol.Kept
	}
	if status > protocol.NoAnswer {
		// Some sites answer 999 to what they take for a robot. The protocol stops where HTTP does.
		status = http.StatusInternalServerError
	}

	return protocol.Header{
		Status: uint16(status), DurationUS: microseconds(duration), Trace: e.trace.id, Entry: e.id,
		StartUS: uint64(startedAt.UnixMicro()), Kind: kind, SamplePercent: e.trace.samplePercent, Flags: flags, Label: label,
	}
}

// mostRepeated returns the key of the query that this entry ran the most, how many times, and the line of the
// application that repeats it. It leaves out the queries that no such line runs: those of a session store or of a rate
// limiter, for example, which nobody can fix.
func (e *entry) mostRepeated() (key, count uint64, location string) {
	type repeated struct {
		count    uint64
		located  bool
		location string
	}
	masked := map[uint64]*repeated{}
	for _, q := range e.queries {
		// Two texts may differ only by the length of a list.
		text := e.recorder.queryLabel(q.queryText).Key
		same := masked[text]
		if same == nil {
			same = &repeated{}
			masked[text] = same
		}
		same.count += q.count
		if q.callers != nil {
			same.located = true
			same.location = cmp.Or(same.location, e.recorder.stacks.CallSite(q.callers.Frames()))
		}
	}
	for candidate, r := range masked {
		internal := r.located && r.location == ""
		if !internal && (r.count > count || r.count == count && candidate < key) {
			key, count, location = candidate, r.count, r.location
		}
	}

	return key, count, location
}

func (r *recorder) queryLabel(text queryText) protocol.Label {
	if label, ok := r.queryLabels[text]; ok {
		return label
	}
	r.cachedBytes += len(text.sql)
	if r.queryLabels == nil || len(r.queryLabels) >= maxCachedQueries || r.cachedBytes > maxCachedBytes {
		r.queryLabels, r.cachedBytes = map[queryText]protocol.Label{}, len(text.sql)
	}
	masked, cut := mask.SQL(text.sql, text.dialect)
	label := protocol.NewLabel(masked, protocol.MaxQuery)
	label.Cut = label.Cut || cut
	r.queryLabels[text] = label

	return label
}

func microseconds(d time.Duration) uint64 {
	return uint64(max(d, 0) / time.Microsecond)
}
