// Element-wise arithmetic on arrays (`a + b` with `[3]f32`), valid Odin. M5 refused it as
// unsupported (unsupported/029); M7 implements it (runtime/170), so it moved to run/.
package main

main :: proc() {
	a := [3]f32{1, 2, 3}
	b := a + a
	_ = b
}
