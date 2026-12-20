// M7.5: an untyped constant cast to a union takes the one variant it fits (Maybe(u64)(2),
// tests/core/archive/sevenz).
package main
import "core:fmt"
U :: union { u64, string }
main :: proc() {
	m := Maybe(u64)(2)
	fmt.println(m)
	x := Maybe(i32)(-3)
	fmt.println(x, U(5), U("s"))
	y: Maybe(f32) = 2
	fmt.println(y)
}
