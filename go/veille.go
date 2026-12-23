// Package veille shows in [Veille] what a Laravel for Go application does: its requests, jobs, commands and scheduled
// tasks, with their queries, outgoing requests and errors. Install it in main.go:
//
//	func main() {
//		laravel.Run(veille.Monitor(bootstrap.Options()))
//	}
//
// The application never waits for Veille, and its data is masked before it leaves the process. The settings come from
// the environment of the application:
//
//   - VEILLE_SOCKET is where Veille listens, /run/veille/events.sock by default. With "none", nothing is recorded. In
//     the testing environment, nothing is recorded without this setting.
//   - VEILLE_SAMPLE_PERCENT is the share of the traces that keep their queries and outgoing requests, 100 by default.
//     Every entry is counted, and errors and requests of more than one second are always kept.
//   - VEILLE_MASK_MESSAGES masks the whole message of the errors.
//   - VEILLE_APP_NAME is the name of the application in Veille, that of Laravel by default: APP_NAME.
//   - VEILLE_SERVER_NAME is the name shown for this server, its host name by default.
//   - VEILLE_RELEASE is the version shown with each entry. By default, it is the commit that Go keeps in the program.
//
// [Veille]: https://github.com/fouteox/veille
package veille

import (
	"cmp"
	"context"
	"os"
	"path"
	"runtime"
	"runtime/debug"
	"slices"
	"strings"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/web"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
	"github.com/fouteox/veille/go/internal/stack"
	"github.com/fouteox/veille/go/internal/transport"
)

const (
	defaultSocket = "/run/veille/events.sock"
	noSocket      = "none"
)

// Monitor returns options with Veille installed. Call it on the final options, right before [laravel.Run].
//
// Laravel gives its spans to one tracer provider only. Monitor takes this place, and still passes the spans to
// [laravel.Options.TracerProvider], or to the OTLP exporter that the OTEL_* variables configure.
func Monitor(options laravel.Options) laravel.Options {
	r := &recorder{stacks: newFormatter(), handlers: newHandlers(options.Jobs), jobs: map[string]*entry{}}
	provider := &tracerProvider{recorder: r, next: options.TracerProvider}
	options.TracerProvider = provider
	options.Packages = append(slices.Clip(options.Packages), &installation{r, provider})
	middleware := options.Middleware
	options.Middleware = func(m *laravel.Middleware, cfg *config.Config) {
		if middleware != nil {
			middleware(m, cfg)
		}
		// Closest to the handler, where the application has authenticated the user.
		m.Web.Append(userMiddleware{})
		m.API.Append(userMiddleware{})
	}

	return options
}

// installation is the part of Veille that Laravel calls while the application starts.
type installation struct {
	recorder *recorder
	provider *tracerProvider
}

// Register reads the settings, then listens to what the spans do not tell.
func (i *installation) Register(app *laravel.Registrar) error {
	env, cfg := app.Env(), app.Config()
	if i.provider.next == nil {
		exporter, err := newExporter(cfg)
		if err != nil {
			return err
		}
		i.provider.next = exporter
	}
	socket := defaultSocket
	if cfg.App.Env == config.Testing {
		socket = noSocket
	}
	hostname, _ := os.Hostname()
	r := i.recorder
	r.samplePercent = uint8(min(max(env.Int("VEILLE_SAMPLE_PERCENT", 100), 0), 100))
	r.maskMessages = env.Bool("VEILLE_MASK_MESSAGES", false)
	r.server, _ = mask.Line(env.String("VEILLE_SERVER_NAME", hostname), protocol.MaxShortText)
	r.release, _ = mask.Line(env.String("VEILLE_RELEASE", revision()), protocol.MaxShortText)
	r.root = cfg.App.BasePath
	r.key = cfg.App.Key
	r.environment = string(cfg.App.Env)
	if socket = env.String("VEILLE_SOCKET", socket); socket == noSocket {
		r.transport = nil
		return nil
	}
	name, _ := mask.Line(env.String("VEILLE_APP_NAME", cfg.App.Name), protocol.MaxShortText)
	r.transport = transport.New(socket, protocol.AppendApplication(nil, strings.TrimSpace(name)))

	app.Errors(web.Errors{Report: r.report})
	app.LogHandler(r.logHandler)
	app.Schedule(r.keepSchedule)
	app.Listeners(
		laravel.ListenAtDispatch(r.jobProcessed),
		laravel.ListenAtDispatch(r.taskStarting),
		laravel.ListenAtDispatch(r.taskSkipped),
		laravel.ListenAtDispatch(r.taskFailed),
	)

	return nil
}

// A recorder turns what happens in one application into entries.
type recorder struct {
	transport     *transport.Transport // nil when nothing is recorded
	stacks        *stack.Formatter
	handlers      handlers
	samplePercent uint8
	maskMessages  bool
	server        string
	release       string
	root          string
	key           string
	environment   string

	pendingJobs
	announcements

	// queryLabels keeps the masked queries, which come again and again. Only the goroutine that sends uses it.
	queryLabels map[queryText]protocol.Label
}

func (r *recorder) shutdown(ctx context.Context) error {
	if r.transport == nil {
		return nil
	}
	r.finishPendingJobs()
	r.waitForAnnouncements(ctx)

	return r.transport.Shutdown(ctx)
}

// revision returns the commit of the binary, or "" when Go does not know it.
func revision() string {
	info, ok := debug.ReadBuildInfo()
	if !ok {
		return ""
	}
	for _, setting := range info.Settings {
		if setting.Key == "vcs.revision" {
			return setting.Value[:min(len(setting.Value), 12)]
		}
	}

	return ""
}

// newFormatter finds the code of the application from the function that calls [Monitor].
func newFormatter() *stack.Formatter {
	module, main := "app", "app"
	if info, ok := debug.ReadBuildInfo(); ok {
		module, main = cmp.Or(info.Main.Path, module), info.Path
	}
	pc, file, _, _ := runtime.Caller(2)
	pkg, _, _ := strings.Cut(path.Base(runtime.FuncForPC(pc).Name()), ".")
	if folder := path.Dir(runtime.FuncForPC(pc).Name()); pkg != "main" {
		main = path.Join(folder, pkg)
	}
	root := strings.TrimSuffix(path.Dir(file), strings.TrimPrefix(main, module))

	return stack.New(root, module)
}
