// M5.5 hardening (R-72): an untyped constant assigned to a union with no basic variant that
// represents it fills an array variant (upstream test const_array_broadcast). Globals are not
// tested: the pinned official compiler leaves an integer one empty and crashes on a float one.
package main
import "core:fmt"

Target :: union { []int, [2]u32 }
Wide :: union { [3]f32, string }
SIZE :: 8192

take :: proc(t: Target, n: int) -> Target { return t }


main :: proc() {
	a: Target = SIZE
	fmt.println(a.([2]u32))
	b := take(t = SIZE * 2, n = 1)
	c := take(7, 2)
	fmt.println(b.([2]u32), c.([2]u32))
	elems := [2]Target{SIZE, {}}
	fmt.println(elems[0].([2]u32), elems[1] == nil)
	w: Wide = 2
	fmt.println(w)
}
