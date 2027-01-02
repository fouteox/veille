package mask

import (
	"encoding/json"
	"errors"
	"io"
	"math"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync"
	"unicode"

	"github.com/dlclark/regexp2/v2"
)

const (
	// MaxFields is how many values of the data of a line are sent.
	MaxFields = 50
	// MaxDepth is how deep they are read.
	MaxDepth = 5
	// maxPlain is the size of the longest text that may be sent as it is.
	maxPlain = 64
	// place stands for the JSON while the text around it is masked. Unicode promises that it is never a character.
	place = "[\ufdd0]"
)

// A Field is a value that comes with a line of the log, or several under one name.
type Field struct {
	Key string
	// Value is the text of a value, which is masked unless it is Known: true, for example, or the name of a type.
	Value string
	Known bool
	// Fields replaces Value.
	Fields []Field
}

// Text returns the field of a value that may hold anything. It does not keep a long one, which would be masked.
func Text(key, value string) Field {
	if len(value) > maxPlain {
		value = ""
	}

	return Field{Key: key, Value: value}
}

// Number returns the field of a number, which is rounded.
func Number(key string, value float64) Field {
	return Text(key, strconv.FormatFloat(math.Round(value*1e4)/1e4, 'f', -1, 64))
}

// Hidden returns the field of a value that must not be sent.
func Hidden(key string) Field { return Field{Key: key} }

// Known returns the field of a value that says nothing of anyone.
func Known(key, value string) Field {
	return Field{Key: key, Value: value, Known: true}
}

const (
	// date and reference are what a line keeps besides the short numbers: "ORD-290255" or "INV-2026-000123".
	date      = `(?<!\d)20\d{2}-\d{2}-\d{2}(?:[T\t\p{Zs}]\d{2}:\d{2}(?::\d{2}(?:\.\d{1,9})?)?(?:Z|[+-]\d{2}:?\d{2})?)?(?!\d)`
	reference = `(?<![\w-])[A-Z]{2,10}-(?:20\d{2}-)?\d{1,8}(?![\w-])`
	// numberWords announce a private number.
	numberWords = `(?:t?otp|pin)(?:[ _-]?code)?|last[ _-]?(?:4|four)(?:[ _-]digits)?|cvv2?|cvc2?|csc|iban|account[ _-]?number|ssn|tel|t[ée]l[ée]phone|(?:cell)?phone|msisdn|whatsapp|mobile|portable|fax|card|carte|cb|passcode` +
		`|(?:verif(?:ication|y)|validation|activation|recovery|backup|sms|confirmation|security|login|access|auth|reset|one[ _-]?time|two[ _-]?factor|2fa|mfa)[ _-]?code|code[ _]de[ _](?:v[ée]rification|validation|s[ée]curit[ée]|confirmation|connexion)` +
		`|birth(?:day|[ _-]?date)?|dob|lat(?:itude)?|lng|lon(?:gitude)?|zip(?:code)?|postal(?:code)?|postcode`
	// word is where a key word starts: also at the end of "userPhone", even encoded. The "2" is for "2fa", and this is
	// faster to know first.
	word = `(?=[\p{L}2])(?:(?<!\p{L})|(?<=%5B))(?:(?<!\d)(?-i:[a-z][a-z\d]*(?:[A-Z][a-z\d]*)*?(?=[A-Z])))?`
	// numberEnd ends the name of a private number. That of a record stays: "card_id".
	numberEnd = `(?:s|numbers?)?(?!\p{L}|[ _-]?ids?(?!\p{L}))`
	// privateNumbers are the names of a private number, even a short one.
	privateNumbers = word + `(?:` + numberWords + `)` + numberEnd
	// sessions are what only the name of a value tells.
	sessions = `authorization|cookie|session|signature|csrf`
	// index is what a form adds to the name of a field: "user[phone]", "otp[]", "phones.0", even encoded.
	index = `(?>(?:\]|%5D|\[\w{0,64}\]|%5B\w{0,64}%5D|\.\d{1,3}(?=\s*[:=]))*)`
	// group is a list or an object, up to its end: in JSON, or as a language prints it.
	group = `(?>(?:array\s*|&?(?:\[[\w.]*\](?=[\w\[*{])|[\w.:*]){0,64}(?:\s?\{\}(?=[\[{(])|\s(?=\{))?)[\[{(](?:[^\[\](){}"']+|"(?>(?:\\.|[^"\\])*)"|'(?>(?:\\.|[^'\\])*)'|["']|(?<open>[\[{(])|(?<-open>[\])}]))*(?:[\])}]|\z))`
	// tokenCount is how many tokens a language model or a limit counts, which says nothing of a token.
	tokenCount = `(?:.*_)?tokens?_(?:count|limit|usage)\z|(?:(?:total|max|min|input|output|prompt|completion|cached|reasoning|remaining)_)+tokens\z|tokens_used\z`
)

