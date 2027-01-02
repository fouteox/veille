package veille

import (
	"context"
	"encoding/binary"
	"errors"
	"slices"
	"strings"
	"sync"

	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/codes"
	"go.opentelemetry.io/otel/trace"
	"go.opentelemetry.io/otel/trace/embedded"
	"go.opentelemetry.io/otel/trace/noop"

	"github.com/fouteox/veille/go/internal/protocol"
)

// tracerProvider receives the spans of Laravel, then passes them to the provider of the application, if it has one.
type tracerProvider struct {
	embedded.TracerProvider
	recorder *recorder
	next     trace.TracerProvider
}

// Tracer returns nil, as without tracing, when nobody wants the spans.
func (p *tracerProvider) Tracer(name string, options ...trace.TracerOption) trace.Tracer {
	var next trace.Tracer
	if p.next != nil {
		next = p.next.Tracer(name, options...)
	}
	if p.recorder.transport == nil {
		return next
	}

	return &tracer{recorder: p.recorder, next: next}
}

// Shutdown sends what still waits.
func (p *tracerProvider) Shutdown(ctx context.Context) error {
	next, ok := p.next.(interface{ Shutdown(context.Context) error })
	if !ok {
		return p.recorder.shutdown(ctx)
	}
	// Together: Laravel gives the same few seconds to both, and a slow Veille would take them all.
	var err error
	var veille sync.WaitGroup
	veille.Go(func() { err = p.recorder.shutdown(ctx) })
	nextErr := next.Shutdown(ctx)
	veille.Wait()

	return errors.Join(err, nextErr)
}

type tracer struct {
	embedded.Tracer
	recorder *recorder
	next     trace.Tracer
}

// Start opens an entry for a request, a job, or what runs outside of them, and adds to it the queries and the outgoing
// requests. The other spans belong to the entry of their parent.
func (t *tracer) Start(ctx context.Context, name string, options ...trace.SpanStartOption) (context.Context, trace.Span) {
	parent := entryOf(ctx)
	remote := trace.SpanContextFromContext(ctx)
	s := span{Span: noop.Span{}, entry: parent}
	if t.next != nil {
		ctx, s.Span = t.next.Start(ctx, name, options...)
	}
	config := trace.NewSpanStartConfig(options...)
	switch kind := trace.ValidateSpanKind(config.SpanKind()); {
	case kind == trace.SpanKindServer:
		// The caller of a request chooses its trace: it is not followed.
		s.entry = t.recorder.begin(protocol.Request, protocol.UnmatchedRoute, startTrace(t.recorder.samplePercent))
	case kind == trace.SpanKindConsumer:
		s.entry = t.recorder.beginJob(name, t.recorder.trace(parent, remote), config.Attributes())
	case kind == trace.SpanKindClient && parent != nil:
		parent.identify(ctx)
		if call := parent.startCall(config.Attributes(), config.Timestamp()); call != nil {
			started := &callSpan{span: s, call: call}

			return trace.ContextWithSpan(ctx, started), started
		}
	case kind == trace.SpanKindInternal && name == scheduler:
		// Its tasks are entries, even when a request runs it.
		s.entry = nil

		return trace.ContextWithSpan(ctx, &s), &s
	case kind == trace.SpanKindInternal && parent == nil:
		s.entry = t.recorder.beginCommand(name, t.recorder.trace(nil, remote))
	case kind == trace.SpanKindInternal && strings.HasPrefix(name, "workflow "):
		parent.advances(name)
	}
	if s.entry != parent {
		if !s.Span.SpanContext().IsValid() {
			s.Span = unexported{context: newSpanContext()}
		}
		opened := &openedEntry{entrySpan: entrySpan{s}}

		return context.WithValue(trace.ContextWithSpan(ctx, &opened.entrySpan), entryKey{}, s.entry), opened
	}

	// What runs inside still finds the entry of ctx.
	return ctx, s.Span
}

// trace returns the trace that a job or a command continues.
func (r *recorder) trace(parent *entry, remote trace.SpanContext) traceContext {
	if parent != nil {
		return parent.context()
	}
	if c, ok := traceContextOf(remote.TraceState()); ok {
		return c
	}

	return startTrace(r.samplePercent)
}

