package mask

import (
	"cmp"
	"regexp"
	"slices"
	"strings"
	"time"
	"unicode"

	"github.com/dlclark/regexp2/v2"
)

// Masked replaces a message that must not be read.
const Masked = "[masked]"

const (
	// MaxMessage is the size of a message that is sent, in bytes.
	MaxMessage = 1024
	// MaxMessageRead is how much of a message is read.
	MaxMessageRead = 8 * MaxMessage
)

// secrets are the key words that announce a secret, in English and in French.
const secrets = `pass(?:word|wd|phrase)?|mot[ _-]?de[ _-]?passe|(?-i:(?<!\p{L})mdp|Mdp|MDP)|pwd|secret(?:[ _-]?key)?|token|jeton|(?:api|access|private)[ _-]?key|clé|credential`

// A rule replaces what its pattern finds, except what the group "keep" holds. The patterns look around what they
// replace, which package regexp cannot do.
type rule struct {
	pattern     *regexp2.Regexp
	replacement string
	keeps       bool
	hint        hint
}

// A hint tells whether a pattern may find anything in a text. Most texts hold little, and trying every pattern on each
// of them would take ten times longer. The text is in lower case: see [fold].
type hint func(text string) bool

func newRule(pattern, replacement string, hint hint) rule {
	return rule{newPattern(pattern), replacement, strings.Contains(pattern, "(?<keep>"), hint}
}

// has finds one of these characters.
func has(chars string) hint {
	return func(text string) bool { return strings.ContainsAny(text, chars) }
}

func hasText(part string) hint {
	return func(text string) bool { return strings.Contains(text, part) }
}

// fold returns a text in lower case. In this order, "ſ" becomes an "s", as in the patterns.
func fold(text string) string { return strings.ToLower(strings.ToUpper(text)) }

// hasPart finds one of these parts of words.
func hasPart(parts ...string) hint {
	return func(text string) bool {
		return slices.ContainsFunc(parts, func(part string) bool { return strings.Contains(text, part) })
	}
}

func all(hints ...hint) hint {
	return func(text string) bool {
		return !slices.ContainsFunc(hints, func(h hint) bool { return !h(text) })
	}
}

func oneOf(hints ...hint) hint {
	return func(text string) bool {
		return slices.ContainsFunc(hints, func(h hint) bool { return h(text) })
	}
}

func hasDigit(text string) bool { return strings.ContainsFunc(text, unicode.IsDigit) }

// hasLongMix finds a word with a digit, as long as the shortest token.
func hasLongMix(text string) bool {
	for word := range strings.FieldsSeq(text) {
		if len(word) >= 16 && hasDigit(word) {
			return true
		}
	}

	return false
}

func hasIPv6(text string) bool { return strings.Contains(text, "::") || strings.Count(text, ":") >= 7 }

func newPattern(pattern string) *regexp2.Regexp {
	compiled := regexp2.MustCompile(pattern)
	compiled.MatchTimeout = 100 * time.Millisecond

	return compiled
}

func (r rule) replace(text string) (string, error) {
	if !r.keeps {
		return r.pattern.Replace(text, r.replacement, -1, -1)
	}

	return r.pattern.ReplaceFunc(text, func(match regexp2.Match) string {
		if keep := match.GroupByName("keep"); len(keep.Captures) > 0 {
			return keep.String()
		}

		return r.replacement
	}, -1, -1)
}

var (
	// failedQuery is a query after the message of the database, which the application may have copied in its own error.
	failedQuery = regexp.MustCompile(`(?s)\s*\((?:Connection|SQL): .*`)
	// databaseQuotes go from the first quote to the last one, as a database does not escape those that a value holds:
	// MySQL writes a value between apostrophes, and PostgreSQL at the end, after a colon.
	databaseQuotes = newRule(`(?s)(?<![\p{Lu}\p{Ll}\p{N}])'.*'(?![\p{L}\p{N}])|(?<=:\s)["«»“„].*["«»”“]`, "?", has(`'"«»“„`))
	// cutQuotes is for a message whose end is not read: it may be that of a database.
	cutQuotes = newRule(`(?s)(?<=:\s)["«»“„].*`, "?", has(`"«»“„`))
)

