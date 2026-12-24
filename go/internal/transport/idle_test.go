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

	sender.write([]byte("first"))
	first := sender.conn
	sender.write([]byte("second"))
	if sender.conn != first {
		t.Error("a stream in use is opened again")
	}
	sender.sentAt = sender.sentAt.Add(-maxIdle)
	sender.write([]byte("third"))
	if sender.conn == first {
		t.Error("the silent stream is still used")
	}
}
