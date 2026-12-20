// expect-error: type-mismatch
// M7: an untyped string converts to a u8 array only of exactly its length.
package main

main :: proc() {
	x: [3]u8 = "ab"
	_ = x
}
