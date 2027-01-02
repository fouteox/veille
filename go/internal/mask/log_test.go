package mask_test

import (
	"encoding/json"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"testing"

	"github.com/fouteox/veille/go/internal/mask"
)

func TestALineKeepsTheNumbersThatLeadToAnOrderOrAUser(t *testing.T) {
	log := readVectors(t).Log
	for _, v := range log.Messages.Common {
		got, _ := mask.LogLine(v.Raw, nil, log.Root)
		check(t, v.Raw, got, v.Masked)
	}
}

func TestDataGivesItsNamesItsNumbersAndNothingOfItsTexts(t *testing.T) {
	for _, v := range readVectors(t).Log.Contexts {
		raw := string(v.Context)
		got, _ := mask.LogLine("Order "+raw, nil, "")
		check(t, raw, got, "Order {"+v.Line+"}")
	}
}

func TestALineHidesAtLeastWhatAnErrorHidesExceptShortNumbers(t *testing.T) {
	words := regexp.MustCompile(`\p{L}+`)
	for _, v := range readVectors(t).Messages.Common {
		message, _ := mask.Message(v.Raw, "")
		line, _ := mask.LogLine(v.Raw, nil, "")
		known := words.FindAllString(message, -1)
		for _, word := range words.FindAllString(line, -1) {
			if !slices.Contains(known, word) {
				t.Errorf("%q\n line %q shows %q", v.Raw, line, word)
			}
		}
	}
}

func TestTheDataOfALineHasBounds(t *testing.T) {
	many := make([]mask.Field, 1000)
	for i := range many {
		many[i] = mask.Text("k"+strconv.Itoa(i), "1")
	}
	deep := mask.Text("id", "1")
	for range 10 {
		deep = mask.Field{Key: "in", Fields: []mask.Field{deep}}
	}
	for _, test := range []struct {
		fields []mask.Field
		pairs  int
		end    string
	}{{many, 50, "k49=1"}, {[]mask.Field{deep}, 1, "in.in.in.in.in=?"}} {
		got, _ := mask.LogLine("", test.fields, "")
		if pairs := strings.Fields(got); len(pairs) != test.pairs || pairs[len(pairs)-1] != test.end {
			t.Errorf("got %q", got)
		}
	}
}

func TestALineIsCutWithItsData(t *testing.T) {
	long := make([]mask.Field, 40)
	for i := range long {
		long[i] = mask.Text(strings.Repeat("k", 60)+strconv.Itoa(i), "1")
	}
	got, cut := mask.LogLine("Order paid", long, "")
	if !cut || len(got) != mask.MaxMessage || !strings.HasPrefix(got, "Order paid kkk") {
		t.Errorf("cut %v, got %q", cut, got)
	}
	if got, cut := mask.LogLine("'"+strings.Repeat("x ", 4500)+"'", long[:1], ""); !cut || !strings.HasPrefix(got, "? kkk") {
		t.Errorf("cut %v, got %q", cut, got)
	}
	if got, cut := mask.LogLine(`{"`+strings.Repeat("k", 60)+`":[`+strings.Repeat("1,", 40)+`1]}`, nil, ""); !cut || len(got) != mask.MaxMessage {
		t.Errorf("cut %v, got %q", cut, got)
	}
	if _, cut := mask.LogLine(`{"id":1}`+strings.Repeat(" ", 9000), nil, ""); !cut {
		t.Error("nothing says that the end was not read")
	}
}

func TestANumberTooLargeHidesNothingOfTheRestOfItsJSON(t *testing.T) {
	got, _ := mask.LogLine(`{"amount":1e999,"verification":{"code":482913},"id":7}`, nil, "")
	check(t, "1e999", got, "{amount=? verification.code=? id=7}")
}

func TestJSONThatMayBeCutIsHiddenWithWhatFollows(t *testing.T) {
	raw := `Sent {"session":91234567,"body":"` + strings.Repeat("x", mask.MaxMessageRead) + `"} to ada@example.test`
	if got, cut := mask.LogLine(raw, nil, ""); got != "Sent {?}" || !cut {
		t.Errorf("cut %v, got %q", cut, got)
	}
}

func TestATextThatIsNotJSONIsReadAsText(t *testing.T) {
	for raw, want := range map[string]string{
		`Sent {"id":7,"name":"Smith"`: `Sent {?:7,?:?`,
		`Sent {"id" 7} ]`:             `Sent {? 7} ]`,
		`Sent {"a":[1,{"id":7}}`:      `Sent {?:[1,{?:7}}`,
		`Sent {"id":7]`:               `Sent {?:7]`,
	} {
		got, _ := mask.LogLine(raw, nil, "")
		check(t, raw, got, want)
	}
	if json.Valid([]byte(strings.Repeat("[", 4000))) {
		t.Fatal("this is no JSON")
	}
	nested, _ := mask.LogLine("Sent "+strings.Repeat("[", 4000)+strings.Repeat("]", 4000), nil, "")
	if len(nested) > mask.MaxMessage {
		t.Errorf("got %d bytes", len(nested))
	}
}