// unexported is a span with only an identity, which lets Laravel pass the trace to the jobs and commands. Its tracer
// provider keeps the span of the context. That of package trace replaces it by an empty one, in which Laravel records
// nothing.
type unexported struct {
	noop.Span
	context trace.SpanContext
}

func (s unexported) SpanContext() trace.SpanContext { return s.context }

func newSpanContext() trace.SpanContext {
	config := trace.SpanContextConfig{TraceFlags: trace.FlagsSampled}
	binary.BigEndian.PutUint64(config.TraceID[:8], newID())
	binary.BigEndian.PutUint64(config.TraceID[8:], newID())
	binary.BigEndian.PutUint64(config.SpanID[:], newID())

	return trace.NewSpanContext(config)
}

// span is a span of Laravel, with the entry it belongs to.
type span struct {
	trace.Span
	entry *entry
}

type entryKey struct{}

// entryOf returns the entry in progress, or nil.
func entryOf(ctx context.Context) *entry {
	current := trace.SpanFromContext(ctx)
	if s, ok := current.(interface{ current() *entry }); ok {
		return s.current()
	}
	// A span that Veille did not start, by OpenTelemetry itself or in a library, belongs to the entry around it. Laravel
	// clears the span of what it does for itself, and the span of another process is remote.
	if c := current.SpanContext(); c.IsValid() && !c.IsRemote() {
		e, _ := ctx.Value(entryKey{}).(*entry)

		return e
	}

	return nil
}

func (s *span) current() *entry { return s.entry }

// entrySpan is the span of an entry itself, as its context holds it. It cannot change the entry: the noop tracer of
// OpenTelemetry returns the span of the context instead of a new one, and the library that uses it ends this span.
type entrySpan struct{ span }

// SpanContext carries what the jobs and commands of the entry must know.
func (s *entrySpan) SpanContext() trace.SpanContext {
	return s.entry.spanContext(s.Span.SpanContext())
}

// openedEntry is the same span for Laravel, which opened it.
type openedEntry struct {
	entrySpan
	// ended is needed because an application may end a span twice, and only the first time counts.
	ended sync.Once
}

func (s *openedEntry) SetName(name string) {
	s.Span.SetName(name)
	s.entry.rename(name)
}

func (s *openedEntry) SetAttributes(attributes ...attribute.KeyValue) {
	s.Span.SetAttributes(attributes...)
	for _, a := range attributes {
		switch a.Key {
		case "http.route":
			s.entry.matchRoute()
		case "http.response.status_code":
			s.entry.setStatus(int(a.Value.AsInt64()))
		}
	}
}

func (s *openedEntry) SetStatus(code codes.Code, description string) {
	s.Span.SetStatus(code, description)
	if code == codes.Error {
		s.entry.fail()
	}
}

func (s *openedEntry) End(options ...trace.SpanEndOption) {
	s.Span.End(options...)
	s.ended.Do(s.entry.end)
}

// callSpan is the span of a query or of an outgoing request.
type callSpan struct {
	span
	call  *call
	ended sync.Once
}

// SpanContext does not tell other services about Veille. When nobody exports the spans, it is empty, and Laravel adds no
// header to the outgoing request.
func (s *callSpan) SpanContext() trace.SpanContext {
	c := s.Span.SpanContext()

	return c.WithTraceState(c.TraceState().Delete(vendor))
}

func (s *callSpan) SetAttributes(attributes ...attribute.KeyValue) {
	s.Span.SetAttributes(attributes...)
	if s.call.query == nil {
		if status, ok := find(attributes, "http.response.status_code"); ok {
			s.entry.answer(s.call, int(status.AsInt64()))
		}
	}
}

func (s *callSpan) SetStatus(code codes.Code, description string) {
	s.Span.SetStatus(code, description)
	if code == codes.Error {
		s.entry.failCall(s.call)
	}
}

func (s *callSpan) End(options ...trace.SpanEndOption) {
	s.Span.End(options...)
	s.ended.Do(func() { s.entry.endCall(s.call) })
}

func find(attributes []attribute.KeyValue, key attribute.Key) (attribute.Value, bool) {
	i := slices.IndexFunc(attributes, func(a attribute.KeyValue) bool { return a.Key == key })
	if i < 0 {
		return attribute.Value{}, false
	}

	return attributes[i].Value, true
}

func text(attributes []attribute.KeyValue, key attribute.Key) string {
	value, _ := find(attributes, key)

	return value.AsString()
}
