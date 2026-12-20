// expect-error: invalid-op
// M7.5 (M7 audit): a #partial enumerated array constant indexed at a case it leaves out.
package main
import "core:fmt"
E :: enum {X, Y, Z}
C :: #partial [E]int{.Y = 3}
main :: proc() {
	fmt.println(C[.X])
}
