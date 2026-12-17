// expect-error: invalid-op
// M5.5 hardening (R-73): a duplicate float case; an integer constant converts to the same value.
package main

main :: proc() {
	f := 1.5
	switch f {
	case 2:
	case 1.5:
	case 2.0:
	}
}
