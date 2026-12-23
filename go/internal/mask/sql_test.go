package mask_test

import (
	"cmp"
	"context"
	"database/sql"
	"database/sql/driver"
	"encoding/json"
	"io"
	"os"
	"slices"
	"strings"
	"testing"

	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"

	"go.laravel.com/tracing"

	"github.com/fouteox/veille/go/internal/mask"
)

type sqlVectors struct {
	Canary string
	SQL    []struct{ Dialect, Raw, Masked string }
	Values []struct{ Dialect, Value string } `json:"sql_values"`
	Long   []struct {
		Dialect string
		Raw     [][2]any
		Masked  string
	} `json:"long_sql"`
}

func readSQLVectors(t *testing.T) sqlVectors {
	t.Helper()
	contents, err := os.ReadFile("../../../protocol/masking.json")
	if err != nil {
		t.Fatal(err)
	}
	var v sqlVectors
	if err := json.Unmarshal(contents, &v); err != nil {
		t.Fatal(err)
	}

	return v
}

// different holds what Laravel for Go does not read as the other packages do.
var different = map[string]string{
	// For lack of knowing where a string or a comment ends, the whole query is hidden.
	`select '1'::jsonb, "m"->>'k', $1 from t where a = E'q\'z' and b = 'C:\'`: "[masked SQL]",
	`select $f$canary ' " $f$, $$x$$ /* a /* b */ secret */ from "t"`:         "[masked SQL]",
	// A number in a name between brackets is taken for a value.
	"select [price 2] from [t]": "select [price ?] from [t]",
}

// refused tells the queries that the SQLite of Laravel for Go refuses: it never reads a name between double quotes as
// a string.
func refused(dialect, query string) bool {
	return dialect == "sqlite" && slices.ContainsFunc([]string{`"bob"`, `"now"`, `between "a"`, `"Zq9canary"`}, func(name string) bool {
		return strings.Contains(query, name)
	})
}

func TestSQL(t *testing.T) {
	sanitize := newSanitizer(t)
	for _, v := range readSQLVectors(t).SQL {
		text, supported := sanitize(v.Dialect, v.Raw)
		if !supported || refused(v.Dialect, v.Raw) {
			continue
		}
		got, _ := mask.SQL(text, v.Dialect)
		check(t, v.Raw, got, cmp.Or(different[v.Raw], v.Masked))
	}
}

func TestSQLNeverHoldsAValue(t *testing.T) {
	sanitize := newSanitizer(t)
	vectors := readSQLVectors(t)
	for _, v := range vectors.Values {
		raw := "select a from b where c = " + v.Value
		if text, supported := sanitize(v.Dialect, raw); supported && !refused(v.Dialect, raw) {
			if got, _ := mask.SQL(text, v.Dialect); strings.Contains(got, vectors.Canary) {
				t.Errorf("%s: %q gives %q", v.Dialect, raw, got)
			}
		}
	}
}

func TestLongSQL(t *testing.T) {
	sanitize := newSanitizer(t)
	for _, v := range readSQLVectors(t).Long {
		var raw strings.Builder
		for _, part := range v.Raw {
			raw.WriteString(strings.Repeat(part[0].(string), int(part[1].(float64))))
		}
		text, _ := sanitize(v.Dialect, raw.String())
		got, cut := mask.SQL(text, v.Dialect)
		check(t, raw.String()[:60], got, v.Masked)
		if want := len(text) > 16_384; cut != want {
			t.Errorf("%q: cut %v, want %v", raw.String()[:60], cut, want)
		}
	}
}

func TestTwoStringsThatEndWithABackslashHideTheQuery(t *testing.T) {
	text, _ := newSanitizer(t)("pgsql", `select * from t where a = 'C:\' and b = 'secret' and c = 'D:\'`)
	if got, _ := mask.SQL(text, "pgsql"); got != "[masked SQL]" {
		t.Error(got)
	}
}

// newSanitizer returns a function that gives a query to Laravel, then returns the text of its span, which is all
// that this package can read of it. It says whether Laravel for Go supports the dialect.
func newSanitizer(t *testing.T) func(dialect, query string) (string, bool) {
	t.Helper()
	dialects := map[string]db.Dialect{"pgsql": db.Postgres, "mysql": db.MySQL, "sqlite": db.SQLite}
	spans := tracetest.NewInMemoryExporter()
	clients := map[string]*laraveltest.Client{}
	for name, dialect := range dialects {
		clients[name] = laraveltest.New(t, laravel.Options{
			Drivers:        []db.Driver{fakeDriver{dialect}},
			TracerProvider: sdktrace.NewTracerProvider(sdktrace.WithSyncer(spans)),
		}, laraveltest.Env(map[string]string{"DATABASE_URL": "fake://test"}))
	}

	return func(dialect, query string) (string, bool) {
		client, supported := clients[dialect]
		if !supported {
			return "", false
		}
		spans.Reset()
		ctx, span := tracing.Start(client.Context(), "test")
		defer span.End()
		if _, err := db.Exec(ctx, query); err != nil {
			t.Fatal(err)
		}
		for _, attribute := range spans.GetSpans()[0].Attributes {
			if attribute.Key == "db.query.text" {
				return attribute.Value.AsString(), true
			}
		}

		return "", true
	}
}

// fakeDriver accepts every query in the dialect it is given.
type fakeDriver struct{ dialect db.Dialect }

func (fakeDriver) Schemes() []string        { return []string{"fake"} }
func (fakeDriver) Failure(error) db.Failure { return db.OtherFailure }
func (fakeDriver) Code(error) string        { return "" }
func (d fakeDriver) Open(cfg db.Config) (*sql.DB, db.Dialect, error) {
	return sql.OpenDB(cfg.WrapConnector(d)), d.dialect, nil
}
func (d fakeDriver) Connect(context.Context) (driver.Conn, error) { return fakeConn{}, nil }
func (d fakeDriver) Driver() driver.Driver                        { return nil }

type fakeConn struct{}

func (fakeConn) Prepare(string) (driver.Stmt, error) { return fakeConn{}, nil }
func (fakeConn) Begin() (driver.Tx, error)           { return nil, io.EOF }
func (fakeConn) Close() error                        { return nil }
func (fakeConn) NumInput() int                       { return -1 }
func (fakeConn) Exec([]driver.Value) (driver.Result, error) {
	return driver.RowsAffected(0), nil
}
func (fakeConn) Query([]driver.Value) (driver.Rows, error) { return nil, io.EOF }
