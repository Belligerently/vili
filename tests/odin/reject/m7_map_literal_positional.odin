// expect-error: syntax
#+feature dynamic-literals
// M7: a map literal takes only 'key = value' elements.
package main

main :: proc() {
	m := map[string]int{"a", "b"}
	_ = m
}
