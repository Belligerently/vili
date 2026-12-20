// expect-error: invalid-op
// M7.5: a call with a deferred procedure in a or_else position (upstream issues 5105/5569,
// tests/issues/test_issue_5105_5569).
package main

import "core:sync"

// A procedure call with a deferred procedure is not allowed where it may not be evaluated.
// The associated deferred procedure would be called at the end of the scope regardless.

@(deferred_out = finish)
start :: proc(x: int) -> int { return x }
finish :: proc(_: int) {}

maybe :: proc(x: int) -> (int, bool) { return x, x > 0 }

m: sync.Mutex

main :: proc() {
	flag := true

	//	_ = start(1) if flag else 2    // Error
	_ = maybe(1) or_else start(2)  // Error
	switch {
	//	case flag, start(3) > 0:       // Error
	}
	//	if flag && sync.guard(&m) {}   // Error, `sync.guard` is a procedure group

	_ = start(4) + 1
}
