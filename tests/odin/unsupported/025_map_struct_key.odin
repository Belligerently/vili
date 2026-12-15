// expect-unsupported
// Map keys of struct type: Vili has no struct comparison yet, so no key equality.
package main

Key :: struct { a, b: int }

main :: proc() {
	m := make(map[Key]int)
	m[Key{1, 2}] = 3
	delete(m)
}