var (
	hasNumberWord = oneOf(
		hasPart(
			"otp", "pin", "cvv", "cvc", "csc", "iban", "ssn", "tel", "phone", "msisdn", "whatsapp", "mobile", "portable", "fax",
			"card", "carte", "cb", "passcode", "birth", "dob", "lat", "lng", "lon", "zip", "postal", "postcode",
		),
		all(hasPart("last"), hasPart("4", "four")),
		all(hasPart("account"), hasPart("number")),
		all(hasPart("code"), hasPart(
			"rif", "validation", "activation", "recovery", "backup", "sms", "confirmation", "curit", "login", "access", "auth",
			"reset", "time", "factor", "2fa", "mfa", "connexion",
		)),
	)
	hasKeyWord = oneOf(hasSecret, hasNumberWord, all(hasPart("code"), hasPart("is", "est")))
	// hasSecretName is for the name of a value.
	hasSecretName = oneOf(hasSecret, hasNumberWord, hasPart("authorization", "cookie", "session", "signature", "csrf"))
)

// linePatterns are compiled by the first line: most applications send none.
type linePatterns struct {
	// key is the name that a developer gives to a value. Any other one may be a value: an address, a number, a token.
	key, secretKey, plain *regexp2.Regexp
	rules                 []rule
}

var logPatterns = sync.OnceValue(func() linePatterns {
	const (
		secret     = `(?:` + secrets + `)s?(?!\p{L})`
		wordSecret = `(?<!\p{L})(?:` + secrets + `)`
	)

	return linePatterns{
		key:       newPattern(`(?i)\A(?!.*(?:[0-9]{9}|::)|(?=(?:[^0-9]*[0-9]){4}).{16})(?:[a-z_][a-z0-9_.:-]{0,63}|[0-9]{1,8})\z`),
		secretKey: newPattern(`(?i)\A(?!` + tokenCount + `).*(?:` + secrets + `|` + sessions + `|` + privateNumbers + `)`),
		plain:     newPattern(`\A(?:-?\d{1,8}(?:\.\d{1,4})?|` + date + `|` + reference + `)\z`),
		// A line is read to follow an order or a user: numbers up to eight digits stay.
		rules: slices.Concat([]rule{
			answers,
			// Several secrets under one name.
			newRule(`(?is)((?:`+secret+`|`+privateNumbers+`)(?:[_-](?!ids?\b)(?>[\w-]{0,64}))?`+index+`[\\"'`+"`"+`]{0,2}\]?\s*(?:=>|[:=;])\s*(?:a:\d+:)?)`+group, "$1?", all(has(":=;"), has("{[("), hasKeyWord)),
			// The name of a secret is about to disappear with its quotes, and its number would stay.
			newRule(`(?i)((["'`+"`"+`])[\w.\t\p{Zs}-]{0,64}?(?:`+secrets+`|`+privateNumbers+`)[\w.\t\p{Zs}-]{0,64}\2\]?\s*(?:=>|[:=;])\s*(?:int\(|i:|s:\d+:)?["']?)\d(?>[\d.]*)`, "$1?", all(hasDigit, hasQuote, hasKeyWord)),
			newRule(`(?s)(?<keep>(?:"\d{1,8}"|'\d{1,8}'|`+"`"+`\d{1,8}`+"`"+`)(?![\p{L}\p{N}]))|`+quotes, "?", hasQuote),
		}, addressesAndSecrets, []rule{
			newRule(`(?i)(?<keep>(?-i:`+reference+`))|`+longMixes, "[token]", hasLongMix),
			newRule(`(?i)((?:`+word+`(?:(?:`+numberWords+`)`+numberEnd+`|`+secret+`)|\bcode(?=\s(?:is|est)\s\d{4}))(?:[_-](?>[\w-]{0,64}))?`+index+`(?:["'`+"`"+`]?\s*(?:=>|[:=#])|\s+(?:is|est|was|number|num[ée]ro|no|n°|ending|in)(?!\p{L})){0,3}\s*["'`+"`"+`]?(?:(?:Some|Ok)?\(|&?\[){0,3})[+-]?\d(?>(?:[\t\p{Zs}./()-]{0,3}\d)*)`, "$1?", all(hasDigit, hasKeyWord)),
			// "OTP for user 5: 482913", then an element of XML, then the end of a card.
			newRule(`(?i)((?:`+privateNumbers+`|`+wordSecret+`(?!\p{L}))\s+(?:for|to|of|sent|generated|pour|de|envoyé)\s[^:=\r\n]{0,80}?[\d?\])]\s?[:=]\s*)\d{3,8}(?!\d)`, "$1?", all(hasDigit, hasSign, hasKeyWord)),
			newRule(`(?i)(<[\w:.-]{0,64}?`+privateNumbers+`(?>[^<>]*)>(?>\s*))[^<\s][^<]*`, "$1?", hasText("<")),
			newRule(`((?:(?<![*•])(?>[*•]{2,})|(?<!\p{L})(?>[xX]{4,}))[\t\p{Zs}-]?)\d{4}(?!\d)`, "$1?", all(hasDigit, has("*•x"))),
			newRule(`(?<=[\p{L}\p{N}_\]?])((?>\s*)=)(?![=>])(?!\s*(?:-?\d{1,8}(?:\.\d{1,4})?|true|false|null)(?:[\s,;&)]|\.?(?:\s|\z)))\s*[^\s,;&)]+`, "$1?", hasText("=")),
			ipv6,
			// As in an error, except for what is short, and joined to no other number: the end of a phone number is short too.
			newRule(`(?<keep>`+date+`|`+reference+`|(?<![\d+])\d{1,8}(?:\.\d{1,4})?(?!\d|[\t\p{Zs}./-]\d))|`+ipv4+`|`+phoneNumbers, "?", hasLongNumber),
			joinedSecrets,
		}),
	}
})

