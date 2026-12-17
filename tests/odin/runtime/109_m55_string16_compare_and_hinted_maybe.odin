// M5.5 (real-world run 1): `string16`/`cstring16` comparisons go through the runtime, as
// `cstring` ones do (core:encoding/json); `.?` on a union of several variants takes the
// variant its context names (tests/core/mem).
package main

import "core:fmt"

ffs :: proc "contextless" (x: u32) -> i32 { return i32(x) + 1 }
fls_uint :: proc "contextless" (x: uint) -> i32 { return i32(x) + 2 }
V :: struct { v: union{u32, uint} }

main :: proc() {
	a: string16 = "abc"
	b: string16 = "abd"
	e: string16
	c: cstring16 = "abc"
	d: cstring16
	fmt.println(a == b, a != b, a < b, a > b, a <= "abc", a >= "abd", e == "", a == "abc")
	fmt.println(c == "abc", c != "abd", d == nil, c < "abd", c == nil)
	tests := []V{{v = u32(3)}, {v = uint(5)}}
	k: u32 = tests[0].v.?
	fmt.println(ffs(tests[0].v.?), fls_uint(tests[1].v.?), k)
}
