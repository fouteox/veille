// Package testsocket gives the tests a place for the socket of Veille.
package testsocket

import (
	"os"
	"path/filepath"
	"testing"
)

// New returns the path of a socket in a new folder. macOS refuses a path of more than 104 bytes, which
// [testing.TB.TempDir] can reach.
func New(tb testing.TB) string {
	tb.Helper()
	dir, err := os.MkdirTemp("", "veille")
	if err != nil {
		tb.Fatal(err)
	}
	tb.Cleanup(func() { _ = os.RemoveAll(dir) })

	return filepath.Join(dir, "events.sock")
}
