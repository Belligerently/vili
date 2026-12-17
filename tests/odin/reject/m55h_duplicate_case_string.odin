// expect-error: invalid-op
// M5.5 hardening (R-73): a duplicate string case.
package main

main :: proc() {
	s := "a"
	switch s {
	case "x":
	case "y", "x":
	}
}
