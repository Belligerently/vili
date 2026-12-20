// expect-error: type-mismatch
#+feature dynamic-literals
// M7: map literal keys and values are converted to the map's key and value types.
package main

main :: proc() {
	m := map[string]int{"a" = 1, 2 = 3}
	_ = m
}
