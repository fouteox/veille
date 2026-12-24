package mask

import (
	"strings"
	"time"

	"github.com/dlclark/regexp2/v2"
)

// Masked replaces a message that must not be read.
const Masked = "[masked]"

const (
	// MaxMessage is the size of a message that is sent, in bytes, and maxMessageRead what is read of it.
	MaxMessage     = 1024
	maxMessageRead = 8 * MaxMessage
)

// secrets are the key words that announce a secret, in English and in French.
const secrets = `pass(?:word|wd|phrase)?|mot de passe|pwd|secret|token|jeton|api[ _-]?key|clé|credential`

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

// frameworkRules remove what Laravel or a database driver copies in its messages without any quote around it.
var frameworkRules = []rule{
	// The query, which the application may have copied in its own error.
	newRule(`(?s)\s*\((?:Connection|SQL): .*`, ""),
	// The response of another service.
	newRule(`(?s)(the request to \S+ returned \d{3}[^:]*): .*`, "$1"),
	newRule(`(?s)(\(its body starts:).*`, "$1"),
}

// rules apply in this order: each one reads what the previous ones left.
var rules = []rule{
	// Quotes. An apostrophe inside a word does not open one. Without an end, everything that follows is masked.
	newRule(`(?s)(["`+"`"+`])(?:\\.|[^\\])*?(?:\1(?![\p{L}\p{N}])|\z)|(?<![\p{L}\p{N}])'(?:\\.|[^\\])*?(?:'(?![\p{L}\p{N}])|\z)|[«“„‘].*?(?:[»”“’](?![\p{L}\p{N}])|\z)`, "?"),
	// An address with an account, then the path and the parameters of any other.
	newRule(`(?i)\b([a-z][a-z\d+.-]*://)\S*@\S*`, "$1"+Masked),
	newRule(`(?i)\b([a-z][a-z\d+.-]*://(?>[^\s/?#]+))[/?#]\S*`, "$1/?"),
	newRule(`%40`, "@"),
	newRule(`(?>[^\s<>()\[\],;:=@]+)@[\p{L}\p{N}.-]+\.\p{L}{2,}`, "[email]"),
	// A header goes to the end of its line.
	newRule(`(?i)((?:authorization|cookie)s?\s*(?:=>|[:=]))[^\r\n]+`, "$1 ?"),
	newRule(`(?i)((?:`+secrets+`)s?\s*(?:=>|[:=]))\s*(?:(?:bearer|basic|digest)\s+)?\S+`, "$1 ?"),
	newRule(`(?i)\b(bearer|basic)\s+\S{8,}`, "$1 ?"),
	// JSON Web Tokens, then base64, whose end looks like the next pattern. A folder with an ordinary name is a path.
	newRule(`\beyJ[\w-]+\.[\w.-]+`, "[token]"),
	newRule(`(?<![\w+/])(?![A-Za-z\d+/]*?/[A-Z]?[a-z]{3,}/)(?=(?:[A-Za-z+/]*\d){2})(?=[A-Z\d+/]*[a-z])(?=[a-z\d+/]*[A-Z])(?>[A-Za-z\d+/]{32,})={0,2}`, "[token]"),
	newRule(`(?<=[\p{L}\p{N}_\]])(\s*=)(?![=>])\s*[^\s,;&)]+`, "$1?"),
	// Long mixes of letters and digits.
	newRule(`(?i)(?<![\w\\-])(?=[\w-]*\d)(?=[\w-]*[a-z])(?>[\w-]{16,})(?!\\)`, "[token]"),
	// IPv6, known by its "::" or its eight groups. A time or Type::method is not one.
	newRule(`(?i)(?<![\w:])(?=[a-f:]*\d)(?=[\da-f:]*?::|(?:[\da-f]{1,4}:){7})(?>[\da-f:]+)(?:(?:\.\d{1,3}){3})?(?:%\w+)?`, "?"),
	// IPv4, phone numbers and long numbers, but not the code of a database error.
	newRule(`\b\d{1,3}(?:\.\d{1,3}){3}\b|\d(?:[\p{Zs}\t./-]?\d){6,}|(?<!SQLSTATE[\[ ]|Error \d{4} \()\d{5,}`, "?"),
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

// Message returns the message of an error on one line, without the folder of the application, and whether it was cut.
func Message(raw, root string) (string, bool) {
	text := apply(frameworkRules, strings.ToValidUTF8(raw[:min(len(raw), maxMessageRead)], "?"))
	if root = strings.TrimRight(root, "/"); root != "" {
		text = strings.ReplaceAll(text, root+"/", "")
	}
	line, cut := Line(Free(text), MaxMessage)

	return strings.TrimSpace(line), cut || len(raw) > maxMessageRead
}

// Queue returns the name of a queue, which may come from a customer. With Amazon SQS, it ends an address.
func Queue(name string) string {
	return Free(name[strings.LastIndex(name, "/")+1:])
}
