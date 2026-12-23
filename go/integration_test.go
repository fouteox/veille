package veille_test

import (
	"context"
	"encoding/json"
	"errors"
	"net"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/queue"
	"go.laravel.com/routing"
	"go.laravel.com/schedule"
	"go.laravel.com/web"

	"github.com/fouteox/veille/go/internal/testsocket"
)

const password = "integration-tests"

// TestVeilleAcceptsWhatThePackageSends runs against the program that VEILLE_BINARY names. It drops a frame that breaks
// the protocol without an answer: only its totals tell.
func TestVeilleAcceptsWhatThePackageSends(t *testing.T) {
	binary := os.Getenv("VEILLE_BINARY")
	if binary == "" {
		t.Skip("VEILLE_BINARY is not set")
	}
	socket, address := startVeille(t, binary)
	options := routes(func(route *routing.Router) {
		route.Get("/orders", func(r *web.Request) *web.Response {
			for range 6 {
				if _, err := db.Table("orders").Count(r); err != nil {
					return web.Fail(err)
				}
			}
			if _, err := queue.Dispatch(r, sendInvoice{Failures: 2}); err != nil {
				return web.Fail(err)
			}

			return web.Fail(errors.New("no stock"))
		})
	})
	options.Jobs = []any{sendInvoice{}}
	options.Commands = []laravel.Command{&importOrders{}}
	options.Schedule = func(_ context.Context, s *schedule.Schedule) { s.Command("orders:import").Name("import").EveryMinute() }
	app := monitor(t, options, map[string]string{"VEILLE_SOCKET": socket})
	app.Get("/orders").AssertStatus(500)
	app.Command("queue:work --stop-when-empty --queue=mail").AssertSuccessful()
	app.Command("orders:import").AssertSuccessful()
	app.Command("schedule:run").AssertSuccessful()
	if err := app.shutdown(t.Context()); err != nil {
		t.Fatal(err)
	}

	want := []string{"GET /orders 1", "import 1", "orders:import 1", "github.com/fouteox/veille/go_test.sendInvoice 2"}
	slices.Sort(want)
	var got []string
	for deadline := time.Now().Add(10 * time.Second); time.Now().Before(deadline); time.Sleep(100 * time.Millisecond) {
		if got = append(hits(t, address+"routes"), hits(t, address+"jobs")...); len(got) >= len(want) {
			break
		}
	}
	slices.Sort(got)
	if !slices.Equal(got, want) {
		t.Errorf("got %q, want %q", got, want)
	}
	if lost, err := os.ReadFile(socket + ".lost"); err != nil || len(lost) > 0 {
		t.Errorf("%d bytes of losses, %v", len(lost), err)
	}
}

// startVeille returns the socket of a new Veille, and the address of its API.
func startVeille(t *testing.T, binary string) (socket, address string) {
	t.Helper()
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	host := listener.Addr().String()
	_ = listener.Close()
	socket = testsocket.New(t)
	program := exec.CommandContext(t.Context(), binary, "--socket", socket, "--data", filepath.Join(filepath.Dir(socket), "data"), "--listen", host)
	program.Env = append(os.Environ(), "VEILLE_PASSWORD="+password)
	program.Stderr = t.Output()
	program.Cancel = func() error { return program.Process.Signal(os.Interrupt) }
	if err := program.Start(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = program.Wait() })
	for range 100 {
		if conn, err := net.Dial("tcp", host); err == nil {
			_ = conn.Close()

			return socket, "http://" + host + "/api/"
		}
		time.Sleep(50 * time.Millisecond)
	}
	t.Fatal("Veille does not start")

	return "", ""
}

// hits returns the names of a list of the API, each with its number of entries.
func hits(t *testing.T, address string) (names []string) {
	t.Helper()
	request, err := http.NewRequestWithContext(t.Context(), http.MethodGet, address, nil)
	if err != nil {
		t.Fatal(err)
	}
	request.SetBasicAuth("veille", password)
	response, err := http.DefaultClient.Do(request)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = response.Body.Close() }()
	var rows []struct {
		Label string      `json:"label"`
		Hits  json.Number `json:"hits"`
	}
	if err := json.NewDecoder(response.Body).Decode(&rows); err != nil {
		t.Fatal(err)
	}
	for _, row := range rows {
		names = append(names, strings.Join([]string{row.Label, row.Hits.String()}, " "))
	}

	return names
}
