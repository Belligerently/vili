// M7 (maintainability review MR-30): the builtin `expand_values(x)` gives the fields or elements
// of x, like `**x`; it was refused as unsupported.
package main

import "core:fmt"

P :: struct { a: int, b: f32 }
Q :: struct { only: string }

sum3 :: proc(a, b, c: int) -> int { return a * 100 + b * 10 + c }
show :: proc(x: int, y: f32) { fmt.println("show", x, y) }

main :: proc() {
	p := P{3, 1.5}
	x, y := expand_values(p)
	fmt.println(x, y)
	arr := [3]int{4, 5, 6}
	a, b, c := expand_values(arr)
	fmt.println(a, b, c)
	fmt.println(sum3(expand_values(arr)))
	show(expand_values(p))
	q := Q{"one"}
	s := expand_values(q)
	fmt.println(s)
	m, n := **p
	fmt.println(m, n)
}
