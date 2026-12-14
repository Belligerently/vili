// expect-error: const-overflow
// A >128-bit literal is a valid untyped integer but does not fit i64.
package main

main :: proc() {
	x: i64 = 0x1_0000_0000_0000_0000_0000_0000_0000_0000
	_ = x
}
