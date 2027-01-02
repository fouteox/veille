package mask_test

import (
	"encoding/hex"
	"encoding/json"
	"os"
	"strings"
	"testing"

	"github.com/fouteox/veille/go/internal/mask"
)

type pair struct{ Raw, Masked string }

type vectors struct {
	Messages struct {
		Root   string
		Common []pair
	}
	Queues, Hosts []pair
	Lines         []struct {
		Hex      string
		MaxBytes int `json:"max_bytes"`
		Line     string
		Cut      bool
	}
	Canary string
	SQL    []struct{ Dialect, Raw, Masked string }
	Values []struct{ Dialect, Value string } `json:"sql_values"`
	Long   []struct {
		Dialect string
		Raw     [][2]any
		Masked  string
	} `json:"long_sql"`
	LongMessages []struct {
		Raw    [][2]any
		Masked string
	} `json:"long_messages"`
	Log struct {
		Root     string
		Messages struct{ Common []pair }
		Contexts []struct {
			Context json.RawMessage
			Line    string
		}
	}
}

// repeated is a long text, of which the file only says how many times each part comes.
func repeated(parts [][2]any) string {
	var text strings.Builder
	for _, part := range parts {
		text.WriteString(strings.Repeat(part[0].(string), int(part[1].(float64))))
	}

	return text.String()
}

// readVectors returns what every package must mask, whatever its language.
func readVectors(t *testing.T) vectors {
	t.Helper()
	contents, err := os.ReadFile("../../../protocol/masking.json")
	if err != nil {
		t.Fatal(err)
	}
	var v vectors
	if err := json.Unmarshal(contents, &v); err != nil {
		t.Fatal(err)
	}

	return v
}

func check(t *testing.T, raw, got, want string) {
	t.Helper()
	if got != want {
		t.Errorf("%q\n got %q\nwant %q", raw, got, want)
	}
}

func TestMessage(t *testing.T) {
	messages := readVectors(t).Messages
	for _, v := range messages.Common {
		got, _ := mask.Message(v.Raw, messages.Root)
		check(t, v.Raw, got, v.Masked)
	}
}

func TestTheEndOfALongMessageShowsNoValue(t *testing.T) {
	for _, v := range readVectors(t).LongMessages {
		got, cut := mask.Message(repeated(v.Raw), "")
		if got != v.Masked || !cut {
			t.Errorf("got %q, cut %v, want %q", got, cut, v.Masked)
		}
	}
}

func TestMessagesOfLaravelForGo(t *testing.T) {
	for raw, want := range map[string]string{
		`ERROR: relation "orders" does not exist (SQLSTATE 42P01) (SQL: select * from orders where a = Smith)`: `ERROR: relation "orders" does not exist (SQLSTATE 42P01)`,
		"Error 1062 (23000): Duplicate entry 'James' Smith' for key 'users.name' (SQL: insert)":                "Error 1062 (23000): Duplicate entry ?",
		`ERROR: invalid input syntax for type integer: "James" Smith" (SQLSTATE 22P02) (SQL: insert)`:          `ERROR: invalid input syntax for type integer: ? (SQLSTATE 22P02)`,
		`ERROR: insert on table "orders" violates foreign key constraint "fk" (SQLSTATE 23503) (SQL: insert)`:  `ERROR: insert on table ? violates foreign key constraint ? (SQLSTATE 23503)`,
		"Error 1364 (HY000): Field 'name' doesn't have a default value (SQL: insert)":                          "Error 1364 (HY000): Field 'name' doesn't have a default value",
		`ERROR: invalid input syntax for type json: "Smith (SQL: insert)`:                                      "ERROR: invalid input syntax for type json: ?",
		"Error 1064 (42000): can't read near 'Smith' \"James (SQL: insert)":                                    "Error 1064 (42000): can't read near ? ?",
		`FEHLER: ungültige Eingabesyntax für Typ integer: »James« Smith« (SQLSTATE 22P02) (SQL: insert)`:       "FEHLER: ungültige Eingabesyntax für Typ integer: ? (SQLSTATE 22P02)",
		// The other service may have copied an error of its own database.
		"sync of 'Acme' failed: httpclient: the request to https://api.test returned 500 Error: can't save 'x' for Smith (SQL: insert)": "sync of ? failed: httpclient: the request to https://api.test returned 500 Error",
		"9://h.test/Smith and 9://Smith:James@h.test":                                                               "9://h.test/? and 9://[masked]",
		"Error 1064 (42000): can't read near 'Smith (SQL: insert)":                                                  "Error 1064 (42000): can't read near ?",
		"httpclient: the request to https://api.test/users/7 returned 422 Unprocessable Entity: Smith is dead":      "httpclient: the request to https://api.test/? returned 422 Unprocessable Entity",
		"process: `php report` failed with exit code 3\n\nOutput:\nSmith\n\nError output:\nBob":                     "process: ? failed with exit code 3",
		"httpclient: the response from https://api.test (200) can't be decoded as Rate (its body starts: Smith): x": "httpclient: the response from https://api.test (200) can't be decoded as Rate (its body starts:",
		"resend: Resend rejected the email with HTTP 422: no account for Smith":                                     "resend: Resend rejected the email with HTTP 422",
		"social: GitHub's token response is invalid: Smith\nJames":                                                  "social: GitHub's token response is invalid",
		`ai: provider "openai" failed with status 400 (invalid_prompt): Smith is ill`:                               "ai: provider ? failed with status 400 (invalid_prompt)",
		`ai: provider "openai" rate limited (retry after 20s): Smith asked too much`:                                "ai: provider ? rate limited (retry after 20s)",
		`ai: provider "openai" overloaded: Smith`:                                                                   "ai: provider ? overloaded",
		`ai: provider "openai" failed: Smith left`:                                                                  "ai: provider ? failed",
		"ai: invalid structured output: the model refused the request: Smith":                                       "ai: invalid structured output",
		"GitHub refused the token exchange with HTTP 400 and invalid_grant: Smith left":                             "GitHub refused the token exchange with HTTP 400 and invalid_grant",
		`ai: provider "openai" has insufficient credits: account of Smith`:                                          "ai: provider ? has insufficient credits",
	} {
		got, _ := mask.Message(raw, "/srv/app")
		check(t, raw, got, want)
	}
}

