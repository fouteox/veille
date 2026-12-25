// Package protocol writes the frames of protocol/v1.json: MessagePack arrays, each after its length on two bytes.
package protocol

import (
	"cmp"
	"encoding/binary"

	"github.com/tinylib/msgp/msgp"
	"github.com/zeebo/xxh3"

	"github.com/fouteox/veille/go/internal/mask"
)

const (
	version = 1

	typeEntry       = 1
	typeDetail      = 2
	typeSchedule    = 3
	typeApplication = 4
)

// Limits of the server, in bytes unless stated otherwise.
const (
	MaxFrameBytes = 16_384
	// MaxEntryBytes is the size of an entry with all its details.
	MaxEntryBytes = 131_072
	// MaxDetails is a number of queries and outgoing requests.
	MaxDetails = 1000
	// MaxLogLines is how many lines of the log precede an error.
	MaxLogLines  = 20
	MaxLabel     = 4096
	MaxQuery     = 12_288
	MaxShortText = 255
	MaxStack     = 8192
)

const (
	// ErrorOnly is the status of an error sent on its own: another entry tells how the execution ended.
	ErrorOnly = 100
	// NoAnswer is the status of an outgoing request that got no response.
	NoAnswer = 599
	// SlowUS is the duration, in microseconds, beyond which an entry always keeps its details.
	SlowUS = 1_000_000
	// Repeats is how many times an entry runs a query before it is a repeated one.
	Repeats = 5
	// Failed is the status from which an entry failed.
	Failed = 500
	// UnmatchedRoute names the requests that no route takes.
	UnmatchedRoute = "HTTP (unmatched route)"
	// LoggedError is the class of an error that the application logs without reporting it, whatever the language.
	LoggedError = "Log::error"
	// DefaultSocket is where Veille listens.
	DefaultSocket = "/run/veille/events.sock"
	// LossesSuffix ends the path of the file where the packages count what they could not send.
	LossesSuffix = ".lost"
)

// Levels of a line of the log, sent as its status.
const (
	Debug   = 100
	Info    = 200
	Warning = 300
	Error   = 400
)

// Kind is what an event describes.
type Kind uint8

// Kinds of entries, then of details.
const (
	Request Kind = 1
	Job     Kind = 2
	Command Kind = 3
	Task    Kind = 6

	Query Kind = 4
	HTTP  Kind = 5
	Log   Kind = 7
	// Line is a line of the log that is sent whatever happens to its entry. This package does not send any yet.
	Line Kind = 8
)

// Flags are the bits of an event.
type Flags uint8

// Bits of [Flags].
const (
	Kept Flags = 1 << iota
	IsDetail
	Exception
	MissingDetails
	CutText
	Requeued
	Background
	Counted
)

// A Label is the name of an event, with the key that gathers those of the same name.
type Label struct {
	Key  uint64
	Text string
	Cut  bool
}

// NewLabel names an event after text, which is already masked. The key is that of the whole text.
func NewLabel(text string, maxBytes int) Label {
	line, cut := mask.Line(text, maxBytes)

	return Label{Key: Key(text), Text: line, Cut: cut}
}

// Key identifies a masked text. Zero means that there is none.
func Key(text string) uint64 {
	return cmp.Or(xxh3.HashString(text), 1)
}

// Header holds what entries and details have in common.
type Header struct {
	Status        uint16
	DurationUS    uint64
	Trace, Entry  uint64
	StartUS       uint64
	Kind          Kind
	SamplePercent uint8
	Flags         Flags
	Label         Label
}

func (h Header) append(b []byte, frameType uint8) []byte {
	if h.Label.Cut {
		h.Flags |= CutText
	}
	b = msgp.AppendUint8(b, version)
	b = msgp.AppendUint8(b, frameType)
	b = msgp.AppendUint16(b, h.Status)
	b = appendUint32(b, h.DurationUS)
	b = msgp.AppendUint64(b, h.Trace)
	b = msgp.AppendUint64(b, h.Entry)
	b = msgp.AppendUint64(b, h.StartUS)
	b = msgp.AppendUint8(b, uint8(h.Kind))
	b = msgp.AppendUint64(b, h.Label.Key)
	b = msgp.AppendUint8(b, h.SamplePercent)
	b = msgp.AppendUint8(b, uint8(h.Flags))

	return msgp.AppendString(b, h.Label.Text)
}

