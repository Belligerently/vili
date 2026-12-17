// expect-error: invalid-op
// M5.5 hardening (R-73): the low end of a range counts as a case value (upstream add_to_seen_map).
package main

main :: proc() {
	i := 3
	switch i {
	case 1 ..< 5:
	case 1:
	}
}
