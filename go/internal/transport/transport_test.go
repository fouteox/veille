package transport_test

import (
	"bytes"
	"context"
	"encoding/binary"
	"io"
	"net"
	"os"
	"path/filepath"
	"slices"
	"testing"
	"time"

	"github.com/fouteox/veille/go/internal/testsocket"
	"github.com/fouteox/veille/go/internal/transport"
)

// frame is a frame of the protocol with n bytes of content.
func frame(n int) []byte {
	return append(binary.BigEndian.AppendUint16(nil, uint16(n)), bytes.Repeat([]byte{'a'}, n)...)
}

func message(frames ...[]byte) transport.Message {
	return transport.Message{Events: len(frames), Encode: func() []byte { return bytes.Join(frames, nil) }}
}

// newSocket returns the path of a socket beside the file of the losses, as Veille leaves it to the other accounts: they can
// only write in it.
func newSocket(t *testing.T) string {
	t.Helper()
	socket := testsocket.New(t)
	if err := os.WriteFile(socket+".lost", nil, 0o200); err != nil {
		t.Fatal(err)
	}

	return socket
}

func listen(t *testing.T, path string) net.Listener {
	t.Helper()
	listener, err := net.Listen("unix", path)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = listener.Close() })

	return listener
}

func accept(t *testing.T, listener net.Listener) net.Conn {
	t.Helper()
	conn, err := listener.Accept()
	if err != nil {
		t.Fatal(err)
	}
	if err := conn.SetReadDeadline(time.Now().Add(5 * time.Second)); err != nil {
		t.Fatal(err)
	}

	return conn
}

func receive(t *testing.T, conn net.Conn, want []byte) {
	t.Helper()
	got := make([]byte, len(want))
	if _, err := io.ReadFull(conn, got); err != nil || !bytes.Equal(got, want) {
		t.Fatalf("%v: received %d bytes, want %d", err, len(got), len(want))
	}
}

func shutdown(t *testing.T, sender *transport.Transport) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := sender.Shutdown(ctx); err != nil {
		t.Fatal(err)
	}
}

// losses returns the count that Veille reads when it is back.
func losses(t *testing.T, socket string) int {
	t.Helper()
	if err := os.Chmod(socket+".lost", 0o600); err != nil {
		t.Fatal(err)
	}
	contents, err := os.ReadFile(socket + ".lost")
	if err != nil {
		t.Fatal(err)
	}
	total := 0
	for ; len(contents) >= 4; contents = contents[4:] {
		total += int(binary.BigEndian.Uint32(contents))
	}

	return total
}

func TestWhatIsSentArrivesInOrder(t *testing.T) {
	socket := newSocket(t)
	listener := listen(t, socket)
	sender := transport.New(socket, nil)

	sender.Send(message(frame(3), frame(40_000)))
	sender.Send(message(frame(5)))

	receive(t, accept(t, listener), bytes.Join([][]byte{frame(3), frame(40_000), frame(5)}, nil))
	shutdown(t, sender)
	if lost := losses(t, socket); lost != 0 {
		t.Errorf("%d events lost", lost)
	}
}

func TestShutdownSendsWhatWaits(t *testing.T) {
	socket := newSocket(t)
	listener := listen(t, socket)
	sender := transport.New(socket, nil)
	for range 100 {
		sender.Send(message(frame(10)))
	}

	shutdown(t, sender)
	shutdown(t, sender)

	receive(t, accept(t, listener), bytes.Repeat(frame(10), 100))
}

func TestARestartOfVeilleIsNotNoticed(t *testing.T) {
	socket := newSocket(t)
	greeting := frame(4)
	first := listen(t, socket)
	sender := transport.New(socket, greeting)
	sender.Send(message(frame(1)))
	conn := accept(t, first)
	receive(t, conn, append(greeting, frame(1)...))
	_ = conn.Close()
	_ = first.Close()

	second := listen(t, socket)
	sender.Send(message(frame(2)))

	receive(t, accept(t, second), append(greeting, frame(2)...))
	shutdown(t, sender)
	if lost := losses(t, socket); lost != 0 {
		t.Errorf("%d events lost", lost)
	}
}

func TestLossesAreCountedWhileVeilleIsAway(t *testing.T) {
	socket := newSocket(t)
	sender := transport.New(socket, frame(4))

	sender.Send(message(frame(1), frame(2)))
	sender.Send(message(frame(3)))
	sender.Send(transport.Message{Events: 4, Encode: func() []byte { panic("unreadable") }})
	shutdown(t, sender)

	if lost := losses(t, socket); lost != 7 {
		t.Errorf("%d events counted, want 7", lost)
	}
}

