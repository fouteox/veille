package protocol_test

import (
	"encoding/hex"
	"encoding/json"
	"os"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/google/go-cmp/cmp"
	"github.com/tinylib/msgp/msgp"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/stack"
)

type schema struct {
	Version  int                        `json:"version"`
	Stream   map[string]any             `json:"stream"`
	Trace    map[string]int             `json:"trace"`
	Statuses map[string]int             `json:"statuses"`
	Limits   map[string]int             `json:"thresholds"`
	Labels   map[string]string          `json:"labels"`
	Fields   map[string]json.RawMessage `json:"fields"`
	Kinds    map[string]int             `json:"kinds"`
	Levels   map[string]int             `json:"levels"`
	Stack    map[string]string          `json:"stack"`
	Bits     map[string]int             `json:"bits"`
	Vectors  map[string]string          `json:"stream_vectors"`
}

func readSchema(t *testing.T) schema {
	t.Helper()
	contents, err := os.ReadFile("../../../protocol/v1.json")
	if err != nil {
		t.Fatal(err)
	}
	var s schema
	if err := json.Unmarshal(contents, &s); err != nil {
		t.Fatal(err)
	}

	return s
}

func TestConstantsAreThoseOfTheProtocol(t *testing.T) {
	s := readSchema(t)
	kinds := map[string]int{
		"request": int(protocol.Request), "job": int(protocol.Job), "command": int(protocol.Command),
		"query": int(protocol.Query), "http": int(protocol.HTTP), "task": int(protocol.Task),
		"log": int(protocol.Log), "line": int(protocol.Line),
	}
	bits := map[string]int{
		"kept": int(protocol.Kept), "detail": int(protocol.IsDetail), "exception": int(protocol.Exception),
		"missing_details": int(protocol.MissingDetails), "cut_text": int(protocol.CutText), "requeued": int(protocol.Requeued),
		"background": int(protocol.Background), "counted": int(protocol.Counted),
	}
	trace := map[string]int{
		"max_details": protocol.MaxDetails, "max_detail_label_bytes": protocol.MaxQuery, "max_bytes": protocol.MaxEntryBytes,
		"max_log_lines": protocol.MaxLogLines,
	}
	// The logs of Go have no other level.
	for name, level := range map[string]int{
		"debug": protocol.Debug, "info": protocol.Info, "warning": protocol.Warning, "error": protocol.Error,
	} {
		if s.Levels[name] != level {
			t.Errorf("%s: %d in the protocol, %d here", name, s.Levels[name], level)
		}
	}
	for name, sides := range map[string][2]any{
		"kinds":      {s.Kinds, kinds},
		"bits":       {s.Bits, bits},
		"trace":      {s.Trace, trace},
		"statuses":   {s.Statuses, map[string]int{"error_only": protocol.ErrorOnly, "no_answer": protocol.NoAnswer}},
		"thresholds": {s.Limits, map[string]int{"slow_us": protocol.SlowUS, "repeats": protocol.Repeats, "failed_status": protocol.Failed}},
		"labels": {s.Labels, map[string]string{
			"unmatched_route": protocol.UnmatchedRoute, "masked_message": mask.Masked, "logged_error": protocol.LoggedError,
		}},
		"frame":  {s.Stream["max_event_bytes"], float64(protocol.MaxFrameBytes)},
		"socket": {s.Stream["default_socket"], protocol.DefaultSocket},
		"losses": {"." + s.Stream["losses_extension"].(string), protocol.LossesSuffix},
	} {
		if diff := cmp.Diff(sides[0], sides[1]); diff != "" {
			t.Errorf("%s (-protocol +package):\n%s", name, diff)
		}
	}
	for field, limit := range map[string]int{
		"label": protocol.MaxLabel, "exception_class": protocol.MaxShortText, "message": mask.MaxMessage,
		"stack": protocol.MaxStack, "queue": protocol.MaxShortText, "server": protocol.MaxShortText,
		"release": protocol.MaxShortText, "repeat_location": protocol.MaxShortText, "application": protocol.MaxShortText,
	} {
		var bounds []any
		if err := json.Unmarshal(s.Fields[field], &bounds); err != nil {
			t.Fatal(err)
		}
		if got := int(bounds[2].(float64)); got != limit {
			t.Errorf("%s: %d bytes in the protocol, %d here", field, got, limit)
		}
	}
}

func TestTheWordsOfAStackAreThoseOfTheProtocol(t *testing.T) {
	words := readSchema(t).Stack
	own := stack.Frame{Function: "app.F" + strings.Repeat("f", 1000), File: "/srv/app/run.go", Line: 7}
	inside := stack.Frame{Function: "net/http.Get", File: "/usr/local/go/src/net/http/client.go", Line: 1}
	outside := stack.Frame{Function: "main.main", File: "/home/dev/tool/run.go", Line: 4}
	long := slices.Repeat([]stack.Frame{own}, 9)
	for word, frames := range map[string][]stack.Frame{
		"internal": {own, inside},
		"external": {own, outside},
		// The function of the last call has a line too.
		"one_omitted": long,
		"omitted":     append(slices.Clone(long), inside),
	} {
		got, _ := stack.New("/srv/app", "app").Format(frames)
		if words[word] == "" || !strings.Contains(got, "\n"+words[word]) {
			t.Errorf("%s: %q is missing from %.60q…", word, words[word], got)
		}
	}
}

