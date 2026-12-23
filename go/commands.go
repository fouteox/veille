package veille

import (
	"slices"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
)

// scheduler is the command whose work is already recorded as tasks.
const scheduler = "schedule:run"

// deployment lists the commands that prepare or repair the application. A success would only hide the others.
var deployment = []string{
	"cache:clear", "cache:prune", "db:seed", "key:generate", "lang:publish", "migrate", "migrate:fresh", "migrate:refresh",
	"migrate:reset", "migrate:rollback", "migrate:status", "queue:restart", "schedule:interrupt", "storage:link",
	"storage:unlink", "vendor:publish",
}

// beginCommand opens the entry of a console command, or of any other work that belongs to nothing: a tick of the
// server, or a pass of a command that never ends, in a span of its own.
func (r *recorder) beginCommand(name string, trace traceContext) *entry {
	e := r.begin(protocol.Command, mask.Free(name), trace)
	e.onlyFailure = slices.Contains(deployment, name)
	if trace.scheduled {
		e.flags = protocol.Counted
	}

	return e
}
