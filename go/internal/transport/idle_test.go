package transport

import (
	"net"
	"testing"

	"github.com/fouteox/veille/go/internal/testsocket"
)

// Veille closes a silent stream: what would be written there just before would be lost.
func TestASilentStreamIsOpenedAgain(t *testing.T) {
	socket := testsocket.New(t)
	listener, err := net.Listen("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = listener.Close() }()
	sender := New(socket, nil)
	defer sender.close()

	frame := []byte("\x00\x01a")
	sender.write(frame)
	first := sender.conn
	sender.write(frame)
	if sender.conn != first {
		t.Error("a stream in use is opened again")
	}
	sender.sentAt = sender.sentAt.Add(-maxIdle)
	sender.write(frame)
	if sender.conn == first {
		t.Error("the silent stream is still used")
	}
}

func TestAStreamThatHoldsACutFrameIsClosed(t *testing.T) {
	socket := testsocket.New(t)
	listener, err := net.Listen("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = listener.Close() }()
	sender := New(socket, nil)
	defer sender.close()
	sender.write([]byte("\x00\x01a"))
	if err := sender.conn.(*net.UnixConn).SetWriteBuffer(4096); err != nil {
		t.Fatal(err)
	}

	sent := sender.write(append([]byte{0xea, 0x60}, make([]byte, 60_000)...))
	if sent == 0 || sent > 60_000 || sender.conn != nil {
		t.Errorf("%d bytes are sent, and the stream is %v", sent, sender.conn)
	}
}