func TestFramesAreThoseOfTheProtocol(t *testing.T) {
	const start = 1_700_000_000_000_000
	request := protocol.NewLabel("GET /orders", protocol.MaxLabel)
	query := protocol.NewLabel(`select * from "users" where "id" = ?`, protocol.MaxQuery)
	host := protocol.NewLabel("*.api.test:8443", protocol.MaxShortText)
	header := func(kind protocol.Kind, label protocol.Label, status uint16, flags protocol.Flags) protocol.Header {
		return protocol.Header{
			Status: status, DurationUS: 1000, Trace: 9, Entry: 7, StartUS: start,
			Kind: kind, SamplePercent: 100, Flags: flags, Label: label,
		}
	}
	entry := protocol.Entry{Header: header(protocol.Request, request, 200, protocol.Kept)}

	queries := entry
	queries.QueryCount, queries.QueryUS, queries.RepeatMax, queries.RepeatKey = 2, 5, 2, query.Key
	calls := entry
	calls.HTTPCount, calls.HTTPUS = 2, 80
	job := protocol.Entry{
		Header:  header(protocol.Job, protocol.NewLabel(`App\Jobs\Send`, protocol.MaxLabel), 500, protocol.Kept|protocol.Requeued),
		Attempt: 2, WaitedUS: 1_500_000, User: 0x0123456789abcdef, Queue: "high", Server: "web-1", Release: "4f1c2a9",
	}
	command := protocol.Entry{Header: header(protocol.Command, protocol.NewLabel("artisan report", protocol.MaxLabel), 200, protocol.Kept|protocol.Counted)}
	exception := protocol.Entry{Header: header(protocol.Request, request, 500, protocol.Kept|protocol.Exception)}
	exception.QueryCount, exception.RepeatMax, exception.RepeatKey = 1, 1, query.Key
	exception.Class, exception.Message = "LogicException", "Order ? refused"
	exception.Stack = "app/Order.php:12\ncaused by: LogicException app/Order.php:12"
	detail := func(kind protocol.Kind, label protocol.Label, status uint16, durationUS uint64, startUS uint64) protocol.Detail {
		h := header(kind, label, status, protocol.Kept|protocol.IsDetail)
		h.DurationUS, h.StartUS = durationUS, startUS

		return protocol.Detail(h)
	}
	failed := entry
	failed.Status = 500
	known := query
	known.Text = ""

	for name, frame := range map[string][]byte{
		"entry":              entry.Append(nil),
		"entry_failed":       failed.Append(nil),
		"entry_with_queries": queries.Append(nil),
		"entry_with_http":    calls.Append(nil),
		"job":                job.Append(nil),
		"command":            command.Append(nil),
		"exception":          exception.Append(nil),
		"query_repeated":     detail(protocol.Query, known, 200, 3, start+97).Append(nil),
		"query_refused":      detail(protocol.Query, query, 500, 0, start).Append(nil),
		"http":               detail(protocol.HTTP, host, 204, 40, start).Append(nil),
		"log":                detail(protocol.Log, protocol.NewLabel("Stock is low, one left", mask.MaxMessage), protocol.Warning, 0, start).Append(nil),
		"application":        protocol.AppendApplication(nil, "Shop"),
		"schedule": protocol.AppendSchedule(nil, start, []protocol.ScheduledTask{
			{Name: "backup", Next: 1_700_006_400}, {Name: "artisan report", Next: 1_700_000_060},
		}),
	} {
		t.Run(name, func(t *testing.T) {
			want, err := hex.DecodeString(readSchema(t).Vectors[name])
			if err != nil {
				t.Fatal(err)
			}
			if diff := cmp.Diff(values(t, want), values(t, frame)); diff != "" {
				t.Errorf("-protocol +package:\n%s", diff)
			}
		})
	}
}

func TestALabelKeepsTheKeyOfItsWholeText(t *testing.T) {
	text := strings.Repeat("a", 300)

	whole, cut := protocol.NewLabel(text, 300), protocol.NewLabel(text, 255)

	if whole.Cut || !cut.Cut || len(cut.Text) != 255 {
		t.Errorf("cut = %v and %v, %d bytes", whole.Cut, cut.Cut, len(cut.Text))
	}
	if whole.Key != cut.Key {
		t.Error("the key changed with the length")
	}
}

func TestAScheduleFillsAFrameAndNoMore(t *testing.T) {
	for length := 1; length <= protocol.MaxShortText; length++ {
		tasks := make([]protocol.ScheduledTask, protocol.MaxFrameBytes/length+1)
		for i := range tasks {
			tasks[i] = protocol.ScheduledTask{Name: strings.Repeat("a", length), Next: 1<<32 - 1}
		}

		frame := protocol.AppendSchedule(nil, 1<<63, tasks)

		size, left := len(frame)-2, len(tasks)-len(values(t, frame)[3].([]any))
		// A task takes eight bytes at most beside its name: its array, the length of its name, then its date.
		if size > protocol.MaxFrameBytes || left > 0 && size+length+8 <= protocol.MaxFrameBytes {
			t.Fatalf("%d bytes and %d tasks left out, with names of %d bytes", size, left, length)
		}
	}
}

// values decodes a frame, whatever the width of its integers and lengths.
func values(t *testing.T, frame []byte) []any {
	t.Helper()
	if length := int(frame[0])<<8 | int(frame[1]); length != len(frame)-2 {
		t.Fatalf("the prefix says %d bytes, there are %d", length, len(frame)-2)
	}
	decoded, rest, err := msgp.ReadIntfBytes(frame[2:])
	if err != nil || len(rest) > 0 {
		t.Fatalf("%v, %d bytes left", err, len(rest))
	}

	return normalize(decoded).([]any)
}

func normalize(value any) any {
	if list, ok := value.([]any); ok {
		for i := range list {
			list[i] = normalize(list[i])
		}

		return list
	}
	if v := reflect.ValueOf(value); v.CanInt() {
		return uint64(v.Int())
	} else if v.CanUint() {
		return v.Uint()
	}

	return value
}
