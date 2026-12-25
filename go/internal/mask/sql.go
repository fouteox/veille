package mask

import (
	"regexp"
	"strings"
	"unicode"
)

const (
	maskedSQL = "[masked SQL]"
	// MaxSQL is how many bytes of SQL are read. The rest is cut.
	MaxSQL = 16_384
)

// The tokens are what Laravel leaves in the SQL that it gives to a span, where "?" already replaces the strings and the
// numbers. In this order: a name between quotes, a comment, a word, a parameter, a cast, what a string that was not
// understood leaves behind, then spaces.
var (
	token       = regexp.MustCompile(`(?s)` + tokens)
	mysqlToken  = regexp.MustCompile(`(?s)#[^\n]*|` + tokens)
	sqliteToken = regexp.MustCompile(`(?s)\[[^\]]*(?:\]|\z)|` + tokens)
)

const tokens = "`(?:[^`]|``)*(?:`|\\z)" + `|"(?:[^"]|"")*(?:"|\z)` +
	`|--[^\n]*|/\*.*?(?:\*/|\z)` +
	`|[uU]&\?|[\pL_][\pL\pN_$.]*|\$\d+|:[\pL_][\pL\pN_]*|:\d+` +
	`|::|\?[\pL\pN_(\[]|\$[\pL\pN_]*\$|\*/|\\|\s+`

var (
	// name is what may stand between quotes. Anything else is masked as a value.
	name = regexp.MustCompile("^([`\"])[\\w$ .:\\x{80}-\\x{10FFFF}-]{1,128}[`\"]$")

	// misread is what Laravel reads by mistake in a comment, or in a name between brackets, that it does not know: a
	// value may come after.
	misread = regexp.MustCompile("[?'\"`]|--|/\\*")

	// A list, or a block of rows, gives the same text whatever its length.
	lists = regexp.MustCompile(list + `(?:\s*,\s*` + list + `)*`)
	// What is left of a list that was cut: after another list, or the first one.
	cutRow  = regexp.MustCompile(`(\(\?\))\s*,\s*(?:\([\s?,+-]*)?\z`)
	cutList = regexp.MustCompile(`\([\s?,+-]*\z`)
)

const list = `\((?:\s*[+-]?\?\s*,?)+\)`

// Misread tells whether Laravel may have taken values for names in raw. It reads \' as a quote inside a string, which is
// true of MySQL only: elsewhere, this backslash is the last character of the string.
func Misread(raw, dialect string) bool {
	return dialect != "mysql" && dialect != "mariadb" && strings.Contains(raw, `\'`)
}

// SQL finishes the work of Laravel on the text of a query: it removes the comments, the parameters and the length of
// the lists. It also says whether the query was cut. One that it cannot read, or an empty one, is masked as a whole.
func SQL(text, dialect string) (string, bool) {
	cut := len(text) > MaxSQL
	if cut {
		text = text[:MaxSQL]
	}
	pattern := token
	switch dialect {
	case "mysql", "mariadb":
		pattern = mysqlToken
	case "sqlite":
		pattern = sqliteToken
	}
	broken := false
	text = pattern.ReplaceAllStringFunc(text, func(found string) string {
		switch first := found[0]; {
		case first == '`' || first == '"':
			if name.MatchString(found) {
				return found
			}
			return "?"
		case (first == '#' || first == '[') && misread.MatchString(found),
			dialect == "postgresql" && first == '/' && strings.Contains(found[2:], "/*"):
			broken = true
		case strings.HasPrefix(found, "--"), first == '#', strings.HasPrefix(found, "/*"), strings.TrimSpace(found) == "":
			return " "
		case found == "::":
			return found
		case first == ':' && unicode.IsDigit(rune(found[1])):
			// The end of a slice, such as a[1:5].
			return ":?"
		case first == ':', strings.EqualFold(found, "true"), strings.EqualFold(found, "false"):
			return "?"
		case first == '$' && !strings.HasSuffix(found, "$"):
			return "?"
		case strings.ContainsRune(`?$*\`, rune(first)), strings.HasSuffix(found, "&?"):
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
