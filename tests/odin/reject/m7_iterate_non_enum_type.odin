// expect-error: invalid-op
// M7: only an enum type's values can be iterated.
package main

main :: proc() {
	for e in [2]int { _ = e }
}
