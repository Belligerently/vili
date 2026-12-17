// expect-error: invalid-op
// M5.5 hardening (R-73): the high end of an inclusive range counts as a case value.
package main

main :: proc() {
	i := 3
	switch i {
	case 1 ..= 5:
	case 5:
	}
}
