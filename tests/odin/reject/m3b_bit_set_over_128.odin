// expect-error: invalid-op
// A bit_set range needing more than 128 bits.
package main

T :: bit_set[0 ..= 128]

main :: proc() {
	b: T
	_ = b
}
