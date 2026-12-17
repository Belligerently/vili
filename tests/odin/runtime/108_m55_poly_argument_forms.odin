// M5.5 (real-world run 1): argument forms for polymorphic parameters that tests/core uses.
// An implicit selector, an untyped compound literal or an untyped ternary binds nothing; the
// other arguments decide `$T`. One call returning two values fills two parameters.
package main

import "core:fmt"

Err :: enum { None, Malformed }
P :: struct { x, y: int }
Error :: enum { None, Bad }

same :: proc(value, expected: $T) -> bool { return value == expected }
two :: proc(n: int) -> (v: int, err: Error) { return n * 2, .None }
must :: proc(value: $T, err: Error) -> T {
	assert(err == nil)
	return value
}
z :: proc(x: u32) -> u32 { return x }

main :: proc() {
	e := Err.Malformed
	p := P{1, 2}
	fmt.println(same(e, .Malformed), same(e, .None), same(p, {1, 2}), same(p, {y = 3}))
	sum := 0
	fmt.println(same(z(1), 1 if sum == 0 else 0), same(u8(0), 1 if sum == 0 else 0))
	c := sum == 0
	x := 1 if c else 2
	y: u8 = 3 if c else 4
	w := 1.5 if c else 2
	r := 'a' if c else 'b'
	fmt.println(x, y, w, r, 1 if c else 0, (2 if c else 3) + y, size_of(x), size_of(w), typeid_of(type_of(r)))
	fmt.println(must(two(21)))
}
