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

func TestMessagesOfLaravelForGo(t *testing.T) {
	for raw, want := range map[string]string{
		`ERROR: relation "orders" does not exist (SQLSTATE 42P01) (SQL: select * from orders where a = Smith)`:      "ERROR: relation ? does not exist (SQLSTATE 42P01)",
		"Error 1062 (23000): Duplicate entry 'Smith' for key 'users.name' (SQL: insert)":                            "Error 1062 (23000): Duplicate entry ? for key ?",
		"httpclient: the request to https://api.test/users/7 returned 422 Unprocessable Entity: Smith is dead":      "httpclient: the request to https://api.test/? returned 422 Unprocessable Entity",
		"httpclient: the response from https://api.test (200) can't be decoded as Rate (its body starts: Smith): x": "httpclient: the response from https://api.test (200) can't be decoded as Rate (its body starts:",
	} {
		got, _ := mask.Message(raw, "/srv/app")
		check(t, raw, got, want)
	}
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
		if got, cut := mask.Message("'"+strings.Repeat("a", length-2)+"'", ""); cut != want || len(got) > 1 {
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
