package veille

import (
	"cmp"
	"fmt"
	"math/rand/v2"

	"go.opentelemetry.io/otel/trace"
)

// vendor is the member of the W3C trace state that Laravel passes, with the rest of the trace, to the jobs and commands
// that an entry starts.
const vendor = "veille"

// A traceContext is what an entry shares with the jobs and commands it starts.
type traceContext struct {
	id uint64
	// samplePercent is the share of the traces that keep their details, and kept says whether this one does. The
	// first entry decides for the whole trace.
	samplePercent uint8
	kept          bool
	// scheduled says that a scheduled task starts this command, and already counts it.
	scheduled bool
	// user is the fingerprint of the user, 0 when there is none.
	user uint64
}

func startTrace(samplePercent uint8) traceContext {
	return traceContext{id: newID(), samplePercent: samplePercent, kept: rand.UintN(100) < uint(samplePercent)}
}

const traceContextFormat = "%016x-%d-%t-%t-%016x"

func (c traceContext) String() string {
	return fmt.Sprintf(traceContextFormat, c.id, c.samplePercent, c.kept, c.scheduled, c.user)
}

// traceContextOf reads what another process put in the trace state.
func traceContextOf(state trace.TraceState) (traceContext, bool) {
	var c traceContext
	if _, err := fmt.Sscanf(state.Get(vendor), traceContextFormat, &c.id, &c.samplePercent, &c.kept, &c.scheduled, &c.user); err != nil {
		return traceContext{}, false
	}

	return c, c.id != 0 && c.samplePercent <= 100
}

// newID returns an identifier. Zero means that there is none.
func newID() uint64 {
	return cmp.Or(rand.Uint64(), 1)
}
