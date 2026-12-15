// expect-unsupported
// Uses a bit_set wider than 64 bits (M3B: not supported yet).
package main

B :: bit_set[0..<100]

main :: proc() {
	b: B
	b |= {70}
	_ = b
}
