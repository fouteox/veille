package stack_test

import (
	"runtime"
	"runtime/debug"
	"slices"
	"strings"
	"testing"

	"github.com/google/go-cmp/cmp"

	"github.com/fouteox/veille/go/internal/stack"
)

func TestTheStackOfAPanic(t *testing.T) {
	text := `goroutine 7 [running]:
app/handlers/orders.Refuse(...)
	/srv/app/handlers/orders/refuse.go:12
app/handlers/orders.Show.func1.2({0xc000012, 0x5}, 0x2a)
	/srv/app/handlers/orders/show.go:30 +0x1d
go.laravel.com/web.(*Kernel).run(0xc0001, {0x1, 0x2})
	/root/go/pkg/mod/github.com/laravel/go-framework@v0.5.0/web/kernel.go:80 +0x2f
example.com/local/tool.Run(0x1)
	/home/dev/tool/run.go:4 +0x2f
net/http.(*conn).serve(0xc0001)
	/usr/local/go/src/net/http/server.go:2040 +0x5a
created by net/http.(*Server).Serve in goroutine 1
	/usr/local/go/src/net/http/server.go:3400 +0x4b
`
	want := `handlers/orders/refuse.go:12
handlers/orders/show.go:30 orders.Refuse
vendor/github.com/laravel/go-framework/web/kernel.go:80 orders.Show.{closure}
vendor/example.com/local/tool/run.go:4 web.(*Kernel).run
[internal] tool.Run
[internal] http.(*conn).serve
[internal] http.(*Server).Serve`

	got, cut := stack.New("/srv/app", "app").Format(stack.ParsePanic(text))
	if diff := cmp.Diff(want, got); diff != "" || cut {
		t.Errorf("cut %v, -want +got:\n%s", cut, diff)
	}
}

func TestPathsOfAProgramBuiltWithTrimpath(t *testing.T) {
	frames := []stack.Frame{
		{Function: "app/jobs.(*Send).Handle", File: "app/jobs/send.go", Line: 3},
		{Function: "go.laravel.com/queue.call", File: "github.com/laravel/go-framework@v0.5.0/queue/call.go", Line: 9},
		{Function: "go%2elaravel%2ecom.Report", File: "github.com/laravel/go-framework@v0.5.0/report.go", Line: 24},
		{Function: "runtime.goexit", File: "runtime/asm_amd64.s", Line: 1700},
	}
	want := "jobs/send.go:3\nvendor/github.com/laravel/go-framework/queue/call.go:9 jobs.(*Send).Handle\nvendor/github.com/laravel/go-framework/report.go:24 queue.call\n[internal] go.laravel.com.Report\n[internal] runtime.goexit"

	if got, _ := stack.New("app", "app").Format(frames); got != want {
		t.Errorf("got\n%s", got)
	}
}

func TestAnErrorKnownByItsLineOnly(t *testing.T) {
	formatter := stack.New("/srv/app", "app")
	for location, want := range map[string]string{
		"/srv/app/handlers/orders/show.go:12": "handlers/orders/show.go:12\n[internal] orders.Show",
		"/opt/tool/run.go:4":                  "[external]/run.go:4\n[internal] orders.Show",
		"unreadable":                          "[internal]\n[internal] orders.Show",
	} {
		got, _ := formatter.Format([]stack.Frame{stack.At(location, "app/handlers/orders.Show")})
		if got != want {
			t.Errorf("%s gives\n%s", location, got)
		}
	}
	if frames := (stack.Calls{}).Frames(); len(frames) != 0 {
		t.Errorf("no call gives %v", frames)
	}
	if got, _ := formatter.Format(nil); got != "[internal]" {
		t.Errorf("no frame gives %q", got)
	}
}

func TestAnApplicationNamedAfterADomain(t *testing.T) {
	formatter := stack.New("/srv/app", "example.com/shop")
	for function, want := range map[string]string{
		"example.com/shop/orders.Show": "[external]/show.go:4",
		"example.com/shop.Show":        "[external]/show.go:4",
		"example.com/shopping.Show":    "vendor/example.com/shopping/show.go:4",
		"main.main":                    "[external]/show.go:4",
	} {
		got, _ := formatter.Format([]stack.Frame{{Function: function, File: "/build/show.go", Line: 4}})
		if location, _, _ := strings.Cut(got, "\n"); location != want {
			t.Errorf("%s is at %q", function, location)
		}
	}
}

func TestTheCallsOfThisProgram(t *testing.T) {
	var frames []stack.Frame
	var text string
	func() {
		frames = stack.Callers().Frames()
		text = string(debug.Stack())
	}()
	_, file, _, _ := runtime.Caller(0)
	formatter := stack.New(strings.TrimSuffix(file, "/internal/stack/stack_test.go"), "github.com/fouteox/veille/go")

	got, _ := formatter.Format(frames)
	if !strings.HasPrefix(got, "internal/stack/stack_test.go:") || !strings.Contains(got, " stack_test.TestTheCallsOfThisProgram.{closure}\n") {
		t.Errorf("got\n%s", got)
	}
	if parsed, _ := formatter.Format(stack.ParsePanic(text)); !strings.Contains(parsed, " stack_test.TestTheCallsOfThisProgram.{closure}\n") {
		t.Errorf("parsed\n%s", parsed)
	}
	if site := formatter.CallSite(frames); !strings.HasPrefix(site, "internal/stack/stack_test.go:") {
		t.Errorf("call site %q", site)
	}
	if site := formatter.CallSite(nil); site != "" {
		t.Errorf("call site %q without any call", site)
	}
}

func TestALongStackLosesTheCallsOfTheDependenciesFirst(t *testing.T) {
	module := strings.Repeat("d", 69)
	dependency := stack.Frame{Function: "example.com/d.F", File: "/root/go/pkg/mod/example.com/" + module + "@v1.0.0/f.go", Line: 1}
	application := stack.Frame{Function: "app/jobs.Run", File: "/srv/app/jobs/run.go", Line: 7}
	nearest := "vendor/example.com/" + module + "/f.go:1"
	// With its end, each of these lines takes 100 bytes, among 8,192.
	next := "\n" + nearest + " d.F"
	for calls, want := range map[int]string{
		81: nearest + strings.Repeat(next, 80) + "\njobs/run.go:7 d.F\n[internal] jobs.Run",
		82: nearest + strings.Repeat(next, 80) + "\n[1 frame omitted]\njobs/run.go:7 d.F\n[1 frame omitted]",
		90: nearest + strings.Repeat(next, 80) + "\n[9 frames omitted]\njobs/run.go:7 d.F\n[1 frame omitted]",
	} {
		frames := append(slices.Repeat([]stack.Frame{dependency}, calls), application)
		got, cut := stack.New("/srv/app", "app").Format(frames)
		if diff := cmp.Diff(want, got); diff != "" || cut {
			t.Errorf("%d calls: cut %v, -want +got:\n%s", calls, cut, diff)
		}
	}
}

func TestAStackThatIsOnlyApplicationIsCut(t *testing.T) {
	var frames []stack.Frame
	for i := range 1000 {
		frames = append(frames, stack.Frame{Function: "app/jobs.Run", File: "/srv/app/jobs/run.go", Line: i})
	}
	if got, cut := stack.New("/srv/app", "app").Format(frames); !cut || len(got) > 8192 {
		t.Errorf("cut %v, %d bytes", cut, len(got))
	}
}
