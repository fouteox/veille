package veille

import (
	"cmp"
	"encoding"
	"encoding/json"
	"fmt"
	"log/slog"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/transport"
)

const (
	// gather is how long the lines wait for others: sending each one alone would cost more to the application.
	gather = 20 * time.Millisecond
	// maxJournalBytes sends the lines before that.
	maxJournalBytes = 64 << 10
	// fieldBytes is about the memory of a value of a line.
	fieldBytes = 128
)

// A journal gathers every line of the log, when the application asks for it. They leave on their own, whatever happens
// to their entry: a job that is killed has already said where it was.
type journal struct {
	transport *transport.Transport
	root      string

	mu    sync.Mutex
	lines []journalLine
	bytes int
}

type journalLine struct {
	line
	fields []mask.Field
	// trace and entry are zero for a line written outside any entry.
	trace, entry uint64
}

func (j *journal) write(l journalLine) {
	if l.fields == nil && strings.TrimSpace(l.message) == "" {
		return
	}
	j.mu.Lock()
	defer j.mu.Unlock()
	if len(j.lines) == 0 {
		time.AfterFunc(gather, j.flush)
	}
	j.lines = append(j.lines, l)
	if j.bytes += fieldBytes*(1+countFields(l.fields)) + len(l.message); j.bytes >= maxJournalBytes {
		j.send()
	}
}

func (j *journal) flush() {
	j.mu.Lock()
	defer j.mu.Unlock()
	j.send()
}

func (j *journal) send() {
	if len(j.lines) == 0 {
		return
	}
	lines, root := j.lines, j.root
	j.transport.Send(transport.Message{
		Events: len(lines), Bytes: j.bytes, GivesWay: true,
		Encode: func() []byte { return encodeJournal(lines, root) },
	})
	j.lines, j.bytes = nil, 0
}

// encodeJournal masks lines and writes their frames. Those that no entry holds are read together.
func encodeJournal(lines []journalLine, root string) (frames []byte) {
	trace, entry := newID(), newID()
	for _, l := range lines {
		text, cut := mask.LogLine(l.message, l.fields, root)
		label := protocol.NewLabel(cmp.Or(text, mask.Masked), mask.MaxMessage)
		label.Cut = cut
		frames = protocol.Detail{
			Status: uint16(l.level), Trace: cmp.Or(l.trace, trace), Entry: cmp.Or(l.entry, entry),
			StartUS: uint64(l.at.UnixMicro()), Kind: protocol.Line, SamplePercent: 100, Flags: protocol.Kept | protocol.IsDetail,
			Label: label,
		}.Append(frames)
	}

	return frames
}

func countFields(fields []mask.Field) int {
	count := len(fields)
	for _, field := range fields {
		count += countFields(field.Fields)
	}

	return count
}

// within puts fields inside groups, the first one around the others.
func within(groups []string, fields []mask.Field) []mask.Field {
	if len(fields) == 0 {
		return nil
	}
	for _, group := range slices.Backward(groups) {
		fields = []mask.Field{{Key: group, Fields: fields}}
	}

	return fields
}

// fieldsOf reads the attributes of a line at once: what they refer to may change, or hold a lot of memory.
func fieldsOf(attributes []slog.Attr) []mask.Field {
	reader := fieldReader{left: mask.MaxFields}

	return reader.fields(attributes, mask.MaxDepth)
}

// A fieldReader reads values until there are enough of them, wherever they are.
type fieldReader struct{ left int }

func (r *fieldReader) fields(attributes []slog.Attr, depth int) []mask.Field {
	fields := make([]mask.Field, 0, min(len(attributes), r.left))
	for _, a := range attributes {
		if r.left <= 0 {
			break
		}
		value := a.Value.Resolve()
		if value.Kind() == slog.KindGroup && a.Key == "" {
			fields = append(fields, r.fields(value.Group(), depth)...)
			continue
		}
		if a.Equal(slog.Attr{}) {
			continue
		}
		field := r.field(a.Key, value, depth)
		if value.Kind() == slog.KindGroup && field.Fields != nil && len(field.Fields) == 0 {
			// Every handler of slog leaves out what is empty.
			continue
		}
		fields = append(fields, field)
	}

	return fields
}

