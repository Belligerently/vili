// expect-error: invalid-op
// Upstream limits an array count to 60 bits.
package main

Big :: [1 << 60]u8

main :: proc() {
	x: ^Big
	_ = x
}