const (
	// clause is where a query names a column, in the words of MySQL and of MariaDB.
	clause = `(?:[a-z]+ (?:list|clause|statement|function)|SELECT|FROM|ON|WHERE|(?:GROUP|ORDER|PARTITION) BY|HAVING|INSERT INTO|VALUES|UPDATE|SET|RETURNING)`
	// names are what the databases quote in a fixed sentence, and which is the whole error: a table or a column. It is
	// only kept when it has the shape of a name. A value that a query forgot to quote, and that the database took for a
	// column, has it too.
	names = `\b(?:(?:column|table|relation) "(?:\?\.)?\w+" (?:of relation "\w+" )?(?:does not exist|violates not-null constraint)|column reference "\w+" is ambiguous` +
		`|Unknown column '(?:\w+\.)?\w+' in '` + clause + `'(?![\p{L}\p{N}]|\s*=)|Column '(?:\w+\.)?\w+' (?:cannot be null|in ` + clause + ` is ambiguous)` +
		`|Table '(?:\?\.)?[\w-]+' doesn't exist|(?:Data too long|Data truncated|Out of range value) for column '\w+' at row |Field '\w+' doesn't have a default value)`
)

var (
	hasName = hasPart("column", "table", "relation", "field")
	// tableDatabase is the database of a table, before its name: some applications create one for each customer.
	tableDatabase = newRule(`\b((?:Table '|relation "))[\w-]+(?=\.[\w-]+(?:' doesn't|" does not) exist)`, "$1?", hasName)
	keptNames     = newPattern(names)
	// hideQuotes replaces the quotes of these names while the others are masked. Unicode promises that what stands for
	// them is never a character.
	hideQuotes = strings.NewReplacer(`"`, "\ufdd1", "'", "\ufdd2")
	showQuotes = strings.NewReplacer("\ufdd1", `"`, "\ufdd2", "'")
)

// keepNames protects the names of the code from the masking of what is between quotes.
func keepNames(text string) string {
	if !strings.ContainsAny(text, `"'`) || !hasName(fold(text)) {
		return text
	}
	kept, err := keptNames.ReplaceFunc(apply([]rule{tableDatabase}, text), func(match regexp2.Match) string {
		return hideQuotes.Replace(match.String())
	}, -1, -1)
	if err != nil {
		return Masked
	}

	return kept
}

// frameworkRules remove what Laravel or a database driver copies in its messages without any quote around it.
var frameworkRules = []rule{
	// The response of another service.
	newRule(`(?s)(the request to \S+ returned \d{3}[^:]*): .*`, "$1", hasText("the request to ")),
	newRule(`(?s)(\(its body starts:).*`, "$1", hasText("(its body starts:")),
	// All that a command printed.
	newRule(`(?s)\s+(?:Error output|Output):\n.*`, "", hasText("utput:\n")),
}

const (
	// quotes finds what is between them. An apostrophe inside a word does not open one, but scripts without upper and
	// lower case may put no space before it. Without an end, it finds everything that follows.
	quotes = `(["` + "`" + `])(?:\\.|[^\\])*?(?:\1(?![\p{L}\p{N}])|\\?\z)|(?<![\p{Lu}\p{Ll}\p{N}])'(?:\\.|[^\\])*?(?:'(?![\p{L}\p{N}])|\\?\z)|[«“„‘].*?(?:[»”“’](?![\p{L}\p{N}])|\z)|「[^」]*(?:」|\z)|『[^』]*(?:』|\z)`
	// printedKey is the name of a value that PHP prints, after its bracket.
	printedKey = `[^\[\]\r\n]*\]\s*=>`
	// longMixes finds mixes of letters and digits. After a backslash, or before one, a capital letter tells the name of a
	// class: a token may touch the "\n" of a text that was escaped.
	longMixes    = `(?<![\w-])(?-i:(?<!\\)|(?![A-Z]))(?=[\w-]*\d)(?=[\w-]*[a-z])(?>[\w-]{16,})(?-i:(?!\\+[A-Z]))`
	ipv4         = `(?<![A-Za-z\d_])\d{1,3}(?:\.\d{1,3}){3}(?![A-Za-z\d_])`
	phoneNumbers = `\d(?:[\p{Zs}\t./-]?\d){6,}`
)

