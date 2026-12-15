// expect-unsupported
// Iterates over the values of an enum type (`for e in Enum`), which Vili does not
// support yet (M3B); before M3B this was misreported as a type mismatch.
package main

Color :: enum { Red, Green }

main :: proc() {
	for c in Color {
		_ = c
	}
}
