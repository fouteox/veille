package mask

import (
	"regexp"
	"strings"
)

const (
	maskedSQL = "[masked SQL]"
	// MaxSQL is how many bytes of SQL are read. The rest is cut.
	MaxSQL = 16_384
)

// token finds what Laravel leaves in the SQL that it gives to a span, where "?" already replaces the strings and the
// numbers. In this order: a name between quotes, a comment, a word, a parameter, a cast, what a string that was not
// understood leaves behind, then spaces.
var (
	token      = regexp.MustCompile(`(?s)` + quoted + `|--[^\r\n]*|/\*.*?(?:\*/|\z)|` + word + `|` + rest)
	mysqlToken = regexp.MustCompile(`(?s)` + quoted + `|--[^\r\n]*|#[^\r\n]*|/\*.*?(?:\*/|\z)|` + word + `|` + rest)
)

const (
	quoted = "`(?:[^`]|``)*(?:`|\\z)" + `|"(?:[^"]|"")*(?:"|\z)`
	word   = `[\pL_][\pL\pN_$.]*|\$\d+|:[\pL_][\pL\pN_]*`
	rest   = `::|\?[\pL\pN_]|\$[\pL\pN_]*\$|\*/|\s+`
)

var (
	// name is what may stand between quotes. Anything else is masked as a value.
	name = regexp.MustCompile("^([`\"])[\\w$ .:\\x{80}-\\x{10FFFF}-]{1,128}[`\"]$")

	// A list, or a block of rows, gives the same text whatever its length.
	lists = regexp.MustCompile(list + `(?:\s*,\s*` + list + `)*`)
	// What is left of a list that was cut: after another list, or the first one.
	cutRow  = regexp.MustCompile(`(\(\?\))\s*,\s*(?:\([\s?,+-]*)?\z`)
	cutList = regexp.MustCompile(`\([\s?,+-]*\z`)
)

const list = `\((?:\s*[+-]?\?\s*,?)+\)`

// SQL finishes the work of Laravel on the text of a query: it removes the comments, the parameters and the length of
// the lists. It also says whether the query was cut. One that it cannot read, or an empty one, is masked as a whole.
func SQL(text, dialect string) (string, bool) {
	cut := len(text) > MaxSQL
	if cut {
		text = text[:MaxSQL]
	}
	tokens := token
	mysql := dialect == "mysql" || dialect == "mariadb"
	if mysql {
		tokens = mysqlToken
	}
	broken := false
	text = tokens.ReplaceAllStringFunc(text, func(found string) string {
		switch first := found[0]; {
		case first == '`' || first == '"':
			if name.MatchString(found) {
				return found
			}
			return "?"
		case strings.HasPrefix(found, "--"), first == '#', strings.HasPrefix(found, "/*"), strings.TrimSpace(found) == "":
			return " "
		case found == "::":
			return found
		case first == ':', strings.EqualFold(found, "true"), strings.EqualFold(found, "false"):
			return "?"
		case first == '$' && !strings.HasSuffix(found, "$"):
			return "?"
		case first == '?', first == '$', first == '*':
			broken = true
		}

		return found
	})
	text = lists.ReplaceAllString(text, "(?)")
	if cut {
		text = cutList.ReplaceAllString(cutRow.ReplaceAllString(text, "$1"), "(?)")
	}
	text = strings.TrimSpace(spaces.ReplaceAllString(text, " "))
	if broken || text == "" {
		return maskedSQL, cut
	}

	return text, cut
}

var spaces = regexp.MustCompile(` {2,}`)