var (
	hasQuote  = has("\"'`«“„‘「『")
	hasSign   = has("=:")
	hasSecret = oneOf(hasPart("pass", "pwd", "mdp", "secret", "token", "jeton", "clé", "credential"), all(hasPart("key"), hasPart("api", "access", "private")))
)

// answers are what the services that Laravel writes to, signs in with or asks for an answer say of a refusal.
var answers = newRule(`(?s)(\bwith HTTP \d{3}(?: and [^\s:]+)?|'s token response is invalid|\bai: (?:provider "[^"]*" (?:failed(?: with status \d+)?|rate limited|overloaded|has insufficient credits)(?: \([^)]*\))?|invalid structured output)): .*`,
	"$1", oneOf(hasText("with http "), hasText("token response is invalid"), hasText("ai: ")))

// addressesAndSecrets are what the errors and the lines of the log hide in the same way, once the quotes are gone.
var addressesAndSecrets = []rule{
	// An address with an account, then the path and the parameters of any other.
	newRule(`(?i)(?<![a-z\d+.-])((?>[a-z\d+.-]+)://)(?>[^\s@]*)@\S*`, "$1"+Masked, all(hasText("://"), hasText("@"))),
	newRule(`(?i)(?<![a-z\d+.-])((?>[a-z\d+.-]+)://(?>[^\s/?#]+))[/?#]\S*`, "$1/?", hasText("://")),
	newRule(`%40`, "@", hasText("%40")),
	newRule(`(?>[^\s<>()\[\],;:=@]+)@[\p{L}\p{N}.-]+\.\p{L}{2,}`, "[email]", hasText("@")),
	// An account and its password without a scheme, as some drivers write them. Without a limit, a text made of many of
	// them would be read again and again.
	newRule(`(?<=[\p{L}\p{N}_.-]):(?![/:])(?:(?>[^\s@]{0,256})@){1,8}(?=[\w(\[/])`, ":?@", hasText("@")),
	// A header goes to the end of its line.
	newRule(`(?i)((?:authorization|cookie)s?\s*(?:=>|[:=]))[^\r\n]+`, "$1 ?", all(hasSign, hasPart("authorization", "cookie"))),
	// A value that PHP prints goes to the next key.
	newRule(`(\](?>\s*)=>)(?!\r?\n)(?>(?:[^\[\r\n]+|\[(?!`+printedKey+`)|\r?\n(?>\s*)(?!\[`+printedKey+`|[()][\t\p{Zs}]*(?:\r?\n|\z)))+)`, "$1 ?", hasText("=>")),
	// A secret in an XML element, whose end may be cut. A generic type is not one.
	newRule(`(?is)(<[\w:.-]*(?:`+secrets+`)(?>[^<>]*)>)(?:(?>(?:[^<]|<(?!/))+)(?=</)|[^\s:;,.()>].*)`, "$1?", hasText("<")),
	newRule(`(?i)((?:`+secrets+`)s?(?:[_-](?>[\w-]{0,64}))?\s*(?:=>|[:=]))\s*(?:(?:bearer|basic|digest)\s+)?\S+`, "$1 ?", all(hasSign, hasSecret)),
	newRule(`(?i)(?<![a-z\d_])(bearer|basic)\s+\S{8,}`, "$1 ?", hasPart("bearer", "basic")),
	// JSON Web Tokens, then base64, whose end looks like the next pattern. A folder with an ordinary name is a path.
	newRule(`(?<![A-Za-z\d_])eyJ[A-Za-z\d_-]+\.[A-Za-z\d_.-]+`, "[token]", hasText("eyj")),
	newRule(`(?<![A-Za-z\d_+/])(?![A-Za-z\d+/]*?/[A-Z]?[a-z]{3,}/)(?=(?:[A-Za-z+/]*\d){2})(?=[A-Z\d+/]*[a-z])(?=[a-z\d+/]*[A-Z])(?>[A-Za-z\d+/]{32,})={0,2}`, "[token]", hasLongMix),
}

