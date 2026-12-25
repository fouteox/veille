//go:build !unix

package transport

// Nothing listens on these systems.
const untrusted = 0