func TestLossesAreCountedBeforeVeilleHasEverStarted(t *testing.T) {
	socket := testsocket.New(t)
	sender := transport.New(socket, nil)

	sender.Send(message(frame(1), frame(2)))
	shutdown(t, sender)

	if lost := losses(t, socket); lost != 2 {
		t.Errorf("%d events counted, want 2", lost)
	}
}

func TestTheFileOfTheLossesStopsGrowing(t *testing.T) {
	socket := newSocket(t)
	const full = 1 << 20
	if err := os.Truncate(socket+".lost", full); err != nil {
		t.Fatal(err)
	}
	sender := transport.New(socket, nil)
	sender.Send(message(frame(1)))
	shutdown(t, sender)

	if info, err := os.Stat(socket + ".lost"); err != nil || info.Size() != full {
		t.Errorf("%v bytes, %v", info.Size(), err)
	}
}

func TestOnlyWhatIsEncodedCanBeLost(t *testing.T) {
	socket := newSocket(t)
	sender := transport.New(socket, nil)

	sender.Send(transport.Message{Events: 5, Encode: func() []byte { return bytes.Join([][]byte{frame(1), frame(2)}, nil) }})
	shutdown(t, sender)

	if lost := losses(t, socket); lost != 2 {
		t.Errorf("%d events counted, want 2", lost)
	}
}

func TestNobodyWaitsWhenVeilleIsStuck(t *testing.T) {
	socket := newSocket(t)
	listener := listen(t, socket)
	sender := transport.New(socket, nil)
	sender.Send(message(frame(1)))
	conn := accept(t, listener)
	receive(t, conn, frame(1))
	const messages = 5000
	large := message(frame(60_000))

	started := time.Now()
	for range messages {
		sender.Send(large)
	}
	if elapsed := time.Since(started); elapsed > time.Second {
		t.Errorf("the application waited %v", elapsed)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if err := sender.Shutdown(ctx); err == nil {
		t.Error("the end did not say that events are missing")
	}

	// The kernel took a few of them. The background may not know yet that it took the very first one.
	if lost := losses(t, socket); lost < messages-100 || lost > messages+1 {
		t.Errorf("%d events counted out of %d", lost, messages)
	}
}

func TestAnEventIsLostOnlyOnce(t *testing.T) {
	const messages = 3
	stopped, cancel := context.WithCancel(context.Background())
	cancel()
	for wait := range 300 * time.Microsecond / time.Microsecond {
		socket := newSocket(t)
		sender := transport.New(socket, nil)
		for range messages {
			sender.Send(message(frame(1)))
		}
		// It gives up while the background loses the same messages.
		time.Sleep(wait * time.Microsecond)
		_ = sender.Shutdown(stopped)
		shutdown(t, sender)
		if lost := losses(t, socket); lost != messages {
			t.Fatalf("%d events counted, want %d", lost, messages)
		}
	}
}

func TestTheMemoryOfWhatWaitsIsLimited(t *testing.T) {
	socket := newSocket(t)
	listener := listen(t, socket)
	sender := transport.New(socket, nil)
	encode := make(chan struct{})
	large := transport.Message{Events: 1, Bytes: 1 << 20, Encode: func() []byte {
		<-encode

		return frame(1)
	}}
	const messages, accepted = 20, 8

	for range messages {
		sender.Send(large)
	}
	close(encode)
	conn := accept(t, listener)
	receive(t, conn, bytes.Repeat(frame(1), accepted))
	for range messages {
		// What is sent leaves its room.
		sender.Send(large)
		receive(t, conn, frame(1))
	}
	shutdown(t, sender)

	if lost := losses(t, socket); lost != messages-accepted {
		t.Errorf("%d events counted, want %d", lost, messages-accepted)
	}
}

func TestTheBackgroundGivesUpWhenVeilleIsStuck(t *testing.T) {
	socket := newSocket(t)
	listen(t, socket)
	sender := transport.New(socket, nil)
	// More than the kernel keeps for a reader.
	const events = 100

	sender.Send(message(slices.Repeat([][]byte{frame(60_000)}, events)...))
	shutdown(t, sender)

	if lost := losses(t, socket); lost == 0 || lost > events {
		t.Errorf("%d events counted out of %d", lost, events)
	}
}

func TestAMissingFolderChangesNothing(t *testing.T) {
	sender := transport.New(filepath.Join(t.TempDir(), "missing", "events.sock"), nil)
	sender.Send(message(frame(1)))
	shutdown(t, sender)
}
