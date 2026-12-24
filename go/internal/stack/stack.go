// Package stack writes the calls that led somewhere, as docs/protocol.md describes. The arguments of the calls are
// never read, and the paths are relative to the application.
package stack

import (
	"fmt"
	"net/url"
	"path"
	"regexp"
	"runtime"
	"strconv"
	"strings"

	"github.com/fouteox/veille/go/internal/mask"
	"github.com/fouteox/veille/go/internal/protocol"
)

const (
	maxLine = 1024
	// maxDepth is how many calls are read.
	maxDepth = 128
	// omissionBytes is the room taken by the line that announces omitted calls.
	omissionBytes = 32

	internal = "[internal]"
)

// A Frame is a function and the line that it had reached.
type Frame struct {
	Function string
	File     string
	Line     int
}

// client starts the name of the functions of package veille.
const client = "github.com/fouteox/veille/go."

// Calls are the calls in progress at some point. Taking them is fast, and naming them is not.
type Calls []uintptr

// Callers returns the calls that led to the function that calls it.
func Callers() Calls {
	calls := make(Calls, maxDepth)

	return calls[:runtime.Callers(2, calls)]
}

// Frames names the calls, without the first ones when they are those of the client itself.
func (c Calls) Frames() []Frame {
	frames := make([]Frame, 0, len(c))
	calls := runtime.CallersFrames(c)
	for more := len(c) > 0; more; {
		var frame runtime.Frame
		frame, more = calls.Next()
		if len(frames) > 0 || !strings.HasPrefix(frame.Function, client) {
			frames = append(frames, Frame{Function: frame.Function, File: frame.File, Line: frame.Line})
		}
	}

	return frames
}

// Declared returns the first line of a function.
func Declared(pc uintptr) Frame {
	function := runtime.FuncForPC(pc)
	file, line := function.FileLine(pc)

	return Frame{Function: function.Name(), File: file, Line: line}
}

// At returns the only known call of an error without a stack. The location is written "file:line".
func At(location, function string) Frame {
	colon := strings.LastIndex(location, ":")
	line, err := strconv.Atoi(location[colon+1:])
	if err != nil {
		return Frame{Function: function}
	}

	return Frame{Function: function, File: location[:max(colon, 0)], Line: line}
}

// panicCall is a call in the text of [debug.Stack]: the function, its arguments, then the file on the next line.
var panicCall = regexp.MustCompile(`(?m)^(?:created by )?(\S+?)(?:\([^()]*\)| in goroutine \d+)?\n\t(.+):(\d+)(?: \+0x[\da-f]+)?$`)

// ParsePanic reads the text of [debug.Stack].
func ParsePanic(text string) []Frame {
	var frames []Frame
	for _, call := range panicCall.FindAllStringSubmatch(text, maxDepth) {
		line, _ := strconv.Atoi(call[3])
		frames = append(frames, Frame{Function: call[1], File: call[2], Line: line})
	}

	return frames
}

// A Formatter knows where the code of the application is.
type Formatter struct {
	root   string
	module string
}

// New returns the formatter of an application: the module that holds its code, and the folder of this module as the
// compiler names it. With -trimpath, this folder is the path of the module.
func New(root, module string) *Formatter {
	return &Formatter{root: strings.TrimRight(root, "/") + "/", module: module}
}

// CallSite returns the nearest line of the application, or an empty text.
func (f *Formatter) CallSite(frames []Frame) string {
	for _, frame := range frames {
		if location := f.location(frame); inApplication(location) {
			return location
		}
	}

	return ""
}

// Format writes one line for each call, with the function called from there. It says whether a line of the
// application is missing.
func (f *Formatter) Format(frames []Frame) (string, bool) {
	if len(frames) == 0 {
		return internal, false
	}
	lines := make([]string, 0, len(frames)+1)
	called := ""
	for _, frame := range frames {
		lines = append(lines, line(f.location(frame), called))
		called = shortName(frame.Function)
	}

	return join(append(lines, line(internal, called)))
}