// An Entry is a request, job, command or scheduled task. Its texts are already masked and cut.
type Entry struct {
	Header
	QueryCount, QueryUS  uint64
	RepeatMax, RepeatKey uint64
	HTTPCount, HTTPUS    uint64
	Attempt              uint16
	WaitedUS             uint64
	User                 uint64
	Class                string
	Message              string
	Stack                string
	Queue                string
	Server               string
	Release              string
	RepeatLocation       string
}

// Append adds the frame of the entry to b.
func (e Entry) Append(b []byte) []byte {
	return appendFrame(b, 28, func(b []byte) []byte {
		b = e.append(b, typeEntry)
		b = appendUint32(b, e.QueryCount)
		b = msgp.AppendUint64(b, e.QueryUS)
		b = appendUint32(b, e.RepeatMax)
		b = msgp.AppendUint64(b, e.RepeatKey)
		b = appendUint32(b, e.HTTPCount)
		b = msgp.AppendUint64(b, e.HTTPUS)
		b = msgp.AppendUint16(b, e.Attempt)
		b = msgp.AppendUint64(b, e.WaitedUS)
		b = msgp.AppendUint64(b, e.User)
		for _, text := range []string{e.Class, e.Message, e.Stack, e.Queue, e.Server, e.Release, e.RepeatLocation} {
			b = msgp.AppendString(b, text)
		}

		return b
	})
}

// A Detail is a query, an outgoing request or a line of the log of an entry. Without the text of its label, it has the
// one of an earlier detail with the same key.
type Detail Header

// Append adds the frame of the detail to b.
func (d Detail) Append(b []byte) []byte {
	return appendFrame(b, 12, func(b []byte) []byte { return Header(d).append(b, typeDetail) })
}

// A ScheduledTask tells when a task must run next, in Unix seconds.
type ScheduledTask struct {
	Name string
	Next uint32
}

// AppendSchedule adds to b the frame that announces tasks. Those that a frame cannot hold are left out.
func AppendSchedule(b []byte, startUS uint64, tasks []ScheduledTask) []byte {
	// The longest header: an array, three integers, then the length of the list.
	const header = 1 + 1 + 1 + 9 + 3
	size := header
	for i, task := range tasks {
		size += len(msgp.AppendUint32(msgp.AppendString(msgp.AppendArrayHeader(nil, 2), task.Name), task.Next))
		if size > MaxFrameBytes {
			tasks = tasks[:i]
			break
		}
	}

	return appendFrame(b, 4, func(b []byte) []byte {
		b = msgp.AppendUint8(b, version)
		b = msgp.AppendUint8(b, typeSchedule)
		b = msgp.AppendUint64(b, startUS)
		b = msgp.AppendArrayHeader(b, uint32(len(tasks)))
		for _, task := range tasks {
			b = msgp.AppendArrayHeader(b, 2)
			b = msgp.AppendString(b, task.Name)
			b = msgp.AppendUint32(b, task.Next)
		}

		return b
	})
}

// AppendApplication adds to b the frame that names the application of the next ones, unless the name is empty.
func AppendApplication(b []byte, name string) []byte {
	if name == "" {
		return b
	}

	return appendFrame(b, 3, func(b []byte) []byte {
		b = msgp.AppendUint8(b, version)
		b = msgp.AppendUint8(b, typeApplication)

		return msgp.AppendString(b, name)
	})
}

// appendFrame adds an array of n values to b, after the length of the whole.
func appendFrame(b []byte, n uint32, values func(b []byte) []byte) []byte {
	start := len(b)
	b = values(msgp.AppendArrayHeader(append(b, 0, 0), n))
	binary.BigEndian.PutUint16(b[start:], uint16(len(b)-start-2))

	return b
}

// appendUint32 adds a value that the protocol holds in 32 bits, or the largest one.
func appendUint32(b []byte, value uint64) []byte {
	return msgp.AppendUint32(b, uint32(min(value, 1<<32-1)))
}
