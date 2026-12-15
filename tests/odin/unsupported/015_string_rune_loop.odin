// expect-unsupported
// Iterates over the runes of a string (M3B: not supported yet).
package main

main :: proc() {
	n := 0
	for r in "héllo" {
		n += int(r)
	}
	_ = n
}
