package veille_test

import (
	"context"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"io"
	"maps"
	"net"
	"os"
	"path/filepath"
	"sync"
	"testing"

	"github.com/tinylib/msgp/msgp"
	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/db/sqlite"
	"go.laravel.com/laraveltest"
	"go.laravel.com/queue"
	"go.laravel.com/schema"
	"go.opentelemetry.io/otel/trace"

	veille "github.com/fouteox/veille/go"
	"github.com/fouteox/veille/go/internal/testsocket"
)

// A frame holds the fields of an event, by their names in the protocol.
type frame map[string]any

func (f frame) number(field string) uint64 {
	switch value := f[field].(type) {
	case uint64:
		return value
	case int64:
		return uint64(value)
	}

	return 0
}

func (f frame) text(field string) string {
	text, _ := f[field].(string)

	return text
}

func (f frame) has(bit string) bool { return f.number("flags")&uint64(protocolSchema().Bits[bit]) != 0 }

var protocolSchema = sync.OnceValue(func() (s struct {
	Arrays map[string][]string `json:"arrays"`
	Kinds  map[string]uint64   `json:"kinds"`
	Bits   map[string]int      `json:"bits"`
},
) {
	contents, err := os.ReadFile("../protocol/v1.json")
	if err == nil {
		err = json.Unmarshal(contents, &s)
	}
	if err != nil {
		panic(err)
	}

	return s
})

// A monitored is an application under test, with the Veille it talks to.
type monitored struct {
	*laraveltest.Client
	t        *testing.T
	provider trace.TracerProvider
	shutdown func(context.Context) error
	listener net.Listener
	frames   chan []frame
}

// monitor starts an application with Veille installed, on a database of its own with the tables of the queue.
func monitor(t *testing.T, options laravel.Options, settings map[string]string) *monitored {
	t.Helper()
	socket := testsocket.New(t)
	listener, err := net.Listen("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = listener.Close() })
	m := &monitored{t: t, listener: listener, frames: make(chan []frame, 1)}
	go m.receive()

	options.Drivers = []db.Driver{sqlite.Driver}
	options.Migrations = []db.Migration{{Name: "tables", Run: func(ctx context.Context) error {
		if err := queue.CreateTables(ctx); err != nil {
			return err
		}

		return schema.Create(ctx, "orders", func(table *schema.Blueprint) {
			table.ID()
			table.String("reference")
		})
	}}}
	env := map[string]string{
		"VEILLE_SOCKET": socket, "VEILLE_SERVER_NAME": "web-1", "VEILLE_RELEASE": "4f1c2a9",
		"DATABASE_URL": "sqlite:" + filepath.Join(t.TempDir(), "app.sqlite"), "QUEUE_CONNECTION": "database",
	}
	maps.Copy(env, settings)
	options = veille.Monitor(options)
	m.provider = options.TracerProvider
	m.shutdown = options.TracerProvider.(interface{ Shutdown(context.Context) error }).Shutdown
	m.Client = laraveltest.New(t, options, laraveltest.Env(env))
	m.Command("migrate").AssertSuccessful()

	return m
}

// receive reads what the application sends, until a connection without any frame.
func (m *monitored) receive() {
	var received []frame
	defer func() { m.frames <- received }()
	for {
		conn, err := m.listener.Accept()
		if err != nil {
			return
		}
		contents, err := io.ReadAll(conn)
		_ = conn.Close()
		if err != nil || len(contents) == 0 {
			return
		}
		received = append(received, decode(m.t, contents)...)
	}
}

// decode returns the events of a connection, each with the name of its application.
func decode(t *testing.T, contents []byte) (frames []frame) {
	t.Helper()
	var application any
	for len(contents) > 0 {
		end := 2 + int(binary.BigEndian.Uint16(contents))
		value, _, err := msgp.ReadIntfBytes(contents[2:end])
		if err != nil {
			t.Error(err)
			return frames
		}
		contents = contents[end:]
		values := value.([]any)
		decoded := frame{}
		for i, name := range protocolSchema().Arrays[fmt.Sprint(values[1])] {
			decoded[name] = values[i]
		}
		if name, ok := decoded["application"]; ok {
			application = name
			continue
		}
		decoded["application"] = application
		frames = append(frames, decoded)
	}

	return frames
}

// received stops the recording, as an application does when it ends, and returns what Veille got.
func (m *monitored) received() []frame {
	m.t.Helper()
	if err := m.shutdown(m.t.Context()); err != nil {
		m.t.Fatal(err)
	}
	last, err := net.Dial("unix", m.listener.Addr().String())
	if err != nil {
		m.t.Fatal(err)
	}
	_ = last.Close()

	return <-m.frames
}

// entries returns the entries of a kind, and calls the queries and outgoing requests.
func entries(frames []frame, kind string) (found []frame) {
	for _, f := range frames {
		if f.number("kind") == protocolSchema().Kinds[kind] {
			found = append(found, f)
		}
	}

	return found
}

// only returns the single entry of a kind.
func only(t *testing.T, frames []frame, kind string) frame {
	t.Helper()
	found := entries(frames, kind)
	if len(found) != 1 {
		t.Fatalf("%d entries of kind %s, want 1, among %v", len(found), kind, frames)
	}

	return found[0]
}
