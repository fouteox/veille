// Package transport sends frames to Veille on its Unix socket. The application never waits for it, and nothing is
// sent twice. What cannot be sent is counted, then dropped.
package transport

import (
	"context"
	"encoding/binary"
	"errors"
	"math"
	"net"
	"os"
	"sync"
	"sync/atomic"
	"time"

	"github.com/gofrs/flock"

	"github.com/fouteox/veille/go/internal/protocol"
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
	// maxPart is what Linux takes at once, or not at all, so that a full stream holds no cut frame.
	maxPart = 32 << 10
	// maxIdle is how long a silent stream is used. Veille closes it after 60 seconds.
	maxIdle = 30 * time.Second
	// maxLock is how long Veille may keep the file of the losses locked: it only reads and empties it.
	maxLock = 5 * time.Millisecond
	// maxReportBytes stops the report of the losses: beyond 262,144 failed sends, the count is a minimum.
	maxReportBytes = 1 << 20
)

// A Message is an entry and its details.
type Message struct {
	// Events is how many frames Encode may return, to count them if they are lost before.
	Events int
	// Bytes is about the memory that Encode holds until then.
	Bytes int
	// GivesWay says that it leaves after the others, and is lost first, when half of the room is taken: they matter more.
	GivesWay bool
	// Encode returns the frames. It runs in the background.
	Encode func() []byte
}

// Transport is safe for concurrent use.
type Transport struct {
	path string
	// greeting begins each connection.
	greeting []byte
	waiting  chan Message
	// lines are the messages that give way.
	lines chan Message

	// mu guards the counts, so that an event is lost only once.
	mu sync.Mutex
	// unsent and held count the events and the bytes that wait, or are being sent.
	unsent, held int
	// lost counts the lost events, until they are reported.
	lost int
	// reporting makes Shutdown wait for the report that the background writes: the process ends after it.
	reporting sync.Mutex
	// abandoned says that Shutdown did not wait for the end, and has counted what was left.
	abandoned atomic.Bool

	start, stop sync.Once
	stopping    chan struct{}
	stopped     chan struct{}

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
		lines:    make(chan Message, maxWaiting/8),
		stopping: make(chan struct{}),
		stopped:  make(chan struct{}),
	}
}

// Send hands a message to the background, and returns at once.
func (t *Transport) Send(message Message) {
	t.start.Do(func() { go t.run() })
	t.mu.Lock()
	defer t.mu.Unlock()
	waiting, room := t.waiting, maxWaitingBytes
	if message.GivesWay {
		waiting, room = t.lines, room/2
	}
	if t.held+message.Bytes <= room && len(waiting) < cap(waiting) {
		// Nothing else fills the channel: this never waits.
		waiting <- message
		t.unsent += message.Events
		t.held += message.Bytes

		return
	}
	t.lost += message.Events
}

// Shutdown sends what still waits, until the end of ctx. The rest is lost: the process ends.
func (t *Transport) Shutdown(ctx context.Context) error {
	t.start.Do(func() { close(t.stopped) })
	t.stop.Do(func() { close(t.stopping) })
	select {
	case <-t.stopped:
		return nil
	case <-ctx.Done():
		t.abandon()
		t.report()

		return context.Cause(ctx)
	}
}

// abandon counts as lost what is not sent yet.
func (t *Transport) abandon() {
	t.mu.Lock()
	defer t.mu.Unlock()
	if !t.abandoned.Swap(true) {
		t.lost += t.unsent
	}
}

func (t *Transport) run() {
	defer close(t.stopped)
	defer t.close()
	defer t.report()
	for !t.abandoned.Load() {
		select {
		case message := <-t.waiting:
			t.deliver(message)
			continue
		default:
		}
		select {
		case message := <-t.waiting:
			t.deliver(message)
		case message := <-t.lines:
			t.deliver(message)
		case <-t.stopping:
			if len(t.waiting)+len(t.lines) == 0 {
				return
			}
		}
	}
}

func (t *Transport) deliver(message Message) {
	frames, ok := encode(message)
	sent := t.write(frames)
	lost := completeFrames(frames) - completeFrames(frames[:sent])
	if !ok {
		lost = message.Events
	}
	t.release(message, lost)
	t.report()
}

// release forgets a message that no longer waits, except the events that it lost.
func (t *Transport) release(message Message, lost int) {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.unsent -= message.Events
	t.held -= message.Bytes
	if !t.abandoned.Load() {
		t.lost += lost
	}
}

// takeLost returns the events that are not reported yet, once.
func (t *Transport) takeLost() int {
	t.mu.Lock()
	defer t.mu.Unlock()
	lost := t.lost
	t.lost = 0

	return lost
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
	sent := 0
	for sent < len(frames) {
		taken, err := t.conn.Write(frames[sent : sent+firstPart(frames[sent:])])
		sent += taken
		if err == nil {
			continue
		}
		isFull := errors.Is(err, os.ErrDeadlineExceeded)
		if isFull {
			t.retryAt = time.Now().Add(retryAfter)
		}
		// A full stream that holds no cut frame is still good. Veille, when something freezes it, would keep what was
		// sent on each of those that the application closes.
		if taken > 0 || !isFull {
			t.close()
		}

		break
	}

	return sent
}

// firstPart returns the size of the first frames that fit in maxPart, or of the first one.
func firstPart(frames []byte) int {
	size := 0
	for len(frames)-size >= 2 {
		next := size + 2 + int(binary.BigEndian.Uint16(frames[size:]))
		if size > 0 && next > maxPart {
			break
		}
		size = next
	}

	return min(size, len(frames))
}

func (t *Transport) connect() bool {
	if time.Now().Before(t.retryAt) {
		return false
	}
	if t.conn != nil {
		return true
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

// report leaves the count in a file that Veille reads when it is back. What cannot be written waits for the next report.
func (t *Transport) report() {
	t.reporting.Lock()
	defer t.reporting.Unlock()
	lost := t.takeLost()
	if lost == 0 || t.writeLosses(lost) == nil {
		return
	}
	t.mu.Lock()
	defer t.mu.Unlock()
	t.lost += lost
}

// writeLosses adds a count to the file. The processes of the application share it: appending four bytes is atomic, and
// Veille locks the file while it empties it. The other accounts may write in the file of Veille but not read it. Before
// Veille has ever started, the application creates its own.
func (t *Transport) writeLosses(lost int) error {
	path := t.path + protocol.LossesSuffix
	lock := flock.New(path, flock.SetFlag(os.O_CREATE|os.O_WRONLY|untrusted))
	ctx, cancel := context.WithTimeout(context.Background(), maxLock)
	defer cancel()
	if _, err := lock.TryRLockContext(ctx, time.Millisecond); err != nil {
		return err
	}
	defer func() { _ = lock.Close() }()
	file, err := os.OpenFile(path, os.O_APPEND|os.O_WRONLY|untrusted, 0)
	if err != nil {
		return err
	}
	defer func() { _ = file.Close() }()
	// Go waits for the room that a full pipe does not have.
	if info, err := file.Stat(); err != nil || !info.Mode().IsRegular() || info.Size() >= maxReportBytes {
		return err
	}
	_, err = file.Write(binary.BigEndian.AppendUint32(nil, uint32(min(uint64(lost), math.MaxUint32))))

	return err
}