// jsonStart is where the JSON of a message starts: a brace before a name, or a bracket before a text, a list or an object.
var jsonStart = regexp.MustCompile(`\{\s*"|\[\s*[\[{"]`)

// LogLine returns a line of the log with its data as "key=value", and whether it was cut. The numbers that lead to an
// order or a user stay. Any other text of the data becomes "?": nothing tells a status from the name of a customer.
func LogLine(message string, fields []Field, root string) (string, bool) {
	line, isCut := logMessage(message, root)
	if len(fields) == 0 {
		return line, isCut
	}
	line, cut := Line(strings.TrimLeft(line+" "+pairs(fields), " "), MaxMessage)

	return line, cut || isCut
}

// logMessage reads JSON as data: quotes would hide its names.
func logMessage(message, root string) (string, bool) {
	var start []int
	// Most messages have none, and this is much faster to know.
	if strings.ContainsAny(message, "{[") {
		start = jsonStart.FindStringIndex(message)
	}
	if start == nil {
		return masked(message, root, logPatterns().rules)
	}
	before, shown, after := message[:start[0]], "{?}", ""
	// A long message may be cut anywhere in its JSON, or in the word that ends it.
	isLong := len(message) > MaxMessageRead
	if !isLong {
		end := max(start[0], strings.LastIndexAny(message, "]}")+1)
		fields, err := parse(message[start[0]:end])
		if err != nil {
			return masked(message, root, logPatterns().rules)
		}
		shown, after = "{"+pairs(fields)+"}", message[end:]
	}
	// In one piece: what comes before may announce a secret, or open a quote, that ends after.
	around, isCut := masked(before+place+after, root, logPatterns().rules)
	line, cut := Line(strings.TrimSpace(strings.ReplaceAll(around, place, shown)), MaxMessage)

	return line, cut || isCut || isLong
}

