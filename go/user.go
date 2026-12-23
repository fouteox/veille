package veille

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/binary"

	"go.laravel.com/auth"
	"go.laravel.com/web"
)

// userMiddleware tells the entry of a request who its user is.
type userMiddleware struct{}

// Handle reads the user before the handler, for the jobs that it dispatches, then after it, as it may log a user in.
func (userMiddleware) Handle(r *web.Request, next web.Next) *web.Response {
	e := entryOf(r)
	if e == nil {
		return next(r)
	}
	e.identify(r)
	defer e.identify(r)

	return next(r)
}

// identify keeps the user that ctx has authenticated, if there is one. It runs no query.
func (e *entry) identify(ctx context.Context) {
	if id := auth.ID(ctx); id != "" {
		e.setUser(id)
	}
}

// fingerprint tells users apart without naming them: 64 bits of a HMAC under the key of the application. Without this
// key, trying every account number gives nothing.
func (r *recorder) fingerprint(id string) uint64 {
	if r.key == "" {
		return 0
	}
	code := hmac.New(sha256.New, []byte(r.key))
	code.Write([]byte("user:" + id))

	return binary.BigEndian.Uint64(code.Sum(nil))
}
