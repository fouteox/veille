// Package transport sends frames to Veille on its Unix socket. The application never waits for it, and nothing is
// sent twice. What cannot be sent is counted, then dropped.
package transport

import (
	"context"
	"encoding/binary"
	"errors"
	"net"
	"os"
	"sync"
	"sync/atomic"
	"time"

	"github.com/gofrs/flock"
)

const (
	// maxWaiting is how many messages wait to be written, and maxWaitingBytes about the memory that they hold. The next
	// ones are lost.
	maxWaiting      = 1024
	maxWaitingBytes = 8 << 20
	// maxWrite is how long Veille may take to read a message.
	maxWrite = time.Second
	// retryAfter is the time left to Veille after it refused a connection, or did not read.
	retryAfter = 100 * time.Millisecond
	// maxIdle is how long a silent stream is used. Veille closes it after 60 seconds.
	maxIdle = 30 * time.Second
	// maxReportBytes stops the report of the losses: beyond 262,144 failed sends, the count is a minimum.
	maxReportBytes = 1 << 20
)

// A Message is an entry and its details.
type Message struct {
	// Events is how many frames Encode may return, to count them if they are lost before.
	Events int
	// Bytes is about the memory that Encode holds until then.
	Bytes int
	// Encode returns the frames. It runs in the background.
	Encode func() []byte
}

// Transport is safe for concurrent use.
type Transport struct {
	path string
	// greeting begins each connection.
	greeting []byte
	waiting  chan Message
	// dropped counts the events that did not find room, until the background reports them.
	dropped atomic.Int64
	// unsent and held count the events and the bytes that wait, or are being sent.
	unsent, held atomic.Int64

	start, stop sync.Once
	stopping    chan struct{}
	stopped     chan struct{}
	// abandoned says that Shutdown did not wait for the end, and has counted what was left.
	abandoned atomic.Bool

	// The background goroutine alone uses the rest.
	conn    net.Conn
	sentAt  time.Time
	retryAt time.Time
}

// New returns the transport to the socket at path. It connects when it has something to send, and says greeting first.
func New(path string, greeting []byte) *Transport {
	return &Transport{
		path:     path,
		greeting: greeting,
		waiting:  make(chan Message, maxWaiting),
		stopping: make(chan struct{}),
		stopped:  make(chan struct{}),
	}
}

// Send hands a message to the background, and returns at once.
func (t *Transport) Send(message Message) {
	t.start.Do(func() { go t.run() })
	t.unsent.Add(int64(message.Events))
	if t.held.Add(int64(message.Bytes)) <= maxWaitingBytes {
		select {
		case t.waiting <- message:
			return
		default:
		}
	}
	t.release(message)
	t.dropped.Add(int64(message.Events))
}

// release forgets a message that no longer waits.
func (t *Transport) release(message Message) {
	t.unsent.Add(-int64(message.Events))
	t.held.Add(-int64(message.Bytes))
}

// Shutdown sends what still waits, until the end of ctx. The rest is lost: the process ends.
func (t *Transport) Shutdown(ctx context.Context) error {
	t.start.Do(func() { close(t.stopped) })
	t.stop.Do(func() { close(t.stopping) })
	select {
	case <-t.stopped:
		return nil
	case <-ctx.Done():
		if !t.abandoned.Swap(true) {
			t.report(t.unsent.Load() + t.dropped.Swap(0))
		}

		return context.Cause(ctx)
	}
}

func (t *Transport) run() {
	defer close(t.stopped)
	defer t.close()
	defer func() { t.report(t.dropped.Swap(0)) }()
	for !t.abandoned.Load() {
		select {
		case message := <-t.waiting:
			t.deliver(message)
		case <-t.stopping:
			for len(t.waiting) > 0 && !t.abandoned.Load() {
				t.deliver(<-t.waiting)
			}

			return
		}
	}
}

func (t *Transport) deliver(message Message) {
	defer t.release(message)
	frames, ok := encode(message)
	sent := t.write(frames)
	lost := completeFrames(frames) - completeFrames(frames[:sent])
	if !ok {
		lost = message.Events
	}
	if !t.abandoned.Load() {
		t.report(int64(lost) + t.dropped.Swap(0))
	}
}

// encode never lets a panic stop the application.
func encode(message Message) (frames []byte, ok bool) {
	defer func() {
		if recover() != nil {
			frames, ok = nil, false
		}
	}()

	return message.Encode(), true
}

// completeFrames counts the frames that Veille reads at the start of a message that may be cut.
func completeFrames(sent []byte) int {
	complete := 0
	for len(sent) >= 2 {
		length := 2 + int(binary.BigEndian.Uint16(sent))
		if length > len(sent) {
			break
		}
		sent = sent[length:]
		complete++
	}

	return complete
}

// write returns how many bytes the kernel took.
func (t *Transport) write(frames []byte) int {
	if len(frames) == 0 {
		return 0
	}
	if t.conn != nil && time.Since(t.sentAt) >= maxIdle {
		t.close()
	}
	reused := t.conn != nil
	sent := t.writeOnce(frames)
	if sent == 0 && reused {
		// Veille restarted since the last message. The kernel took nothing: trying once more cannot send twice.
		sent = t.writeOnce(frames)
	}

	return sent
}

func (t *Transport) writeOnce(frames []byte) int {
	if !t.connect() {
		return 0
	}
	t.sentAt = time.Now()
	_ = t.conn.SetWriteDeadline(t.sentAt.Add(maxWrite))
	sent, err := t.conn.Write(frames)
	if err != nil {
		t.close()
		if errors.Is(err, os.ErrDeadlineExceeded) {
			t.retryAt = time.Now().Add(retryAfter)
		}
	}

	return sent
}

func (t *Transport) connect() bool {
	if t.conn != nil {
		return true
	}
	if time.Now().Before(t.retryAt) {
		return false
	}
	conn, err := t.dial()
	if err != nil {
		t.retryAt = time.Now().Add(retryAfter)

		return false
	}
	t.conn = conn

	return true
}

func (t *Transport) dial() (net.Conn, error) {
	conn, err := net.DialTimeout("unix", t.path, maxWrite)
	if err != nil {
		return nil, err
	}
	_ = conn.SetWriteDeadline(time.Now().Add(maxWrite))
	if _, err := conn.Write(t.greeting); err != nil {
		_ = conn.Close()

		return nil, err
	}

	return conn, nil
}

func (t *Transport) close() {
	if t.conn != nil {
		_ = t.conn.Close()
		t.conn = nil
	}
}

// report leaves the count in a file that Veille reads when it is back. The processes of the application share it:
// appending four bytes is atomic, and Veille locks the file while it empties it. The other accounts may write in the file
// of Veille but not read it. Before Veille has ever started, the application creates its own.
func (t *Transport) report(lost int64) {
	if lost == 0 {
		return
	}
	path := t.path + ".lost"
	lock := flock.New(path, flock.SetFlag(os.O_CREATE|os.O_WRONLY))
	ctx, cancel := context.WithTimeout(context.Background(), maxWrite)
	defer cancel()
	if _, err := lock.TryRLockContext(ctx, time.Millisecond); err != nil {
		return
	}
	defer func() { _ = lock.Close() }()
	file, err := os.OpenFile(path, os.O_APPEND|os.O_WRONLY, 0)
	if err != nil {
		return
	}
	defer func() { _ = file.Close() }()
	if info, err := file.Stat(); err == nil && info.Size() < maxReportBytes {
		_, _ = file.Write(binary.BigEndian.AppendUint32(nil, uint32(min(lost, 1<<32-1))))
	}
}