func (r *fieldReader) field(key string, value slog.Value, depth int) mask.Field {
	r.left--
	switch value.Kind() {
	case slog.KindBool, slog.KindDuration:
		return mask.Known(key, value.String())
	case slog.KindFloat64:
		return mask.Number(key, value.Float64())
	case slog.KindTime:
		return mask.Text(key, value.Time().Format(time.RFC3339Nano))
	case slog.KindString:
		return textOf(key, value.String())
	case slog.KindGroup:
		if depth <= 1 {
			return mask.Hidden(key)
		}

		return mask.Field{Key: key, Fields: r.fields(value.Group(), depth-1)}
	case slog.KindAny:
		return r.any(key, reflect.ValueOf(value.Any()), depth)
	default:
		return mask.Text(key, value.String())
	}
}

// any reads a list or a map, and nothing of what only the application knows how to write.
func (r *fieldReader) any(key string, value reflect.Value, depth int) mask.Field {
	// Not to the end: a pointer may lead to itself.
	for range mask.MaxDepth {
		if !value.IsValid() || value.Kind() == reflect.Pointer && value.IsNil() {
			return mask.Known(key, "null")
		}
		if writesItself(value) {
			return mask.Hidden(key)
		}
		if value.Kind() != reflect.Pointer && value.Kind() != reflect.Interface {
			break
		}
		value = value.Elem()
	}
	switch value.Kind() {
	case reflect.Bool:
		return mask.Known(key, strconv.FormatBool(value.Bool()))
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		return mask.Text(key, strconv.FormatInt(value.Int(), 10))
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64:
		return mask.Text(key, strconv.FormatUint(value.Uint(), 10))
	case reflect.Float32, reflect.Float64:
		return mask.Number(key, value.Float())
	case reflect.String:
		return textOf(key, value.String())
	case reflect.Slice, reflect.Array, reflect.Map:
		if value.Len() == 0 {
			return mask.Known(key, "[]")
		}
		if depth <= 1 || value.Kind() != reflect.Map && holdsCharacters(value.Type()) {
			return mask.Hidden(key)
		}

		return mask.Field{Key: key, Fields: r.items(value, depth-1)}
	default:
		return mask.Hidden(key)
	}
}

func (r *fieldReader) items(value reflect.Value, depth int) (fields []mask.Field) {
	read := func(key string, item reflect.Value) {
		fields = append(fields, r.field(key, slog.AnyValue(item.Interface()).Resolve(), depth))
	}
	if value.Kind() != reflect.Map {
		for i := 0; i < value.Len() && r.left > 0; i++ {
			read(strconv.Itoa(i), value.Index(i))
		}

		return fields
	}
	for entries := value.MapRange(); r.left > 0 && entries.Next(); {
		read(keyOf(entries.Key()), entries.Value())
	}
	slices.SortFunc(fields, func(a, b mask.Field) int { return strings.Compare(a.Key, b.Key) })

	return fields
}

// keyOf returns the name of a value in a map, unless it may be a value too.
func keyOf(key reflect.Value) string {
	for key.Kind() == reflect.Interface && !key.IsNil() {
		key = key.Elem()
	}
	switch {
	case writesItself(key):
	case key.Kind() == reflect.String:
		return textOf("", key.String()).Value
	case key.CanInt():
		return strconv.FormatInt(key.Int(), 10)
	case key.CanUint():
		return strconv.FormatUint(key.Uint(), 10)
	}

	return ""
}

// textOf does not keep the long text that a short one may be a part of.
func textOf(key, value string) mask.Field {
	field := mask.Text(key, value)
	field.Value = strings.Clone(field.Value)

	return field
}

// writesItself says that the application chose how a value is written, often to hide a part of it.
func writesItself(value reflect.Value) bool {
	// The method may belong to the pointer, as JSON calls it for what is in a list.
	return hasOwnText(value.Interface()) || hasOwnText(reflect.Zero(reflect.PointerTo(value.Type())).Interface())
}

func hasOwnText(value any) bool {
	switch value.(type) {
	case error, fmt.Formatter, fmt.Stringer, fmt.GoStringer, encoding.TextMarshaler, json.Marshaler, slog.LogValuer:
		return true
	default:
		return false
	}
}

// holdsCharacters recognizes a text in a list, as []byte or []rune.
func holdsCharacters(list reflect.Type) bool {
	switch list.Elem().Kind() {
	case reflect.Int8, reflect.Uint8, reflect.Uint16, reflect.Int32:
		return true
	default:
		return false
	}
}
