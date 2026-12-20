// expect-unsupported
// A bit_set backed by a big-endian 128-bit integer (M7.5): refused like the array case.
package main

main :: proc() {
	s: bit_set[0..<100; u128be]
	s += {70}
	_ = s
}
