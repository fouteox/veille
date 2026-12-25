package mask

import (
	"regexp"
	"strings"
	"time"

	"github.com/dlclark/regexp2/v2"
)

// Masked replaces a message that must not be read.
const Masked = "[masked]"

const (
	// MaxMessage is the size of a message that is sent, in bytes.
	MaxMessage = 1024
	// MaxMessageRead is how much of a message is read.
	MaxMessageRead = 8 * MaxMessage
	maxCutWord     = 256
)

// secrets are the key words that announce a secret, in English and in French.
const secrets = `pass(?:word|wd|phrase)?|mot de passe|pwd|secret(?:[ _-]?key)?|token|jeton|(?:api|access|private)[ _-]?key|clé|credential`

// A rule replaces what its pattern finds. The patterns look around what they replace, which package regexp cannot do.
type rule struct {
	pattern     *regexp2.Regexp
	replacement string
}

func newRule(pattern, replacement string) rule {
	compiled := regexp2.MustCompile(pattern)
	compiled.MatchTimeout = 100 * time.Millisecond

	return rule{compiled, replacement}
}

var (
	// failedQuery is a query after the message of the database, which the application may have copied in its own error.
	failedQuery = regexp.MustCompile(`(?s)\s*\((?:Connection|SQL): .*`)
	// databaseQuotes go from the first quote to the last one, as a database does not escape those that a value holds:
	// MySQL writes a value between apostrophes, and PostgreSQL at the end, after a colon.
	databaseQuotes = newRule(`(?s)(?<![\p{Lu}\p{Ll}\p{N}])'.*'(?![\p{L}\p{N}])|(?<=:\s)["«»“„].*["«»”“]`, "?")
	// cutQuotes is for a message whose end is not read: it may be that of a database.
	cutQuotes = newRule(`(?s)(?<=:\s)["«»“„].*`, "?")
)

// frameworkRules remove what Laravel or a database driver copies in its messages without any quote around it.
var frameworkRules = []rule{
	// The response of another service.
	newRule(`(?s)(the request to \S+ returned \d{3}[^:]*): .*`, "$1"),
	newRule(`(?s)(\(its body starts:).*`, "$1"),
	// All that a command printed.
	newRule(`(?s)\s+(?:Error output|Output):\n.*`, ""),
}

