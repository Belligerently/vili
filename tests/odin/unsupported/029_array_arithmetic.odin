// expect-unsupported
// Element-wise arithmetic on arrays (`a + b` with `[3]f32`), valid Odin that the official
// compiler accepts. Not implemented by Vili yet (M5): an explicit diagnostic, never "invalid".
package main

main :: proc() {
	a := [3]f32{1, 2, 3}
	b := a + a
	_ = b
}
