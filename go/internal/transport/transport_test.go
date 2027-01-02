package transport_test

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"syscall"
	"testing"
	"time"

	"github.com/gofrs/flock"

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

func TestLossesThatCannotBeWrittenWaitForTheNextTime(t *testing.T) {
	socket := newSocket(t)
	sender := transport.New(socket, nil)
	veille := flock.New(socket+".lost", flock.SetFlag(os.O_WRONLY))
	if err := veille.Lock(); err != nil {
		t.Fatal(err)
	}
	sent := make(chan struct{})
	sender.Send(message(frame(1), frame(2)))
	sender.Send(transport.Message{Events: 1, Encode: func() []byte { close(sent); return frame(3) }})
	<-sent
	if err := veille.Close(); err != nil {
		t.Fatal(err)
	}
	shutdown(t, sender)

	if lost := losses(t, socket); lost != 3 {
		t.Errorf("%d events counted, want 3", lost)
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

func TestTheLinesOfTheLogLeaveHalfOfTheRoomToTheRest(t *testing.T) {
	socket := newSocket(t)
	// Veille is away, and the first message holds the background until all the others are sent.
	sender, all := transport.New(socket, nil), make(chan struct{})
	started := make(chan struct{})
	sender.Send(transport.Message{Encode: func() []byte { close(started); <-all; return nil }})
	<-started
	encoded := map[bool]int{}
	for _, givesWay := range []bool{true, false} {
		for range 10 {
			sender.Send(transport.Message{Events: 1, Bytes: 1 << 20, GivesWay: givesWay, Encode: func() []byte {
				encoded[givesWay]++

				return frame(1)
			}})
		}
	}
	close(all)
	if err := sender.Shutdown(t.Context()); err != nil {
		t.Fatal(err)
	}
	if encoded[true] != 4 || encoded[false] != 4 {
		t.Errorf("got %v", encoded)
	}
	if lost := losses(t, socket); lost != 20 {
		t.Errorf("%d events are lost, want 20", lost)
	}
}

func TestTheLinesOfTheLogLeaveAfterTheRest(t *testing.T) {
	sender, all := transport.New(newSocket(t), nil), make(chan struct{})
	started := make(chan struct{})
	sender.Send(transport.Message{Encode: func() []byte { close(started); <-all; return nil }})
	<-started
	var order []bool
	for _, givesWay := range []bool{true, true, false, false} {
		sender.Send(transport.Message{GivesWay: givesWay, Encode: func() []byte {
			order = append(order, givesWay)

			return nil
		}})
	}
	close(all)
	shutdown(t, sender)
	if !slices.Equal(order, []bool{false, false, true, true}) {
		t.Errorf("got %v", order)
	}
}

func TestAMessageTooLargeIsCountedEvenAlone(t *testing.T) {
	socket := newSocket(t)
	sender := transport.New(socket, nil)

	sender.Send(transport.Message{Events: 3, Bytes: 9 << 20})
	shutdown(t, sender)

	if lost := losses(t, socket); lost != 3 {
		t.Errorf("%d events counted, want 3", lost)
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

func TestAFullStreamIsKept(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("the other kernels cut any frame")
	}
	socket := newSocket(t)
	listener := listen(t, socket)
	sender := transport.New(socket, nil)
	// Nobody reads.
	const events = 700
	for range 6 {
		sender.Send(message(slices.Repeat([][]byte{frame(1000)}, 100)...))
	}
	for started := time.Now(); losses(t, socket) < 300; time.Sleep(10 * time.Millisecond) {
		if time.Since(started) > 2500*time.Millisecond {
			t.Fatal("each message waits for the full stream")
		}
	}
	// More than the time left to Veille.
	time.Sleep(200 * time.Millisecond)
	sender.Send(message(slices.Repeat([][]byte{frame(1000)}, 100)...))
	shutdown(t, sender)
	conn := accept(t, listener)
	read, err := io.ReadAll(conn)
	if err != nil {
		t.Fatal(err)
	}

	if lost := losses(t, socket); lost == 0 || len(read) != (events-lost)*len(frame(1000)) {
		t.Errorf("%d events counted, and %d bytes read on the first stream", lost, len(read))
	}
	if err := listener.(*net.UnixListener).SetDeadline(time.Now().Add(50 * time.Millisecond)); err != nil {
		t.Fatal(err)
	}
	if _, err := listener.Accept(); err == nil {
		t.Error("another stream is open")
	}
}

func TestAMessageThatIsReadInPartIsNotSentAgain(t *testing.T) {
	socket := newSocket(t)
	listener := listen(t, socket)
	sender := transport.New(socket, nil)
	sender.Send(message(frame(1)))
	conn := accept(t, listener)
	receive(t, conn, frame(1))

	sender.Send(message(slices.Repeat([][]byte{frame(60_000)}, 100)...))
	receive(t, conn, frame(60_000))
	_ = conn.Close()
	shutdown(t, sender)

	if err := listener.(*net.UnixListener).SetDeadline(time.Now().Add(50 * time.Millisecond)); err != nil {
		t.Fatal(err)
	}
	if _, err := listener.Accept(); err == nil {
		t.Error("the message is sent again")
	}
}

func TestAMissingFolderChangesNothing(t *testing.T) {
	sender := transport.New(filepath.Join(t.TempDir(), "missing", "events.sock"), nil)
	sender.Send(message(frame(1)))
	shutdown(t, sender)
}

func TestTheReportOfTheLossesNeitherFollowsALinkNorWaitsForAPipe(t *testing.T) {
	socket := testsocket.New(t)
	file := filepath.Join(filepath.Dir(socket), "file")
	for name, plant := range map[string]func() error{
		"link": func() error {
			return errors.Join(os.WriteFile(file, []byte("ours"), 0o600), os.Symlink(file, socket+".lost"))
		},
		"pipe": func() error { return syscall.Mkfifo(socket+".lost", 0o622) },
		"full pipe": func() error {
			if err := syscall.Mkfifo(socket+".lost", 0o622); err != nil {
				return err
			}
			// Without the package os, which waits forever for a full pipe on macOS.
			pipe, err := syscall.Open(socket+".lost", syscall.O_RDWR|syscall.O_NONBLOCK, 0)
			if err != nil {
				return err
			}
			t.Cleanup(func() { _ = syscall.Close(pipe) })
			for err == nil {
				_, err = syscall.Write(pipe, make([]byte, 1<<10))
			}
			if !errors.Is(err, syscall.EAGAIN) {
				return fmt.Errorf("the pipe is not full: %w", err)
			}

			return nil
		},
	} {
		_ = os.Remove(socket + ".lost")
		if err := plant(); err != nil {
			t.Fatal(err)
		}
		sender := transport.New(socket, nil)
		sender.Send(message(frame(1)))
		ended := make(chan error, 1)
		go func() { ended <- sender.Shutdown(t.Context()) }()
		select {
		case err := <-ended:
			if err != nil {
				t.Errorf("%s: %v", name, err)
			}
		case <-time.After(5 * time.Second):
			t.Fatalf("%s: the application cannot stop", name)
		}
	}
	if contents, _ := os.ReadFile(file); string(contents) != "ours" {
		t.Errorf("the file of the application holds %q", contents)
	}
}