// joinedSecrets are "passwordConfirmation" and "password2", but not "TokenMismatchException" nor "TokenGuard::user". Last,
// as in "PasswordReset: token: a" the other rules must find the name of the value.
var joinedSecrets = newRule(`(?i)((?:`+secrets+`)s?(?-i:(?=[A-Z\d?]))(?!\w{0,64}(?:::|(?:Exception|Error)\b))(?>[\w?-]{0,64})\s*(?:=>|[:=]))\s*\S+`, "$1 ?", all(hasSign, hasSecret))

// ipv6 is known by its "::" or its eight groups. A time or Type::method is not one.
var ipv6 = newRule(`(?i)(?<![a-z\d_:])(?=[a-f:]*\d)(?=[\da-f:]*?::|(?:[\da-f]{1,4}:){7})(?>[\da-f:]+)(?:(?:\.\d{1,3}){3})?(?:%\w+)?`, "?", hasIPv6)

// rules apply in this order: each one reads what the previous ones left.
var rules = slices.Concat([]rule{answers, newRule(`(?s)`+quotes, "?", hasQuote)}, addressesAndSecrets, []rule{
	newRule(`(?<=[\p{L}\p{N}_\]])(\s*=)(?![=>])\s*[^\s,;&)]+`, "$1?", hasText("=")),
	newRule(`(?i)`+longMixes, "[token]", hasLongMix),
	ipv6,
	// Then long numbers, but not the code of a database error.
	newRule(ipv4+`|`+phoneNumbers+`|(?<!SQLSTATE[\[ ]|Error \d{4} \()\d{5,}`, "?", hasDigit),
	joinedSecrets,
})

func apply(rules []rule, text string) string {
	folded := fold(text)
	for _, r := range rules {
		if !r.hint(folded) {
			continue
		}
		masked, err := r.replace(text)
		if err != nil {
			return Masked
		}
		if masked != text {
			text, folded = masked, fold(masked)
		}
	}

	return text
}

// Free masks a text that may hold anything. What can be recognized as data is masked, which leaves out a name
// written without quotes.
func Free(text string) string {
	return apply(rules, strings.ToValidUTF8(text, "?"))
}

// withoutCutWord removes the last word, which the cut may have left unrecognizable: half of an email looks like a name.
func withoutCutWord(text string) string {
	return cmp.Or(text[:strings.LastIndexAny(text, " \t\r\n")+1], Masked)
}

// Message returns the message of an error on one line, without the folder of the application, and whether it was cut.
func Message(raw, root string) (string, bool) {
	return masked(raw, root, rules)
}

func masked(raw, root string, rules []rule) (string, bool) {
	isCut := len(raw) > MaxMessageRead
	if isCut {
		raw = withoutCutWord(raw[:MaxMessageRead])
	}
	read := strings.ToValidUTF8(raw, "?")
	// First, as the copy of another message may hold a query too.
	text := apply(frameworkRules, read)
	isUnread := isCut && text == read
	var query []int
	if strings.Contains(text, "(Connection: ") || strings.Contains(text, "(SQL: ") {
		query = failedQuery.FindStringIndex(text)
	}
	switch {
	case query != nil:
		text = apply([]rule{databaseQuotes}, keepNames(text[:query[0]]))
	case isUnread:
		text = apply([]rule{cutQuotes}, keepNames(text))
	default:
		text = keepNames(text)
	}
	if root = strings.TrimRight(root, "/"); root != "" {
		text = strings.ReplaceAll(text, root+"/", "")
	}
	line, cut := Line(showQuotes.Replace(apply(rules, text)), MaxMessage)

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