func line(location, called string) string {
	text, _ := mask.Line(strings.TrimSpace(location+" "+called), maxLine)

	return text
}

// location returns the file and line of a call: relative to the application, under vendor/ for a dependency, and
// without them for the standard library.
func (f *Formatter) location(frame Frame) string {
	file := path.Clean(strings.ReplaceAll(frame.File, `\`, "/"))
	pkg := Package(frame.Function)
	line := ":" + strconv.Itoa(frame.Line)
	if dependency, ok := moduleFile(file); ok {
		return "vendor/" + dependency + line
	}
	if relative, ok := strings.CutPrefix(file, f.root); ok {
		return relative + line
	}
	switch domain, _, _ := strings.Cut(pkg, "/"); {
	case frame.File == "", !strings.Contains(domain, ".") && !f.owns(pkg) && pkg != "":
		return internal
	case strings.Contains(domain, ".") && !f.owns(pkg):
		return "vendor/" + pkg + "/" + path.Base(file) + line
	}

	return "[external]/" + path.Base(file) + line
}

func (f *Formatter) owns(pkg string) bool {
	return pkg == "main" || pkg == f.module || strings.HasPrefix(pkg, f.module+"/")
}

var moduleVersion = regexp.MustCompile(`@v[^/]+`)

// moduleFile returns the path of a file of the module cache, without the folder of this cache and the version.
func moduleFile(file string) (string, bool) {
	const cache = "/pkg/mod/"
	if i := strings.LastIndex(file, cache); i >= 0 {
		file = file[i+len(cache):]
	}
	version := moduleVersion.FindStringIndex(file)
	if version == nil || strings.HasPrefix(file, "/") {
		return "", false
	}

	return file[:version[0]] + file[version[1]:], true
}

// Package returns the path of the package of a function, such as "app/jobs" for "app/jobs.(*Send).Handle".
func Package(function string) string {
	folder := strings.LastIndex(function, "/") + 1
	name, _, _ := strings.Cut(function[folder:], ".")

	return unescape(function[:folder] + name)
}

// unescape restores the dots that the compiler hides in a package name such as "go.laravel.com".
func unescape(symbol string) string {
	if name, err := url.PathUnescape(symbol); err == nil {
		return name
	}

	return symbol
}

// anonymous is how the compiler names what a function declares inside: other functions, and the bodies of loops.
var anonymous = regexp.MustCompile(`(?:\.func\d+|\.gowrap\d+|\.deferwrap\d+|-range\d+)(?:\.\d+|\.func\d+|\.gowrap\d+|\.deferwrap\d+|-range\d+)*$`)

// shortName returns a function without the folder of its package, which its file already tells.
func shortName(function string) string {
	return anonymous.ReplaceAllString(unescape(function[strings.LastIndex(function, "/")+1:]), ".{closure}")
}

func inApplication(line string) bool {
	return !strings.HasPrefix(line, "[") && !strings.HasPrefix(line, "vendor/")
}

// join writes the lines. A stack that is too long loses the calls of the dependencies first, starting with the
// furthest.
func join(lines []string) (string, bool) {
	size := len(lines)
	for _, line := range lines {
		size += len(line)
	}
	omitted := make([]bool, len(lines)+1)
	for i := len(lines) - 1; i > 0 && size > protocol.MaxStack; i-- {
		if inApplication(lines[i]) {
			continue
		}
		omitted[i] = true
		size -= len(lines[i]) + 1
		if !omitted[i+1] {
			size += omissionBytes
		}
	}

	var stack strings.Builder
	run := 0
	for i, line := range lines {
		if omitted[i] {
			run++
			if omitted[i+1] {
				continue
			}
			line = fmt.Sprintf("[%d frames omitted]", run)
			if run == 1 {
				line = "[1 frame omitted]"
			}
			run = 0
		}
		if stack.Len()+len(line)+1 > protocol.MaxStack {
			return stack.String(), true
		}
		if i > 0 {
			stack.WriteByte('\n')
		}
		stack.WriteString(line)
	}

	return stack.String(), false
}
