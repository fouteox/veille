package veille_test

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/process"
	"go.laravel.com/routing"
	"go.laravel.com/web"
)

// What Laravel copies in its errors has no quotes around it: only its own words tell it. They may change with each
// version, and the copy would then leave the application.
func TestWhatLaravelCopiesInItsErrorsStaysInTheApplication(t *testing.T) {
	service := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/refused" {
			w.WriteHeader(http.StatusUnprocessableEntity)
		}
		_, _ = w.Write([]byte("Martin has no account"))
	}))
	defer service.Close()
	failures := map[string]func(r *web.Request) error{
		"returned 422": func(r *web.Request) error {
			_, err := httpclient.EnsureSuccessful().Get(r, service.URL+"/refused")

			return err
		},
		"its body starts": func(r *web.Request) error {
			response, err := httpclient.Get(r, service.URL)
			if err != nil {
				return err
			}
			_, err = response.JSON[json.RawMessage]()

			return err
		},
		"failed with exit": func(r *web.Request) error {
			_, err := process.EnsureSuccessful().Shell(r, "echo Martin left; echo Martin is away >&2; exit 3")

			return err
		},
		"no such table": func(r *web.Request) error {
			_, err := db.Exec(r, "insert into missing values ('x', Martin)")

			return err
		},
	}
	for words, fail := range failures {
		t.Run(words, func(t *testing.T) {
			app := monitor(t, routes(func(route *routing.Router) {
				route.Get("/orders", func(r *web.Request) *web.Response { return web.Fail(fail(r)) })
			}), nil)
			app.Get("/orders")
			message := only(t, app.received(), "request").text("message")
			if !strings.Contains(message, words) || strings.Contains(message, "Martin") {
				t.Errorf("the message is %q", message)
			}
		})
	}
}
