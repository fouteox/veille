package mask

import (
	"encoding/json"
	"os"
	"regexp/syntax"
	"slices"
	"strings"
	"testing"
)

// A hint that misses a text would let a secret go.
func TestNoHintMissesWhatItsPatternReplaces(t *testing.T) {
	contents, err := os.ReadFile("../../../protocol/masking.json")
	if err != nil {
		t.Fatal(err)
	}
	type pairs []struct{ Raw string }
	var vectors struct {
		Messages struct{ Common pairs }
		Queues   pairs
		Log      struct{ Messages struct{ Common pairs } }
	}
	if err := json.Unmarshal(contents, &vectors); err != nil {
		t.Fatal(err)
	}
	var texts []string
	raw := slices.Concat(vectors.Messages.Common, vectors.Queues, vectors.Log.Messages.Common)
	for i, v := range raw {
		texts = append(texts, v.Raw)
		if i > 0 {
			// What a pattern leaves may also be next to another text.
			texts = append(texts, raw[i-1].Raw+v.Raw)
		}
	}
	for _, chain := range [][]rule{frameworkRules, rules, logPatterns().rules, {databaseQuotes}, {cutQuotes}} {
		for _, text := range texts {
			// Each rule reads what the ones before it left.
			for _, r := range chain {
				replaced, err := r.replace(text)
				if err != nil {
					t.Fatal(err)
				}
				if replaced != text && !r.hint(fold(text)) {
					t.Errorf("%q is missed by the hint of %s", text, r.pattern)
				}
				text = replaced
			}
		}
	}
}

func TestEveryKeyWordHoldsOneOfTheParts(t *testing.T) {
	for words, hint := range map[string]hint{
		secrets:                      hasSecret,
		numberWords:                  hasNumberWord,
		secrets + "|" + numberWords:  hasKeyWord,
		sessions + "|" + numberWords: hasSecretName,
	} {
		// Package regexp does not look behind.
		pattern, err := syntax.Parse(`(?i)`+strings.ReplaceAll(words, `(?<!\p{L})`, ""), syntax.Perl)
		if err != nil {
			t.Fatal(err)
		}
		for _, word := range textsOf(pattern) {
			if !hint(fold(word)) {
				t.Errorf("no part of %q is known", word)
			}
		}
	}
}

// textsOf returns every text that a pattern without repetition matches, with one character of each large class.
func textsOf(pattern *syntax.Regexp) (texts []string) {
	switch pattern.Op {
	case syntax.OpEmptyMatch:
		return []string{""}
	case syntax.OpLiteral:
		return []string{string(pattern.Rune)}
	case syntax.OpCharClass:
		for i := 0; i < len(pattern.Rune); i += 2 {
			texts = append(texts, string(pattern.Rune[i]))
		}
	case syntax.OpQuest:
		return append(textsOf(pattern.Sub[0]), "")
	case syntax.OpCapture:
		return textsOf(pattern.Sub[0])
	case syntax.OpAlternate:
		for _, sub := range pattern.Sub {
			texts = append(texts, textsOf(sub)...)
		}
	case syntax.OpConcat:
		texts = []string{""}
		for _, sub := range pattern.Sub {
			var longer []string
			for _, start := range texts {
				for _, end := range textsOf(sub) {
					longer = append(longer, start+end)
				}
			}
			texts = longer
		}
	default:
		panic("not a list of words: " + pattern.String())
	}

	return texts
}
