//go:build unix

package transport

import "syscall"

// untrusted opens a file in the folder of another account: a link would lead to a file of the application, and a pipe
// would block it.
const untrusted = syscall.O_NOFOLLOW | syscall.O_NONBLOCK
