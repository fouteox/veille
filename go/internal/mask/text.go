// Package mask removes from a text what may be personal or secret, before anything leaves the application. What it must
// do is in protocol/masking.json, which the packages of every language share.
package mask

import (
	"strings"
	"unicode"
	"unicode/utf8"
)

// Line returns text as a single line of valid UTF-8 without control characters, and whether it was cut at maxBytes.
func Line(text string, maxBytes int) (string, bool) {
	cut := len(text) > maxBytes
	if cut {
		// A few more bytes, as the last character may be cut in the middle.
		text = text[:min(len(text), maxBytes+utf8.UTFMax)]
	}
	text = strings.Map(func(r rune) rune {
		switch {
		case r == utf8.RuneError:
			return '?'
		case unicode.IsControl(r):
			return ' '
		}

		return r
	}, text)
	if len(text) > maxBytes {
		end := maxBytes
		for end > 0 && !utf8.RuneStart(text[end]) {
			end--
		}
		text = text[:end]
	}

	return text, cut
}
