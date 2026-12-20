// M7.5: an element or field of a constant compound literal is a constant (upstream
// get_constant_field_single): `#hash(vs[1].s, ..)` (tests/core/hash), `x :: vs[0].s`, #assert.
package main
import "core:fmt"
V :: struct { s: string, h: u32 }
vs :: [?]V{{"abc", 1}, {"hello", 2}}
A :: [2]int{3, 4}
N :: "xy"
main :: proc() {
	fmt.println(#hash(vs[1].s, "adler32"), #hash(N, "fnv32a"))
	x :: vs[0].s
	fmt.println(x, len(x), vs[1].h, A[1])
	#assert(vs[1].h == 2)
	#assert(len(vs) == 2)
}