// parse returns the values of a list or an object, in their order, which a map would lose.
func parse(text string) ([]Field, error) {
	decoder := json.NewDecoder(strings.NewReader(text))
	// A number may be too large for a float64, and the rest must still be read.
	decoder.UseNumber()
	field, err := parseField(decoder, "")
	if err != nil {
		return nil, err
	}
	if _, err := decoder.Token(); !errors.Is(err, io.EOF) {
		return nil, errors.New("something follows the JSON")
	}

	return field.Fields, nil
}

func parseField(decoder *json.Decoder, key string) (Field, error) {
	token, err := decoder.Token()
	if err != nil {
		return Field{}, err
	}
	switch value := token.(type) {
	case nil:
		return Known(key, "null"), nil
	case bool:
		return Known(key, strconv.FormatBool(value)), nil
	case string:
		return Text(key, value), nil
	case json.Number:
		// Exact for the numbers that a line keeps.
		number, _ := value.Float64()

		return Number(key, number), nil
	}
	field := Field{Key: key}
	for decoder.More() {
		name := strconv.Itoa(len(field.Fields))
		if token == json.Delim('{') {
			read, err := decoder.Token()
			if err != nil {
				return Field{}, err
			}
			name = read.(string)
		}
		child, err := parseField(decoder, name)
		if err != nil {
			return Field{}, err
		}
		field.Fields = append(field.Fields, child)
	}
	if _, err := decoder.Token(); err != nil {
		return Field{}, err
	}
	if field.Fields == nil {
		return Known(key, "[]"), nil
	}

	return field, nil
}

func pairs(fields []Field) string {
	return strings.Join(appendPairs(nil, fields, "", MaxDepth), " ")
}

func appendPairs(pairs []string, fields []Field, parent string, depth int) []string {
	for _, field := range fields {
		if len(pairs) >= MaxFields {
			break
		}
		name := parent + "?"
		if ordinary.MatchString(field.Key) || matches(logPatterns().key, field.Key) {
			name = parent + field.Key
		}
		switch isSecret := isSecret(field.Key) || isSecretInside(parent+field.Key); {
		case field.Fields != nil && !isSecret && depth > 1:
			pairs = appendPairs(pairs, field.Fields, name+".", depth-1)
		case !isSecret && (field.Known || field.Fields == nil && hasDigit(field.Value) && matches(logPatterns().plain, field.Value)):
			pairs = append(pairs, name+"="+field.Value)
		default:
			pairs = append(pairs, name+"=?")
		}
	}

	return pairs
}

// hasLongNumber finds a number with more digits than what a line keeps, even in several groups, or an IP address.
func hasLongNumber(text string) bool {
	for number := range strings.FieldsFuncSeq(text, func(char rune) bool {
		return !unicode.IsDigit(char) && !strings.ContainsRune("\t./-", char) && !unicode.Is(unicode.Zs, char)
	}) {
		if len(number) >= 7 && (countDigits(number) >= 7 || strings.Count(number, ".") >= 3) {
			return true
		}
	}

	return false
}

func countDigits(text string) (digits int) {
	for _, char := range text {
		if unicode.IsDigit(char) {
			digits++
		}
	}

	return digits
}

// ordinary are most of the names, much faster to recognize than the others.
var ordinary = regexp.MustCompile(`(?i)^[a-z_][a-z_.-]{0,63}\z`)

// words is where a word starts inside a name such as "resetToken".
var words = regexp.MustCompile(`([a-z\d])([A-Z])`)

// steps stand between the names of a path, with the places in a list.
var steps = regexp.MustCompile(`\.(?:\d+\.)*`)

// isSecret tells the name of a secret, and any name that cannot be read in time.
func isSecret(key string) bool {
	if !hasSecretName(fold(key)) {
		return false
	}
	found, err := logPatterns().secretKey.MatchString(words.ReplaceAllString(key, "${1}_$2"))

	return found || err != nil
}

// isSecretInside tells that "verification.code" and "verification.0.code" are secrets, unlike "code". How many tokens
// "usage.input_tokens" counts says nothing.
func isSecretInside(path string) bool {
	return strings.Contains(path, ".") && !strings.Contains(fold(path), "token") && isSecret(steps.ReplaceAllString(path, "_"))
}

func matches(pattern *regexp2.Regexp, text string) bool {
	found, err := pattern.MatchString(text)

	return found && err == nil
}