func TestAValueNextToAnotherIsMasked(t *testing.T) {
	for raw, want := range map[string]string{
		"To ann@example.com|bob@example.com/eve@example.com": "To [email][email][email]",
		"dial f:Smith@f:James@f:Bob@":                        "dial f:?@f:Bob@",
	} {
		got, _ := mask.Message(raw, "")
		check(t, raw, got, want)
	}
}

func TestAValueThatACutLeavesOpenIsMasked(t *testing.T) {
	databaseError := "ERROR: invalid input syntax for type integer: "
	// The end of a copy is not read either, but nothing is left of it.
	request := "httpclient: the request to https://api.test returned 500 Error"
	for raw, want := range map[string]string{
		databaseError + `"James" Smith ` + strings.Repeat("a ", 5000) + `"`: databaseError + "?",
		`of "Acme": ` + request + ": " + strings.Repeat("a ", 5000):         "of ?: " + request,
	} {
		got, _ := mask.Message(raw, "")
		check(t, raw, got, want)
	}
}

func TestATypeNamedAfterASecretIsNotAnElement(t *testing.T) {
	raw := "Json<LoginToken>::decode failed, not an Option<Token>"
	got, _ := mask.Message(raw, "")
	check(t, raw, got, raw)
}

func TestAKeyAfterALetterWithAnAccentIsMasked(t *testing.T) {
	raw := "密钥Ct/VYK1ty8TQA+OmfoslguEwKo0Ya+TK205tUC5S无效"
	got, _ := mask.Message(raw, "")
	check(t, raw, got, "密钥[token]无效")
}

func TestALongMessageIsCut(t *testing.T) {
	for _, length := range []int{1025, 9000} {
		got, cut := mask.Message(strings.Repeat("ab ", length/3+1), "")
		if !cut || len(got) > 1024 {
			t.Errorf("%d bytes: cut %v, %d bytes left", length, cut, len(got))
		}
	}
	// A value takes no room once it is masked, but nobody knows what followed.
	for length, want := range map[int]bool{8192: false, 8193: true} {
		if got, cut := mask.Message("'"+strings.Repeat("a", length-4)+" a'", ""); cut != want || len(got) > 1 {
			t.Errorf("%d bytes between quotes: cut %v, %q left", length, cut, got)
		}
	}
}

func TestQueue(t *testing.T) {
	for _, v := range readVectors(t).Queues {
		check(t, v.Raw, mask.Queue(v.Raw), v.Masked)
	}
}

func TestHost(t *testing.T) {
	for _, v := range readVectors(t).Hosts {
		check(t, v.Raw, mask.Host(v.Raw), v.Masked)
	}
}

func TestLine(t *testing.T) {
	for _, v := range readVectors(t).Lines {
		raw, err := hex.DecodeString(v.Hex)
		if err != nil {
			t.Fatal(err)
		}
		got, cut := mask.Line(string(raw), v.MaxBytes)
		check(t, string(raw), got, v.Line)
		if cut != v.Cut {
			t.Errorf("%q: cut %v, want %v", raw, cut, v.Cut)
		}
	}
}