// rules apply in this order: each one reads what the previous ones left.
var rules = []rule{
	// Quotes. An apostrophe inside a word does not open one, but scripts without upper and lower case may put no space
	// before it. Without an end, everything that follows is masked.
	newRule(`(?s)(["`+"`"+`])(?:\\.|[^\\])*?(?:\1(?![\p{L}\p{N}])|\\?\z)|(?<![\p{Lu}\p{Ll}\p{N}])'(?:\\.|[^\\])*?(?:'(?![\p{L}\p{N}])|\\?\z)|[«“„‘].*?(?:[»”“’](?![\p{L}\p{N}])|\z)|「[^」]*(?:」|\z)|『[^』]*(?:』|\z)`, "?"),
	// An address with an account, then the path and the parameters of any other.
	newRule(`(?i)(?<![a-z\d+.-])((?>[a-z\d+.-]+)://)(?>[^\s@]*)@\S*`, "$1"+Masked),
	newRule(`(?i)(?<![a-z\d+.-])((?>[a-z\d+.-]+)://(?>[^\s/?#]+))[/?#]\S*`, "$1/?"),
	newRule(`%40`, "@"),
	newRule(`(?>[^\s<>()\[\],;:=@]+)@[\p{L}\p{N}.-]+\.\p{L}{2,}`, "[email]"),
	// An account and its password without a scheme, as some drivers write them. Without a limit, a text made of many of
	// them would be read again and again.
	newRule(`(?<=[\p{L}\p{N}_.-]):(?![/:])(?:(?>[^\s@]{0,256})@){1,8}(?=[\w(\[])`, ":?@"),
	// A header goes to the end of its line.
	newRule(`(?i)((?:authorization|cookie)s?\s*(?:=>|[:=]))[^\r\n]+`, "$1 ?"),
	// A secret in an XML element, whose end may be cut. A generic type is not one.
	newRule(`(?is)(<[\w:.-]*(?:`+secrets+`)(?>[^<>]*)>)(?:(?>(?:[^<]|<(?!/))+)(?=</)|[^\s:;,.()>].*)`, "$1?"),
	newRule(`(?i)((?:`+secrets+`)s?(?:[_-](?>[\w-]{0,64}))?\s*(?:=>|[:=]))\s*(?:(?:bearer|basic|digest)\s+)?\S+`, "$1 ?"),
	newRule(`(?i)(?<![a-z\d_])(bearer|basic)\s+\S{8,}`, "$1 ?"),
	// JSON Web Tokens, then base64, whose end looks like the next pattern. A folder with an ordinary name is a path.
	newRule(`(?<![A-Za-z\d_])eyJ[\w-]+\.[\w.-]+`, "[token]"),
	newRule(`(?<![A-Za-z\d_+/])(?![A-Za-z\d+/]*?/[A-Z]?[a-z]{3,}/)(?=(?:[A-Za-z+/]*\d){2})(?=[A-Z\d+/]*[a-z])(?=[a-z\d+/]*[A-Z])(?>[A-Za-z\d+/]{32,})={0,2}`, "[token]"),
	newRule(`(?<=[\p{L}\p{N}_\]])(\s*=)(?![=>])\s*[^\s,;&)]+`, "$1?"),
	// Long mixes of letters and digits.
	newRule(`(?i)(?<![\w\\-])(?=[\w-]*\d)(?=[\w-]*[a-z])(?>[\w-]{16,})(?!\\)`, "[token]"),
	// IPv6, known by its "::" or its eight groups. A time or Type::method is not one.
	newRule(`(?i)(?<![a-z\d_:])(?=[a-f:]*\d)(?=[\da-f:]*?::|(?:[\da-f]{1,4}:){7})(?>[\da-f:]+)(?:(?:\.\d{1,3}){3})?(?:%\w+)?`, "?"),
	// IPv4, phone numbers and long numbers, but not the code of a database error.
	newRule(`(?<![A-Za-z\d_])\d{1,3}(?:\.\d{1,3}){3}(?![A-Za-z\d_])|\d(?:[\p{Zs}\t./-]?\d){6,}|(?<!SQLSTATE[\[ ]|Error \d{4} \()\d{5,}`, "?"),
}

func apply(rules []rule, text string) string {
	for _, r := range rules {
		masked, err := r.pattern.Replace(text, r.replacement, -1, -1)
		if err != nil {
			return Masked
		}
		text = masked
	}

	return text
}

// Free masks a text that may hold anything. What can be recognized as data is masked, which leaves out a name
// written without quotes.
func Free(text string) string {
	return apply(rules, strings.ToValidUTF8(text, "?"))
}

// withoutCutWord removes the last word, which the cut may have left unrecognizable: half of an email looks like a name.
// A text without spaces only loses its last bytes.
func withoutCutWord(text string) string {
	end := len(text) - maxCutWord

	return text[:end+strings.LastIndexAny(text[end:], " \t\r\n")+1]
}

// Message returns the message of an error on one line, without the folder of the application, and whether it was cut.
func Message(raw, root string) (string, bool) {
	isCut := len(raw) > MaxMessageRead
	if isCut {
		raw = withoutCutWord(raw[:MaxMessageRead])
	}
	read := strings.ToValidUTF8(raw, "?")
	// First, as the copy of another message may hold a query too.
	text := apply(frameworkRules, read)
	if query := failedQuery.FindStringIndex(text); query != nil {
		text = apply([]rule{databaseQuotes}, text[:query[0]])
	} else if isCut && text == read {
		text = apply([]rule{cutQuotes}, text)
	}
	if root = strings.TrimRight(root, "/"); root != "" {
		text = strings.ReplaceAll(text, root+"/", "")
	}
	line, cut := Line(Free(text), MaxMessage)

	return strings.TrimSpace(line), cut || isCut
}

// Queue returns the name of a queue, which may come from a customer. With Amazon SQS, it ends an address.
func Queue(name string) string {
	if name == "" {
		// Only jobs have one.
		return ""
	}

	return Free(name[strings.LastIndex(name, "/")+1:])
}
